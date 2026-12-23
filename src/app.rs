//! Stato condiviso e aggiornamento delle fonti in parallelo.

use crate::archivio::{self, adesso};
use crate::fonti::{self, Fonte};
use crate::novita::{self, Nuova};
use crate::uscite::{self, Uscita};
use crate::{lettore, rete};
use rusqlite::Connection;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const MINUTI_FRA_AGGIORNAMENTI: i64 = 30;
const VERSIONE_DATI: &str = "2";
/// Nomi con cui le due origini dei modelli compaiono nella pagina Fonti.
pub const CATALOGO: &str = "OpenRouter (catalogo modelli)";
pub const DEPOSITI: &str = "Hugging Face (modelli aperti)";

pub struct App {
    pub db: Mutex<Connection>,
    pub fonti: Mutex<Vec<Fonte>>,
    pub uscite: Mutex<Arc<Vec<Uscita>>>,
    pub agente: ureq::Agent,
    agente_locale: ureq::Agent,
    file_fonti: PathBuf,
    in_corso: AtomicBool,
    fatte: AtomicUsize,
    totali: AtomicUsize,
    pub con_finestra: AtomicBool,
    /// La versione più recente del programma, se non è questa.
    pub nuova: Mutex<Option<Nuova>>,
    pub installo: AtomicBool,
    /// Porta in primo piano la finestra quando si riapre il programma.
    pub mostra: Mutex<Option<Box<dyn Fn() + Send>>>,
}

/// Un errore in un thread non deve bloccare gli altri: recupero comunque il contenuto.
pub fn blocca<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

enum Lavoro {
    Fonte(Fonte),
    Catalogo,
    Deposito(&'static str),
}

impl App {
    pub fn nuova(cartella: &Path) -> Result<Self, String> {
        let dati = cartella.join("dati");
        std::fs::create_dir_all(&dati).map_err(|e| format!("Non riesco a creare {}: {e}", dati.display()))?;
        let db = archivio::apri(&dati.join("archivio.db")).map_err(|e| format!("Archivio non apribile: {e}"))?;
        let file_fonti = cartella.join("fonti.toml");
        let app = Self {
            db: Mutex::new(db),
            fonti: Mutex::new(fonti::carica(&file_fonti)?),
            uscite: Mutex::default(),
            agente: rete::agente(),
            agente_locale: rete::agente_locale(),
            file_fonti,
            in_corso: AtomicBool::new(false),
            fatte: AtomicUsize::new(0),
            totali: AtomicUsize::new(0),
            con_finestra: AtomicBool::new(false),
            nuova: Mutex::default(),
            installo: AtomicBool::new(false),
            mostra: Mutex::new(None),
        };
        {
            // Un archivio creato da una versione precedente non ha i dati nuovi: li raccolgo subito.
            let db = blocca(&app.db);
            if archivio::valore(&db, "versione_dati").as_deref() != Some(VERSIONE_DATI) {
                let _ = archivio::imposta(&db, "ultimo_aggiornamento", "0");
                let _ = archivio::imposta(&db, "versione_dati", VERSIONE_DATI);
            }
        }
        app.ricalcola_uscite();
        Ok(app)
    }

    /// Solo un indirizzo che l'utente ha scritto come locale può portare nella sua rete.
    pub fn agente_per(&self, scelto_dall_utente: &str) -> &ureq::Agent {
        if rete::sembra_pubblico(scelto_dall_utente) { &self.agente } else { &self.agente_locale }
    }

    pub fn avanzamento(&self) -> (bool, usize, usize) {
        (self.in_corso.load(SeqCst), self.fatte.load(SeqCst), self.totali.load(SeqCst))
    }

    pub fn ultimo_aggiornamento(&self) -> i64 {
        archivio::valore(&blocca(&self.db), "ultimo_aggiornamento").and_then(|v| v.parse().ok()).unwrap_or(0)
    }

    /// Modifica l'elenco delle fonti e lo salva; se il salvataggio fallisce non cambia nulla.
    pub fn modifica_fonti<R>(&self, f: impl FnOnce(&mut Vec<Fonte>) -> Result<R, String>) -> Result<R, String> {
        let mut attuali = blocca(&self.fonti);
        let mut nuove = attuali.clone();
        let r = f(&mut nuove)?;
        fonti::salva(&self.file_fonti, &nuove)?;
        *attuali = nuove;
        Ok(r)
    }

    /// Avvia un aggiornamento in sottofondo, se non ce n'è già uno.
    pub fn aggiorna(self: &Arc<Self>) {
        let attive = blocca(&self.fonti).iter().filter(|f| f.attiva).cloned().collect();
        self.avvia(attive, true);
    }

    pub fn aggiorna_una(self: &Arc<Self>, fonte: Fonte) {
        self.avvia(vec![fonte], false);
    }

