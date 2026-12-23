//! Elenco delle fonti: letto da `fonti.toml` accanto al programma e modificabile dall'interfaccia.

use serde::{Deserialize, Serialize};
use std::path::Path;

const PREDEFINITE: &str = include_str!("../risorse/fonti-predefinite.toml");
const INTESTAZIONE: &str = "# FONTI DI RADAR AI - modificabile a mano (poi riavvia) o dalla pagina \"Fonti\".\n\
# tipo: \"feed\" (RSS/Atom), \"youtube\", \"anthropic\", \"paper\". lingua: \"it\" o \"en\".\n\
# filtro = true tiene solo i contenuti che parlano di AI. attiva = false spegne la fonte.\n\n";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fonte {
    pub nome: String,
    pub tipo: String,
    pub indirizzo: String,
    #[serde(default = "inglese")]
    pub lingua: String,
    #[serde(default)]
    pub gruppo: String,
    #[serde(default)]
    pub filtro: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub argomento: Option<String>,
    #[serde(default = "vero")]
    pub attiva: bool,
}

fn vero() -> bool {
    true
}
fn inglese() -> String {
    "en".into()
}

#[derive(Serialize, Deserialize)]
struct Archivio {
    #[serde(default)]
    fonte: Vec<Fonte>,
}

impl Fonte {
    pub fn url_feed(&self) -> String {
        if self.tipo == "youtube" {
            url_canale(&self.indirizzo)
        } else {
            self.indirizzo.clone()
        }
    }
    pub fn e_video(&self) -> bool {
        self.tipo == "youtube"
    }
}

/// Feed dei soli video lunghi. Quello generale contiene gli ultimi 15 contenuti e in molti canali
/// sono quasi tutti Shorts, che nasconderebbero i video veri.
pub fn url_canale(id: &str) -> String {
    match id.strip_prefix("UC") {
        Some(resto) => format!("https://www.youtube.com/feeds/videos.xml?playlist_id=UULF{resto}"),
        None => format!("https://www.youtube.com/feeds/videos.xml?channel_id={id}"),
    }
}

/// Legge `fonti.toml`; al primo avvio lo crea con le fonti predefinite.
pub fn carica(percorso: &Path) -> Result<Vec<Fonte>, String> {
    if !percorso.exists() {
        std::fs::write(percorso, PREDEFINITE)
            .map_err(|e| format!("Non riesco a creare {}: {e}", percorso.display()))?;
    }
    let testo = std::fs::read_to_string(percorso)
        .map_err(|e| format!("Non riesco a leggere {}: {e}", percorso.display()))?;
    analizza(&testo).map_err(|e| format!("Errore in {}: {e}", percorso.display()))
}

fn analizza(testo: &str) -> Result<Vec<Fonte>, String> {
    // Il Blocco note può salvare con BOM: va ignorato.
    let a: Archivio = toml::from_str(testo.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let mut viste = std::collections::HashSet::new();
    Ok(a.fonte.into_iter().filter(|f| viste.insert(f.nome.clone())).collect())
}

/// Scrive su un file temporaneo e poi rinomina, così un'interruzione non rovina l'elenco.
pub fn salva(percorso: &Path, fonti: &[Fonte]) -> Result<(), String> {
    let corpo = toml::to_string_pretty(&Archivio { fonte: fonti.to_vec() }).map_err(|e| e.to_string())?;
    let tmp = percorso.with_extension("toml.tmp");
    std::fs::write(&tmp, format!("{INTESTAZIONE}{corpo}")).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, percorso).map_err(|e| e.to_string())
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn predefinite_valide_e_salvabili() {
        let f = analizza(PREDEFINITE).unwrap();
        assert!(f.len() > 60);
        for x in &f {
            assert!(["feed", "youtube", "anthropic", "paper"].contains(&x.tipo.as_str()), "{}", x.nome);
            if x.tipo == "youtube" {
                assert!(x.indirizzo.starts_with("UC") && x.indirizzo.len() == 24, "{}", x.nome);
            }
            if let Some(a) = &x.argomento {
                assert!(crate::argomenti::esiste(a), "{a}");
            }
        }
        let p = std::env::temp_dir().join(format!("radar-ai-prova-{}.toml", std::process::id()));
        salva(&p, &f).unwrap();
        assert_eq!(carica(&p).unwrap().len(), f.len());
        std::fs::remove_file(p).unwrap();
    }
}
