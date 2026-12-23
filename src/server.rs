//! Piccolo server locale (solo 127.0.0.1) che serve l'interfaccia e i dati.

use crate::app::{App, CATALOGO, DEPOSITI, blocca};
use crate::archivio::{self, Riga, adesso};
use crate::fonti::Fonte;
use crate::{argomenti, lettore, novita, parlato, rete, salvati};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::sync::Arc;
use tiny_http::{Header, Method, Request, Response, Server};

const PAGINA: &str = include_str!("ui/index.html");
const STILE: &str = include_str!("ui/stile.css");
const PROGRAMMA: &str = include_str!("ui/programma.js");
const ICONA: &[u8] = include_bytes!("../risorse/icona.ico");
const MASSIMO_ELEMENTI: usize = 2500;
const MASSIMO_COMANDO: u64 = 256 * 1024;
/// Una pagina di YouTube copiata per intero, con la trascrizione di un video di molte ore.
const MASSIMO_PAGINA: u64 = 8 * 1024 * 1024;
const MASSIMO_FILE: u64 = 64 * 1024 * 1024;

pub fn avvia(app: Arc<App>, server: Server, porta: u16) {
    let server = Arc::new(server);
    for _ in 0..4 {
        let (app, server) = (app.clone(), server.clone());
        std::thread::spawn(move || {
            while let Ok(r) = server.recv() {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| gestisci(&app, r, porta)));
            }
        });
    }
}

fn testata(n: &str, v: &str) -> Header {
    Header::from_bytes(n, v).expect("testata valida")
}

fn invia(r: Request, stato: u16, tipo: &str, corpo: Vec<u8>) {
    invia_file(r, stato, tipo, corpo, None);
}

/// Con un nome, il browser salva la risposta come file invece di mostrarla.
fn invia_file(r: Request, stato: u16, tipo: &str, corpo: Vec<u8>, nome: Option<&str>) {
    let mut risposta = Response::from_data(corpo)
        .with_status_code(stato)
        .with_header(testata("Content-Type", tipo))
        .with_header(testata("Cache-Control", "no-store"))
        .with_header(testata("X-Content-Type-Options", "nosniff"))
        .with_header(testata("Referrer-Policy", "strict-origin-when-cross-origin"))
        .with_header(testata("Cross-Origin-Resource-Policy", "same-origin"))
        .with_header(testata(
            "Content-Security-Policy",
            "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; \
             img-src 'self' https:; frame-src https://www.youtube-nocookie.com; base-uri 'none'; \
             form-action 'none'; frame-ancestors 'none'",
        ));
    if let Some(n) = nome {
        risposta.add_header(testata("Content-Disposition", &format!("attachment; filename=\"{n}\"")));
    }
    let _ = r.respond(risposta);
}