    fn avvia(self: &Arc<Self>, fonti: Vec<Fonte>, completo: bool) {
        if self.in_corso.swap(true, SeqCst) {
            return;
        }
        let app = self.clone();
        std::thread::spawn(move || {
            let esito = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.esegui(fonti, completo)));
            if esito.is_err() {
                eprintln!("Aggiornamento interrotto da un errore interno");
            }
            app.in_corso.store(false, SeqCst);
        });
    }

    fn esegui(&self, fonti: Vec<Fonte>, completo: bool) {
        // YouTube e Hugging Face vanno interrogati con calma: code separate con pochi lettori.
        let (video, web): (Vec<Fonte>, Vec<Fonte>) = fonti.into_iter().partition(Fonte::e_video);
        let mut web: VecDeque<Lavoro> = web.into_iter().map(Lavoro::Fonte).collect();
        let video: VecDeque<Lavoro> = video.into_iter().map(Lavoro::Fonte).collect();
        let mut depositi = VecDeque::new();
        if completo {
            web.push_front(Lavoro::Catalogo);
            depositi.extend(uscite::organizzazioni().map(Lavoro::Deposito));
        }
        self.fatte.store(0, SeqCst);
        self.totali.store(web.len() + video.len() + depositi.len(), SeqCst);
        let depositi_falliti = Mutex::new(Vec::new());
        let stati = archivio::stato_fonti(&blocca(&self.db)).unwrap_or_default();
        let (web, video, depositi) = (Mutex::new(web), Mutex::new(video), Mutex::new(depositi));
        std::thread::scope(|s| {
            for (coda, lettori, pausa) in [(&web, 8, 0), (&video, 2, 250), (&depositi, 2, 100)] {
                for _ in 0..lettori {
                    let (stati, falliti) = (&stati, &depositi_falliti);
                    s.spawn(move || {
                        loop {
                            let Some(l) = blocca(coda).pop_front() else { break };
                            match l {
                                Lavoro::Fonte(f) => self.leggi_fonte(&f, stati.get(&f.nome)),
                                Lavoro::Catalogo => self.leggi_catalogo(),
                                Lavoro::Deposito(o) => {
                                    if let Err(e) = self.leggi_deposito(o) {
                                        blocca(falliti).push(format!("{o}: {e}"));
                                    }
                                }
                            }
                            self.fatte.fetch_add(1, SeqCst);
                            std::thread::sleep(Duration::from_millis(pausa));
                        }
                    });
                }
            }
        });
        if completo {
            let db = blocca(&self.db);
            let falliti = blocca(&depositi_falliti);
            let _ = if falliti.is_empty() {
                archivio::fonte_riuscita(&db, DEPOSITI, None, None)
            } else {
                archivio::fonte_fallita(&db, DEPOSITI, &falliti.join("; "))
            };
            let _ = archivio::pulisci(&db);
        }
        self.ricalcola_uscite();
        if completo {
            // Da qui le notizie sono già consultabili; dimensioni e download arrivano subito dopo.
            let _ = archivio::imposta(&blocca(&self.db), "ultimo_aggiornamento", &adesso().to_string());
            self.verifica_modelli();
            self.ricalcola_uscite();
        }
    }

    /// Per i modelli aperti controlla che la pagina esista, quanto pesa e se c'è una versione compressa.
    fn verifica_modelli(&self) {
        let grezzi = archivio::leggi_modelli(&blocca(&self.db)).unwrap_or_default();
        let uscite = blocca(&self.uscite).clone();
        let coda: VecDeque<_> = uscite::da_verificare(&uscite, &grezzi).into();
        self.totali.fetch_add(coda.len(), SeqCst);
        let coda = Mutex::new(coda);
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    loop {
                        let Some(v) = blocca(&coda).pop_front() else { break };
                        if let Some(d) = self.leggi_dettagli(&v) {
                            let chiave = v.id.to_lowercase();
                            let dati = serde_json::to_string(&(&chiave, d)).unwrap_or_default();
                            let _ = archivio::scrivi_modello(&blocca(&self.db), "dettagli", &chiave, &dati);
                        }
                        self.fatte.fetch_add(1, SeqCst);
                    }
                });
            }
        });
    }

    /// Restituisce None se la rete non risponde: si riproverà al prossimo aggiornamento.
    fn leggi_dettagli(&self, v: &uscite::DaVerificare) -> Option<uscite::Dettagli> {
        let mut d = uscite::Dettagli { letto: adesso(), esiste: true, ..Default::default() };
        if v.serve_pagina {
            match rete::scarica_o_stato(&self.agente, &uscite::url_deposito(&v.id), None, None) {
                Ok(r) => d.pagina = uscite::leggi_deposito(&r.corpo).ok(),
                // Hugging Face risponde 401 anche per le pagine che non esistono.
                Err((Some(401 | 403 | 404), _)) => return Some(uscite::Dettagli { esiste: false, ..d }),
                Err(_) => return None,
            }
        }
        if v.id.to_lowercase().ends_with("gguf") {
            // Pubblicato direttamente in versione compressa.
            let file = rete::scarica(&self.agente, &uscite::url_deposito(&v.id), None, None).ok()?;
            d.compressa = Some(uscite::misura_compressa(v.id.clone(), &file.corpo));
            return Some(d);
        }
        let elenco = rete::scarica(&self.agente, &uscite::url_compresse(&v.id), None, None).ok()?;
        if let Some(id) = uscite::scegli_compressa(&v.id, &elenco.corpo) {
            let file = rete::scarica(&self.agente, &uscite::url_deposito(&id), None, None).ok()?;
            d.compressa = Some(uscite::misura_compressa(id, &file.corpo));
        }
        Some(d)
    }

    fn leggi_fonte(&self, f: &Fonte, stato: Option<&archivio::StatoFonte>) {
        let (etag, modificato) = stato.map_or((None, None), |s| (s.etag.as_deref(), s.modificato.as_deref()));
        let esito = rete::scarica(self.agente_per(&f.url_feed()), &f.url_feed(), etag, modificato).and_then(|r| {
            let elementi = if r.invariato { vec![] } else { lettore::leggi(f, &r.corpo)? };
            let mut db = blocca(&self.db);
            archivio::registra(&mut db, &elementi).map_err(|e| format!("Archivio: {e}"))?;
            let etag = r.etag.as_deref().or(etag.filter(|_| r.invariato));
            let modificato = r.modificato.as_deref().or(modificato.filter(|_| r.invariato));
            archivio::fonte_riuscita(&db, &f.nome, etag, modificato).map_err(|e| format!("Archivio: {e}"))
        });
        if let Err(e) = esito {
            let _ = archivio::fonte_fallita(&blocca(&self.db), &f.nome, &e);
        }
    }

    fn leggi_catalogo(&self) {
        let esito = rete::scarica(&self.agente, uscite::URL_OPENROUTER, None, None)
            .and_then(|r| uscite::leggi_openrouter(&r.corpo))
            .and_then(|m| if m.is_empty() { Err("Catalogo vuoto".into()) } else { self.salva_modelli("openrouter", "", m) });
        let db = blocca(&self.db);
        let _ = match esito {
            Ok(()) => archivio::fonte_riuscita(&db, CATALOGO, None, None),
            Err(e) => archivio::fonte_fallita(&db, CATALOGO, &e),
        };
    }

    fn leggi_deposito(&self, org: &str) -> Result<(), String> {
        let r = rete::scarica(&self.agente, &uscite::url_huggingface(org), None, None)?;
        let modelli = uscite::leggi_huggingface(&r.corpo)?;
        self.salva_modelli("huggingface", &format!("{org}/"), modelli)
    }

    fn salva_modelli(&self, origine: &str, prefisso: &str, modelli: Vec<uscite::Modello>) -> Result<(), String> {
        let righe: Vec<(String, String)> =
            modelli.iter().map(|m| (m.id().to_owned(), serde_json::to_string(m).unwrap_or_default())).collect();
        archivio::sostituisci_modelli(&mut blocca(&self.db), origine, prefisso, &righe).map_err(|e| format!("Archivio: {e}"))
    }

    pub fn ricalcola_uscite(&self) {
        // Contano solo gli annunci dei laboratori, non i loro video o blog tecnici.
        let ufficiali: HashSet<String> =
            blocca(&self.fonti).iter().filter(|f| f.gruppo == "laboratori").map(|f| f.nome.clone()).collect();
        let (grezzi, righe) = {
            let db = blocca(&self.db);
            (archivio::leggi_modelli(&db).unwrap_or_default(), archivio::leggi(&db, 0, false).unwrap_or_default())
        };
        *blocca(&self.uscite) = Arc::new(uscite::componi(&grezzi, &righe, &ufficiali));
    }

    /// Aggiorna all'avvio e poi ogni mezz'ora finché il programma è aperto.
    pub fn aggiornamento_periodico(self: Arc<Self>) {
        let app = self.clone();
        std::thread::spawn(move || {
            loop {
                // Senza rete si riprova presto; se risponde basta di rado.
                let ore = if novita::controlla(&app).is_ok() { novita::ORE_FRA_CONTROLLI } else { 1 };
                std::thread::sleep(Duration::from_secs(ore as u64 * 3600));
            }
        });
        std::thread::spawn(move || {
            loop {
                if adesso() - self.ultimo_aggiornamento() >= MINUTI_FRA_AGGIORNAMENTI * 60 {
                    self.aggiorna();
                }
                std::thread::sleep(Duration::from_secs(60));
            }
        });
    }
}
