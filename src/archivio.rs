//! Archivio locale SQLite: articoli, video, stato delle fonti e dati grezzi sui modelli.

use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Quanto indietro si va quando si legge un feed, e quanto si conserva.
pub const GIORNI_IMPORTAZIONE: i64 = 60;
const GIORNI_ARCHIVIO: i64 = 180;
const ORE_FRA_TENTATIVI: i64 = 6;

#[derive(Clone, Debug, Default)]
pub struct Elemento {
    pub url: String,
    pub fonte: String,
    pub video: bool,
    pub corto: bool,
    pub lingua: String,
    pub titolo: String,
    pub testo: String,
    pub data: i64,
    pub argomenti: Vec<&'static str>,
    pub immagine: Option<String>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Riga {
    pub id: i64,
    pub url: String,
    pub fonte: String,
    pub video: bool,
    pub corto: bool,
    pub lingua: String,
    pub titolo: String,
    pub testo: String,
    pub data: i64,
    pub argomenti: Vec<String>,
    pub immagine: Option<String>,
    pub letto: bool,
    pub salvato: bool,
    /// Il video ha la trascrizione.
    pub trascrizione: bool,
}

#[derive(Default, Clone, serde::Serialize)]
pub struct StatoFonte {
    pub ultimo_ok: Option<i64>,
    pub errore: Option<String>,
    #[serde(skip)]
    pub etag: Option<String>,
    #[serde(skip)]
    pub modificato: Option<String>,
}

pub fn adesso() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn apri(percorso: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open(percorso)?;
    prepara(&c)?;
    Ok(c)
}

fn prepara(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA synchronous=NORMAL;
         PRAGMA busy_timeout=5000;
         CREATE TABLE IF NOT EXISTS elementi(
            id INTEGER PRIMARY KEY, url TEXT NOT NULL UNIQUE, fonte TEXT NOT NULL,
            video INTEGER NOT NULL, corto INTEGER NOT NULL, lingua TEXT NOT NULL,
            titolo TEXT NOT NULL, testo TEXT NOT NULL, data INTEGER NOT NULL,
            argomenti TEXT NOT NULL, immagine TEXT,
            letto INTEGER NOT NULL DEFAULT 0, salvato INTEGER NOT NULL DEFAULT 0);
         CREATE INDEX IF NOT EXISTS elementi_data ON elementi(data DESC);
         CREATE TABLE IF NOT EXISTS stato_fonti(
            nome TEXT PRIMARY KEY, ultimo_ok INTEGER, errore TEXT, etag TEXT, modificato TEXT);
         CREATE TABLE IF NOT EXISTS modelli(
            origine TEXT NOT NULL, id TEXT NOT NULL, dati TEXT NOT NULL, PRIMARY KEY(origine,id));
         CREATE TABLE IF NOT EXISTS testi(
            url TEXT PRIMARY KEY, testo TEXT, importato INTEGER NOT NULL DEFAULT 0, tentato INTEGER NOT NULL DEFAULT 0);
         CREATE TABLE IF NOT EXISTS trascrizioni(url TEXT PRIMARY KEY, testo TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS varie(chiave TEXT PRIMARY KEY, valore TEXT NOT NULL);",
    )
}

/// Inserisce o aggiorna senza toccare data originale, "letto" e "salvato". Restituisce i nuovi.
pub fn registra(c: &mut Connection, elementi: &[Elemento]) -> rusqlite::Result<usize> {
    let limite = adesso() - GIORNI_IMPORTAZIONE * 86400;
    let tx = c.transaction()?;
    let mut nuovi = 0;
    {
        let mut cerca = tx.prepare("SELECT 1 FROM elementi WHERE url=?1")?;
        let mut scrivi = tx.prepare(
            "INSERT INTO elementi(url,fonte,video,corto,lingua,titolo,testo,data,argomenti,immagine)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
             ON CONFLICT(url) DO UPDATE SET titolo=excluded.titolo, testo=excluded.testo,
               argomenti=excluded.argomenti, immagine=excluded.immagine, corto=excluded.corto
             WHERE elementi.fonte=excluded.fonte",
        )?;
        for e in elementi.iter().filter(|e| e.data >= limite) {
            if !cerca.exists([&e.url])? {
                nuovi += 1;
            }
            scrivi.execute(params![
                e.url, e.fonte, e.video, e.corto, e.lingua, e.titolo, e.testo, e.data,
                format!(",{},", e.argomenti.join(",")), e.immagine
            ])?;
        }
    }
    tx.commit()?;
    Ok(nuovi)
}

pub fn pulisci(c: &Connection) -> rusqlite::Result<usize> {
    for tabella in ["testi", "trascrizioni"] {
        c.execute(&format!("DELETE FROM {tabella} WHERE url NOT IN (SELECT url FROM elementi WHERE salvato=1)"), [])?;
    }
    c.execute("DELETE FROM elementi WHERE salvato=0 AND data<?1", [adesso() - GIORNI_ARCHIVIO * 86400])
}

/// Testi dei salvati letti dalle loro pagine, per indirizzo.
pub fn testi(c: &Connection) -> rusqlite::Result<HashMap<String, String>> {
    let mut q = c.prepare("SELECT url,testo FROM testi WHERE testo IS NOT NULL")?;
    q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

/// Quello che viene detto nei video salvati, per indirizzo.
pub fn trascrizioni(c: &Connection) -> rusqlite::Result<HashMap<String, String>> {
    let mut q = c.prepare("SELECT url,testo FROM trascrizioni")?;
    q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
}

/// Aggiunge o sostituisce la trascrizione di un video salvato; senza testo la toglie. Falso se il video non è fra i salvati.
pub fn scrivi_trascrizione(c: &Connection, id: i64, testo: Option<&str>) -> rusqlite::Result<bool> {
    let url: Option<String> = c.query_row("SELECT url FROM elementi WHERE id=?1 AND video=1 AND salvato=1", [id], |r| r.get(0)).optional()?;
    let Some(url) = url else { return Ok(false) };
    match testo {
        Some(t) => c.execute("INSERT OR REPLACE INTO trascrizioni(url,testo) VALUES(?1,?2)", params![url, t])?,
        None => c.execute("DELETE FROM trascrizioni WHERE url=?1", [url])?,
    };
    Ok(true)
}

/// La trascrizione arrivata con un file importato: non sostituisce quella che c'è. Vero se è stata aggiunta.
pub fn importa_trascrizione(c: &Connection, url: &str, testo: &str) -> rusqlite::Result<bool> {
    c.execute("INSERT OR IGNORE INTO trascrizioni(url,testo) SELECT url,?2 FROM elementi WHERE url=?1 AND video=1", params![url, testo]).map(|n| n > 0)
}

/// Indirizzi per cui non serve cercare il testo in rete: c'è già, il contenuto è stato importato,
/// oppure la pagina non l'ha dato nelle ultime ore.
pub fn testi_noti(c: &Connection) -> rusqlite::Result<HashSet<String>> {
    c.prepare("SELECT url FROM testi WHERE testo IS NOT NULL OR importato=1 OR tentato>?1")?
        .query_map([adesso() - ORE_FRA_TENTATIVI * 3600], |r| r.get(0))?
        .collect()
}

/// La pagina ha risposto, ma senza un testo utilizzabile.
pub fn segna_tentativo(c: &Connection, url: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO testi(url,tentato) VALUES(?1,?2) ON CONFLICT(url) DO UPDATE SET tentato=?2 WHERE testo IS NULL",
        params![url, adesso()],
    )
    .map(|_| ())
}

pub fn scrivi_testo(c: &Connection, url: &str, testo: &str, importato: bool) -> rusqlite::Result<()> {
    c.execute("INSERT OR REPLACE INTO testi(url,testo,importato) VALUES(?1,?2,?3)", params![url, testo, importato]).map(|_| ())
}

/// Aggiunge ai salvati un contenuto arrivato da un altro Radar AI, di qualunque data.
/// Se c'è già lo segna come salvato e completa solo il testo mancante. Vero se prima non era fra i salvati.
pub fn importa_salvato(c: &Connection, e: &Elemento, testo: Option<&str>) -> rusqlite::Result<bool> {
    let prima: Option<bool> = c.query_row("SELECT salvato FROM elementi WHERE url=?1", [&e.url], |r| r.get(0)).optional()?;
    if prima.is_none() {
        c.execute(
            "INSERT INTO elementi(url,fonte,video,corto,lingua,titolo,testo,data,argomenti,immagine,salvato)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,1)",
            params![
                e.url, e.fonte, e.video, e.corto, e.lingua, e.titolo, e.testo, e.data,
                format!(",{},", e.argomenti.join(",")), e.immagine
            ],
        )?;
    } else {
        c.execute("UPDATE elementi SET salvato=1 WHERE url=?1", [&e.url])?;
    }
    if testo.is_some() || prima.is_none() {
        c.execute(
            "INSERT INTO testi(url,testo,importato) VALUES(?1,?2,1)
             ON CONFLICT(url) DO UPDATE SET testo=excluded.testo, importato=1 WHERE testi.testo IS NULL",
            params![e.url, testo],
        )?;
    }
    Ok(prima != Some(true))
}

pub fn leggi(c: &Connection, dal: i64, solo_salvati: bool) -> rusqlite::Result<Vec<Riga>> {
    let mut q = c.prepare_cached(
        "SELECT id,url,fonte,video,corto,lingua,titolo,testo,data,argomenti,immagine,letto,salvato,
           EXISTS(SELECT 1 FROM trascrizioni t WHERE t.url=elementi.url)
         FROM elementi WHERE (?2=1 AND salvato=1) OR (?2=0 AND data>=?1) ORDER BY data DESC, id DESC",
    )?;
    let righe = q.query_map(params![dal, solo_salvati], |r| {
        let argomenti: String = r.get(9)?;
        Ok(Riga {
            id: r.get(0)?, url: r.get(1)?, fonte: r.get(2)?, video: r.get(3)?, corto: r.get(4)?,
            lingua: r.get(5)?, titolo: r.get(6)?, testo: r.get(7)?, data: r.get(8)?,
            argomenti: argomenti.split(',').filter(|s| !s.is_empty()).map(str::to_owned).collect(),
            immagine: r.get(10)?, letto: r.get(11)?, salvato: r.get(12)?, trascrizione: r.get(13)?,
        })
    })?;
    righe.collect()
}

pub fn segna_letti(c: &mut Connection, id: &[i64], letto: bool) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    for i in id {
        tx.execute("UPDATE elementi SET letto=?2 WHERE id=?1", params![i, letto])?;
    }
    tx.commit()
}