fn gestisci(app: &Arc<App>, mut r: Request, porta: u16) {
    // Un sito aperto nel browser non deve poter leggere o comandare il programma:
    // accetto solo l'host locale e, per le modifiche, una testata che altri siti non possono inviare.
    let valore = |n: &'static str| r.headers().iter().find(|h| h.field.equiv(n)).map(|h| h.value.as_str().to_owned());
    let host = valore("Host").unwrap_or_default();
    if host != format!("127.0.0.1:{porta}") && host != format!("localhost:{porta}") {
        return invia(r, 403, "text/plain; charset=utf-8", b"Accesso non consentito".to_vec());
    }
    let url = r.url().to_owned();
    let (percorso, query) = url.split_once('?').unwrap_or((&url, ""));
    // I browser dichiarano da dove parte la richiesta: i dati si danno solo alle pagine del programma.
    let da_altri = valore("Sec-Fetch-Site").is_some_and(|s| s != "same-origin" && s != "none");
    if da_altri && percorso != "/" {
        return invia(r, 403, "text/plain; charset=utf-8", b"Accesso non consentito".to_vec());
    }
    let esito = match r.method() {
        Method::Get => match percorso {
            "/" => return invia(r, 200, "text/html; charset=utf-8", PAGINA.into()),
            "/stile.css" => return invia(r, 200, "text/css; charset=utf-8", STILE.into()),
            "/programma.js" => return invia(r, 200, "text/javascript; charset=utf-8", PROGRAMMA.into()),
            "/favicon.ico" => return invia(r, 200, "image/x-icon", ICONA.to_vec()),
            "/api/ping" => Ok(json!({ "programma": "radar-ai" })),
            "/api/stato" => Ok(stato(app)),
            "/api/elementi" => elementi(app, query),
            "/api/uscite" => Ok(json!(**blocca(&app.uscite))),
            "/api/fonti" => elenco_fonti(app),
            "/api/salvati/esporta" => match esporta(app, query) {
                Ok((nome, tipo, corpo)) => return invia_file(r, 200, tipo, corpo.into_bytes(), Some(&nome)),
                Err(e) => Err(e),
            },
            _ => return invia(r, 404, "text/plain; charset=utf-8", b"Non trovato".to_vec()),
        },
        Method::Post => {
            if valore("X-Radar").as_deref() != Some("1") {
                return invia(r, 403, "text/plain; charset=utf-8", b"Accesso non consentito".to_vec());
            }
            let mut testo = String::new();
            let massimo = match percorso {
                IMPORTA => MASSIMO_FILE,
                TRASCRIZIONE => MASSIMO_PAGINA,
                _ => MASSIMO_COMANDO,
            };
            let letto = r.as_reader().take(massimo + 1).read_to_string(&mut testo);
            match letto.map_err(|_| "Il file non è leggibile".to_string()).and_then(|n| {
                if n as u64 > massimo {
                    return Err(if percorso == IMPORTA { format!("Il file supera {} MB", MASSIMO_FILE / 1024 / 1024) } else { "Richiesta troppo grande".into() });
                }
                if percorso == IMPORTA {
                    // Il contenuto del file va controllato per intero prima di fidarsene.
                    return Ok(Value::Null);
                }
                if testo.is_empty() { Ok(Value::Null) } else { serde_json::from_str(&testo).map_err(|e| e.to_string()) }
            }) {
                Ok(_) if percorso == PROGRAMMA_NUOVO => novita::installa(app, porta).map(|()| {
                    esci_fra_poco();
                    json!({})
                }),
                Ok(_) if percorso == IMPORTA => salvati::importa(&mut blocca(&app.db), &testo).map(|e| json!(e)),
                Ok(v) => comanda(app, percorso, &v),
                Err(e) => Err(e),
            }
        }
        _ => Err("Metodo non previsto".into()),
    };
    let (stato, corpo) = match esito {
        Ok(v) => (200, v),
        Err(e) => (400, json!({ "errore": e })),
    };
    invia(r, stato, "application/json; charset=utf-8", corpo.to_string().into_bytes());
}

/// Il tempo di mandare la risposta alla pagina.
fn esci_fra_poco() {
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::process::exit(0);
    });
}

const PROGRAMMA_NUOVO: &str = "/api/programma/aggiorna";
const IMPORTA: &str = "/api/salvati/importa";
const TRASCRIZIONE: &str = "/api/salvati/trascrizione";

/// Il file dei salvati: `formato=llm` per gli LLM, altrimenti per un altro Radar AI.
fn esporta(app: &App, query: &str) -> Result<(String, &'static str, String), String> {
    let q: HashMap<String, String> = url::form_urlencoded::parse(query.as_bytes()).into_owned().collect();
    let quali: Option<HashSet<i64>> = q.get("id").map(|v| v.split(',').filter_map(|i| i.parse().ok()).collect());
    let con_testi = q.get("testi").is_none_or(|t| t != "0");
    let (righe, testi) = salvati::leggi(&blocca(&app.db), quali.as_ref())?;
    let nome = format!("radar-ai-salvati-{}", chrono::Local::now().format("%Y-%m-%d"));
    Ok(if q.get("formato").is_some_and(|f| f == "llm") {
        (format!("{nome}-per-llm.md"), "text/markdown; charset=utf-8", salvati::per_llm(&righe, &testi, con_testi))
    } else {
        (format!("{nome}.json"), "application/json; charset=utf-8", salvati::per_radar(&righe, &testi, con_testi))
    })
}

fn stato(app: &App) -> Value {
    let (in_corso, fatte, totali) = app.avanzamento();
    json!({
        "in_corso": in_corso, "fatte": fatte, "totali": totali,
        "ultimo": app.ultimo_aggiornamento(),
        "versione": env!("CARGO_PKG_VERSION"),
        "nuova": *blocca(&app.nuova),
        "finestra": app.con_finestra.load(std::sync::atomic::Ordering::SeqCst),
        "argomenti": argomenti::elenco().iter().map(|a| json!({ "id": a.id, "nome": a.nome })).collect::<Vec<_>>(),
    })
}

fn elementi(app: &App, query: &str) -> Result<Value, String> {
    let q: HashMap<String, String> = url::form_urlencoded::parse(query.as_bytes()).into_owned().collect();
    let giorni: i64 = q.get("giorni").and_then(|g| g.parse().ok()).unwrap_or(7).clamp(1, 365);
    let salvati = q.get("salvati").is_some_and(|s| s == "1");
    let mut righe = archivio::leggi(&blocca(&app.db), adesso() - giorni * 86400, salvati).map_err(|e| e.to_string())?;
    righe.truncate(MASSIMO_ELEMENTI);
    let doppioni = if salvati { HashMap::new() } else { stesse_notizie(&righe) };
    Ok(json!({ "elementi": righe, "doppioni": doppioni }))
}

