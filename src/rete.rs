//! Richieste web con limiti di tempo, di dimensione e pochi tentativi educati.

use std::time::Duration;
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const CHI_SONO: &str = "Mozilla/5.0 (compatible; RadarAI/1.0; lettore di feed personale)";
const DIMENSIONE_MASSIMA: u64 = 16 * 1024 * 1024;

pub struct Risposta {
    pub corpo: Vec<u8>,
    pub etag: Option<String>,
    pub modificato: Option<String>,
    /// Il sito dice che nulla è cambiato dall'ultima volta.
    pub invariato: bool,
}

pub fn agente() -> Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent(CHI_SONO)
        .build()
        .into()
}

pub fn scarica(agente: &Agent, url: &str, etag: Option<&str>, modificato: Option<&str>) -> Result<Risposta, String> {
    scarica_o_stato(agente, url, etag, modificato).map_err(|(_, testo)| testo)
}

/// Come `scarica`, ma in caso di errore dice anche quale stato ha risposto il sito (se ha risposto).
pub fn scarica_o_stato(agente: &Agent, url: &str, etag: Option<&str>, modificato: Option<&str>) -> Result<Risposta, (Option<u16>, String)> {
    let mut ultimo_stato = None;
    let youtube = url.starts_with("https://www.youtube.com/");
    let mut errore = String::new();
    for tentativo in 0..3 {
        if tentativo > 0 {
            std::thread::sleep(Duration::from_secs(if tentativo == 1 { 2 } else { 6 }));
        }
        let mut r = agente.get(url).header("Accept-Language", "it,en;q=0.8");
        if youtube {
            // Evita la pagina di consenso ai cookie rifiutando quelli facoltativi.
            r = r.header("Cookie", "SOCS=CAI");
        }
        if let Some(e) = etag {
            r = r.header("If-None-Match", e);
        }
        if let Some(m) = modificato {
            r = r.header("If-Modified-Since", m);
        }
        let mut risposta = match r.call() {
            Ok(x) => x,
            Err(e) => {
                errore = format!("Connessione non riuscita ({e})");
                ultimo_stato = None;
                continue;
            }
        };
        let stato = risposta.status().as_u16();
        ultimo_stato = Some(stato);
        let testa = |n: &str| risposta.headers().get(n).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let (etag, modificato) = (testa("etag"), testa("last-modified"));
        match stato {
            304 => return Ok(Risposta { corpo: vec![], etag, modificato, invariato: true }),
            200..=299 => {
                match risposta.body_mut().with_config().limit(DIMENSIONE_MASSIMA).read_to_vec() {
                    Ok(corpo) => return Ok(Risposta { corpo, etag, modificato, invariato: false }),
                    Err(e) => errore = format!("Risposta interrotta ({e})"),
                }
            }
            _ => {
                errore = descrivi(stato);
                // I feed di YouTube a volte rispondono 404 o 500 per qualche istante.
                let passeggero = stato == 429 || stato >= 500 || (youtube && stato == 404);
                if !passeggero {
                    break;
                }
            }
        }
    }
    Err((ultimo_stato, errore))
}

fn descrivi(stato: u16) -> String {
    match stato {
        401 | 403 => format!("Il sito rifiuta la lettura automatica ({stato})"),
        404 | 410 => format!("Indirizzo non trovato ({stato})"),
        429 => "Troppe richieste, il sito chiede di aspettare (429)".into(),
        500.. => format!("Il sito ha un problema temporaneo ({stato})"),
        _ => format!("Risposta inattesa dal sito ({stato})"),
    }
}