pub fn segna_salvato(c: &Connection, id: i64, salvato: bool) -> rusqlite::Result<()> {
    c.execute("UPDATE elementi SET salvato=?2 WHERE id=?1", params![id, salvato]).map(|_| ())
}

pub fn stato_fonti(c: &Connection) -> rusqlite::Result<HashMap<String, StatoFonte>> {
    let mut q = c.prepare("SELECT nome,ultimo_ok,errore,etag,modificato FROM stato_fonti")?;
    let r = q.query_map([], |r| {
        Ok((r.get(0)?, StatoFonte { ultimo_ok: r.get(1)?, errore: r.get(2)?, etag: r.get(3)?, modificato: r.get(4)? }))
    })?;
    r.collect()
}

pub fn fonte_riuscita(c: &Connection, nome: &str, etag: Option<&str>, modificato: Option<&str>) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO stato_fonti(nome,ultimo_ok,errore,etag,modificato) VALUES(?1,?2,NULL,?3,?4)
         ON CONFLICT(nome) DO UPDATE SET ultimo_ok=?2, errore=NULL, etag=?3, modificato=?4",
        params![nome, adesso(), etag, modificato],
    )
    .map(|_| ())
}

pub fn fonte_fallita(c: &Connection, nome: &str, errore: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO stato_fonti(nome,errore) VALUES(?1,?2) ON CONFLICT(nome) DO UPDATE SET errore=?2",
        params![nome, errore],
    )
    .map(|_| ())
}