/// Riunisce gli articoli di fonti diverse che raccontano la stessa notizia (titoli molto simili).
/// Restituisce: id dell'articolo nascosto → id di quello mostrato.
fn stesse_notizie(righe: &[Riga]) -> HashMap<i64, i64> {
    const COMUNI: &[&str] = &[
        "the", "and", "for", "with", "that", "this", "from", "its", "are", "how", "why", "what", "has", "have", "will", "can",
        "new", "says", "after", "into", "about", "your", "you", "del", "della", "dei", "delle", "degli", "nel", "nella", "per",
        "con", "che", "una", "uno", "gli", "alla", "alle", "sul", "sulla", "come", "più", "non", "sono", "ecco", "cosa", "dal", "dalla",
    ];
    let parole: Vec<HashSet<String>> = righe
        .iter()
        .map(|r| {
            r.titolo
                .to_lowercase()
                .split(|c: char| !c.is_alphanumeric() && c != '.')
                .map(|p| p.trim_matches('.'))
                .filter(|p| (p.len() > 2 || p.chars().any(|c| c.is_ascii_digit())) && !COMUNI.contains(p))
                .map(str::to_owned)
                .collect()
        })
        .collect();
    let mut verso: HashMap<i64, i64> = HashMap::new();
    // Dal più vecchio: resta visibile chi ha pubblicato per primo.
    for i in (0..righe.len()).rev() {
        if righe[i].video || parole[i].len() < 4 || verso.contains_key(&righe[i].id) {
            continue;
        }
        for j in (0..i).rev() {
            let (a, b) = (&righe[i], &righe[j]);
            if b.data - a.data > 3 * 86400 {
                break;
            }
            if b.video || a.fonte == b.fonte || a.lingua != b.lingua || parole[j].len() < 4 || verso.contains_key(&b.id) {
                continue;
            }
            let comuni = parole[i].intersection(&parole[j]).count();
            let unione = parole[i].len() + parole[j].len() - comuni;
            if comuni >= 3 && comuni * 2 >= unione {
                verso.insert(b.id, a.id);
            }
        }
    }
    verso
}

fn elenco_fonti(app: &App) -> Result<Value, String> {
    let fonti = blocca(&app.fonti).clone();
    let db = blocca(&app.db);
    let stati = archivio::stato_fonti(&db).map_err(|e| e.to_string())?;
    let conteggi = archivio::conteggi_fonti(&db).map_err(|e| e.to_string())?;
    let mut elenco: Vec<Value> = fonti
        .iter()
        .map(|f| {
            let s = stati.get(&f.nome).cloned().unwrap_or_default();
            let (n, ultimo) = conteggi.get(&f.nome).copied().unwrap_or((0, 0));
            json!({
                "nome": f.nome, "tipo": f.tipo, "lingua": f.lingua, "gruppo": f.gruppo, "attiva": f.attiva,
                "filtro": f.filtro, "ultimo_ok": s.ultimo_ok, "errore": s.errore, "contenuti": n, "ultimo": ultimo,
                "pagina": if f.e_video() { format!("https://www.youtube.com/channel/{}", f.indirizzo) } else { f.indirizzo.clone() },
            })
        })
        .collect();
    for (nome, pagina) in [(CATALOGO, "https://openrouter.ai/models"), (DEPOSITI, "https://huggingface.co/models")] {
        let s = stati.get(nome).cloned().unwrap_or_default();
        elenco.push(json!({
            "nome": nome, "tipo": "modelli", "lingua": "en", "gruppo": "modelli", "attiva": true, "fissa": true,
            "ultimo_ok": s.ultimo_ok, "errore": s.errore, "pagina": pagina,
        }));
    }
    Ok(json!(elenco))
}