/// Toglie una fonte: i contenuti salvati restano.
pub fn dimentica_fonte(c: &Connection, nome: &str) -> rusqlite::Result<()> {
    c.execute("DELETE FROM stato_fonti WHERE nome=?1", [nome])?;
    c.execute("DELETE FROM elementi WHERE fonte=?1 AND salvato=0", [nome])?;
    Ok(())
}

pub fn conteggi_fonti(c: &Connection) -> rusqlite::Result<HashMap<String, (i64, i64)>> {
    let mut q = c.prepare("SELECT fonte,COUNT(*),MAX(data) FROM elementi GROUP BY fonte")?;
    let r = q.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
    r.collect()
}

/// Sostituisce i dati di un'origine (o di una sua parte, indicata dal prefisso dell'id).
pub fn sostituisci_modelli(c: &mut Connection, origine: &str, prefisso: &str, righe: &[(String, String)]) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    tx.execute(
        "DELETE FROM modelli WHERE origine=?1 AND substr(id,1,length(?2))=?2",
        params![origine, prefisso],
    )?;
    for (id, dati) in righe {
        tx.execute("INSERT OR REPLACE INTO modelli(origine,id,dati) VALUES(?1,?2,?3)", params![origine, id, dati])?;
    }
    tx.commit()
}

pub fn scrivi_modello(c: &Connection, origine: &str, id: &str, dati: &str) -> rusqlite::Result<()> {
    c.execute("INSERT OR REPLACE INTO modelli(origine,id,dati) VALUES(?1,?2,?3)", params![origine, id, dati]).map(|_| ())
}