fn comanda(app: &Arc<App>, percorso: &str, v: &Value) -> Result<Value, String> {
    let testo = |k: &str| v[k].as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or(format!("Manca \"{k}\""));
    match percorso {
        "/api/aggiorna" => app.aggiorna(),
        "/api/letti" => {
            let id: Vec<i64> = v["id"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
            archivio::segna_letti(&mut blocca(&app.db), &id, v["letto"].as_bool().unwrap_or(true)).map_err(|e| e.to_string())?;
        }
        "/api/salva" => {
            let id = v["id"].as_i64().ok_or("Manca l'articolo")?;
            let salvato = v["salvato"].as_bool().unwrap_or(true);
            archivio::segna_salvato(&blocca(&app.db), id, salvato).map_err(|e| e.to_string())?;
            if salvato {
                // Il testo si legge subito, finché la pagina c'è; se non riesce si riprova esportando.
                let app = app.clone();
                std::thread::spawn(move || salvati::completa(&app, Some(&HashSet::from([id]))));
            }
        }
        "/api/salvati/prepara" => {
            let quali: Option<HashSet<i64>> = v["id"].as_array().map(|a| a.iter().filter_map(Value::as_i64).collect());
            let con_testi = v["testi"].as_bool().unwrap_or(true);
            if con_testi {
                salvati::completa(app, quali.as_ref())?;
            }
            let (righe, testi) = salvati::leggi(&blocca(&app.db), quali.as_ref())?;
            return Ok(json!(salvati::riepilogo(&righe, &testi, con_testi)));
        }
        TRASCRIZIONE => {
            let id = v["id"].as_i64().ok_or("Manca il video")?;
            // Senza testo si toglie quella che c'è.
            let t = match v["testo"].as_str() {
                Some(copiato) => Some(parlato::riconosci(copiato).ok_or(
                    "Qui non trovo la trascrizione. Su YouTube premi \"Mostra trascrizione\", aspetta che compaia il testo e ricopia la pagina.",
                )?),
                None => None,
            };
            if !archivio::scrivi_trascrizione(&blocca(&app.db), id, t.as_ref().map(|t| t.testo.as_str())).map_err(|e| e.to_string())? {
                return Err("Il video non è più fra i salvati".into());
            }
            return Ok(json!({ "minuti": t.as_ref().map(|t| (t.secondi + 59) / 60), "parole": t.as_ref().map(|t| t.parole) }));
        }
        "/api/fonti/attiva" => {
            let (nome, attiva) = (testo("nome")?.to_owned(), v["attiva"].as_bool().unwrap_or(true));
            let f = app.modifica_fonti(|e| {
                let f = e.iter_mut().find(|f| f.nome == nome).ok_or("Fonte non trovata")?;
                f.attiva = attiva;
                Ok(f.clone())
            })?;
            if attiva {
                app.aggiorna_una(f);
            }
        }
        "/api/fonti/togli" => {
            let nome = testo("nome")?.to_owned();
            app.modifica_fonti(|e| {
                e.retain(|f| f.nome != nome);
                Ok(())
            })?;
            archivio::dimentica_fonte(&blocca(&app.db), &nome).map_err(|e| e.to_string())?;
        }
        "/api/fonti/aggiungi" => {
            let mut nuova = riconosci(app, testo("indirizzo")?)?;
            nuova.lingua = if v["lingua"] == "it" { "it".into() } else { "en".into() };
            nuova.filtro = v["filtro"].as_bool().unwrap_or(false);
            nuova.gruppo = match (nuova.e_video(), nuova.lingua.as_str()) {
                (true, _) => "video",
                (_, "it") => "italia",
                _ => "testate",
            }
            .into();
            app.modifica_fonti(|e| {
                if e.iter().any(|f| f.indirizzo == nuova.indirizzo) {
                    return Err("Questa fonte è già nell'elenco".into());
                }
                let base = nuova.nome.clone();
                let mut n = 2;
                while e.iter().any(|f| f.nome == nuova.nome) {
                    nuova.nome = format!("{base} ({n})");
                    n += 1;
                }
                e.push(nuova.clone());
                Ok(())
            })?;
            app.aggiorna_una(nuova.clone());
            return Ok(json!({ "nome": nuova.nome }));
        }
        "/api/mostra" => {
            if let Some(f) = blocca(&app.mostra).as_ref() {
                f();
            }
        }
        "/api/chiudi" => esci_fra_poco(),
        _ => return Err("Comando sconosciuto".into()),
    }
    Ok(json!({}))
}

/// Dall'indirizzo incollato dall'utente ricava il feed: canale YouTube, feed diretto o sito che ne dichiara uno.
fn riconosci(app: &App, indirizzo: &str) -> Result<Fonte, String> {
    let fonte = |nome: String, tipo: &str, indirizzo: String| Fonte {
        nome: argomenti::primi(nome.trim(), 80).to_owned(),
        tipo: tipo.into(),
        indirizzo,
        lingua: "en".into(),
        gruppo: String::new(),
        filtro: false,
        argomento: None,
        attiva: true,
    };
    let completo = if let Some(h) = indirizzo.strip_prefix('@') {
        format!("https://www.youtube.com/@{h}")
    } else if indirizzo.contains("://") {
        indirizzo.to_owned()
    } else {
        format!("https://{indirizzo}")
    };
    let mut u = url::Url::parse(&completo).map_err(|_| "L'indirizzo non è valido")?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err("L'indirizzo deve iniziare con http o https".into());
    }
    if matches!(u.host_str(), Some("youtube.com" | "www.youtube.com" | "m.youtube.com")) {
        let _ = u.set_host(Some("www.youtube.com"));
        let r = rete::scarica(&app.agente, u.as_str(), None, None)?;
        let html = String::from_utf8_lossy(&r.corpo);
        let id = regex::Regex::new(r#"(?:<link rel="canonical" href="https://www\.youtube\.com/channel/|"externalId":"|"channelId":")(UC[A-Za-z0-9_-]{22})"#)
            .unwrap()
            .captures(&html)
            .map(|c| c[1].to_owned())
            .ok_or("Non trovo il canale. Incolla l'indirizzo della pagina del canale, per esempio https://www.youtube.com/@enkk")?;
        let feed = rete::scarica(&app.agente, &crate::fonti::url_canale(&id), None, None)?;
        let nome = lettore::intestazione(&feed.corpo).map(|(t, _)| t).filter(|t| !t.is_empty()).unwrap_or_else(|| id.clone());
        return Ok(fonte(nome, "youtube", id));
    }
    let agente = app.agente_per(u.as_str());
    let r = rete::scarica(agente, u.as_str(), None, None)?;
    let nome_sito = u.host_str().unwrap_or("Fonte").trim_start_matches("www.").to_owned();
    let con_nome = |t: String| if t.is_empty() { nome_sito.clone() } else { t };
    if let Some((titolo, _)) = lettore::intestazione(&r.corpo) {
        return Ok(fonte(con_nome(titolo), "feed", u.into()));
    }
    let html = String::from_utf8_lossy(&r.corpo);
    let link = regex::Regex::new(r"(?is)<link\b[^>]*>").unwrap();
    let attributo = regex::Regex::new(r#"(?is)\bhref\s*=\s*["']([^"']+)["']"#).unwrap();
    let dichiara = |l: &&str| l.contains("application/rss+xml") || l.contains("application/atom+xml");
    for l in link.find_iter(&html).map(|m| m.as_str()).filter(dichiara).take(8) {
        let Some(h) = attributo.captures(l).and_then(|c| u.join(&html_escape::decode_html_entities(&c[1])).ok()) else { continue };
        if !matches!(h.scheme(), "http" | "https") {
            continue;
        }
        if let Ok(f) = rete::scarica(agente, h.as_str(), None, None) {
            if let Some((titolo, n)) = lettore::intestazione(&f.corpo) {
                if n > 0 {
                    return Ok(fonte(con_nome(titolo), "feed", h.into()));
                }
            }
        }
    }
    Err("Questo sito non dichiara un feed RSS. Se ne conosci l'indirizzo, incollalo direttamente".into())
}

/// Riepilogo testuale usato dall'opzione --verifica.
pub fn riepilogo(app: &App) -> String {
    let mut s = String::new();
    let righe = archivio::leggi(&blocca(&app.db), 0, false).unwrap_or_default();
    let mut per_argomento: BTreeMap<&str, usize> = BTreeMap::new();
    for r in &righe {
        if r.argomenti.is_empty() {
            *per_argomento.entry("(nessuno)").or_default() += 1;
        }
        for a in &r.argomenti {
            *per_argomento.entry(a).or_default() += 1;
        }
    }
    s += &format!("Contenuti: {} ({} video, {} in italiano)\n", righe.len(), righe.iter().filter(|r| r.video).count(), righe.iter().filter(|r| r.lingua == "it").count());
    s += &format!("Stessa notizia riunita: {}\nArgomenti: {per_argomento:?}\n", stesse_notizie(&righe).len());
    if let Ok(Value::Array(f)) = elenco_fonti(app) {
        for x in f.iter().filter(|x| x["attiva"] == true) {
            s += &format!("{:<34} {:>4}  {}\n", x["nome"].as_str().unwrap_or(""), x["contenuti"], x["errore"].as_str().unwrap_or("ok"));
        }
    }
    for u in blocca(&app.uscite).iter() {
        s += &format!("{} r{} c{} {:<9} {} | {} | {}\n", chrono::DateTime::from_timestamp(u.data, 0).map(|d| d.format("%d/%m").to_string()).unwrap_or_default(), u.rilievo, u.copertura, if u.aperto { "aperto" } else { "chiuso" }, u.lab, u.nome, u.scheda());
    }
    s
}