pub fn leggi_modelli(c: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    let mut q = c.prepare("SELECT origine,dati FROM modelli")?;
    let r = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    r.collect()
}

pub fn valore(c: &Connection, chiave: &str) -> Option<String> {
    c.query_row("SELECT valore FROM varie WHERE chiave=?1", [chiave], |r| r.get(0)).optional().ok().flatten()
}

pub fn imposta(c: &Connection, chiave: &str, valore: &str) -> rusqlite::Result<()> {
    c.execute("INSERT OR REPLACE INTO varie(chiave,valore) VALUES(?1,?2)", [chiave, valore]).map(|_| ())
}

#[cfg(test)]
pub fn in_memoria() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    prepara(&c).unwrap();
    c
}

#[cfg(test)]
mod test {
    use super::*;

    fn el(url: &str, titolo: &str) -> Elemento {
        Elemento { url: url.into(), fonte: "F".into(), lingua: "it".into(), titolo: titolo.into(), data: adesso(), ..Default::default() }
    }

    #[test]
    fn aggiornare_non_perde_letto_e_salvato() {
        let mut c = Connection::open_in_memory().unwrap();
        prepara(&c).unwrap();
        assert_eq!(registra(&mut c, &[el("https://a", "uno")]).unwrap(), 1);
        let id = leggi(&c, 0, false).unwrap()[0].id;
        segna_letti(&mut c, &[id], true).unwrap();
        segna_salvato(&c, id, true).unwrap();
        assert_eq!(registra(&mut c, &[el("https://a", "due")]).unwrap(), 0);
        let r = &leggi(&c, 0, false).unwrap()[0];
        assert_eq!((r.titolo.as_str(), r.letto, r.salvato), ("due", true, true));
        dimentica_fonte(&c, "F").unwrap();
        assert_eq!(leggi(&c, 0, true).unwrap().len(), 1);
    }

    #[test]
    fn contenuti_vecchi_ignorati() {
        let mut c = Connection::open_in_memory().unwrap();
        prepara(&c).unwrap();
        let mut v = el("https://v", "vecchio");
        v.data -= 100 * 86400;
        assert_eq!(registra(&mut c, &[v]).unwrap(), 0);
        assert!(leggi(&c, 0, false).unwrap().is_empty());
    }
}
