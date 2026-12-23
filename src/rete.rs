//! Richieste web con limiti di tempo, di dimensione e pochi tentativi educati.

use std::net::IpAddr;
use std::time::Duration;
use ureq::Agent;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

const CHI_SONO: &str = "Mozilla/5.0 (compatible; RadarAI/1.0; lettore di feed personale)";
const DIMENSIONE_MASSIMA: u64 = 16 * 1024 * 1024;

pub struct Risposta {
    pub corpo: Vec<u8>,
    pub etag: Option<String>,
    pub modificato: Option<String>,
    /// Il sito dice che nulla è cambiato dall'ultima volta.
    pub invariato: bool,
}

fn configurazione(secondi: u64, solo_https: bool) -> Config {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(secondi)))
        .http_status_as_error(false)
        .https_only(solo_https)
        .user_agent(CHI_SONO)
        .build()
}

/// Per gli indirizzi scelti da altri (articoli, rinvii, feed dichiarati da un sito): raggiunge solo internet.
pub fn agente() -> Agent {
    Agent::with_parts(configurazione(30, false), DefaultConnector::default(), SoloInternet::default())
}

/// Per le fonti che l'utente ha messo di proposito nella propria rete, per esempio un NAS.
pub fn agente_locale() -> Agent {
    configurazione(30, false).into()
}

/// Per scaricare le nuove versioni del programma: mai in chiaro, nemmeno dopo un rinvio.
pub fn agente_programma() -> Agent {
    Agent::with_parts(configurazione(600, true), DefaultConnector::default(), SoloInternet::default())
}

/// Controlla l'indirizzo a cui ci si collega davvero, non il nome: un sito può avere un nome pubblico che
/// porta al router di casa, o rinviare lì. Si passa da qui a ogni rinvio.
/// Con un proxy (HTTP_PROXY) i nomi li risolve il proxy, quindi decide lui che cosa è raggiungibile.
#[derive(Debug, Default)]
struct SoloInternet(DefaultResolver);

#[derive(Debug)]
struct ReteDiCasa;

impl std::fmt::Display for ReteDiCasa {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("l'indirizzo porta nella rete di casa")
    }
}
impl std::error::Error for ReteDiCasa {}

impl Resolver for SoloInternet {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let trovati = self.0.resolve(uri, config, timeout)?;
        // Il proxy lo ha scelto l'utente e spesso gira sul suo stesso PC.
        if config.proxy().is_some_and(|p| uri.host() == Some(p.host())) {
            return Ok(trovati);
        }
        let mut pubblici = self.empty();
        for a in trovati.iter().filter(|a| ip_pubblico(a.ip())) {
            pubblici.push(*a);
        }
        if pubblici.is_empty() { Err(std::io::Error::other(ReteDiCasa).into()) } else { Ok(pubblici) }
    }
}

fn ip_pubblico(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, ..] = v.octets();
            !(a == 0
                || v.is_loopback()
                || v.is_private()
                || v.is_link_local()
                || v.is_multicast()
                || a >= 240
                // Reti private degli operatori e di Tailscale.
                || (a == 100 && (64..128).contains(&b)))
        }
        IpAddr::V6(v) => {
            let s = v.segments();
            // Indirizzi IPv4 scritti dentro un IPv6: conta quello vero.
            let dentro = |alto: u16, basso: u16| ip_pubblico(IpAddr::V4((((alto as u32) << 16) | basso as u32).into()));
            match s {
                [0, 0, 0, 0, 0, 0xffff, a, b] | [0x64, 0xff9b, 0, 0, 0, 0, a, b] | [0x2002, a, b, ..] => dentro(a, b),
                // Gli indirizzi pubblici stanno tutti in 2000::/3.
                _ => s[0] & 0xe000 == 0x2000,
            }
        }
    }
}

/// Un indirizzo che già a leggerlo è fuori dalla rete di casa. Che il nome non ci porti lo controlla `SoloInternet`.
pub fn sembra_pubblico(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| match u.host() {
        Some(url::Host::Domain(d)) => {
            let d = d.trim_end_matches('.');
            d.contains('.') && ![".local", ".localhost", ".lan", ".internal", ".home.arpa"].iter().any(|f| d.ends_with(f))
        }
        Some(url::Host::Ipv4(v)) => ip_pubblico(v.into()),
        Some(url::Host::Ipv6(v)) => ip_pubblico(v.into()),
        None => false,
    })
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
            Err(ureq::Error::Io(e)) if e.get_ref().is_some_and(|e| e.is::<ReteDiCasa>()) => {
                return Err((None, "Il nome di questo sito porta nella rete di casa. Se la fonte è tua, usa il suo indirizzo IP".into()));
            }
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

/// Un file intero, anche più grande di una pagina. Se supera `massimo` è un errore.
pub fn scarica_fino_a(agente: &Agent, url: &str, massimo: u64) -> Result<Vec<u8>, String> {
    let mut r = agente.get(url).call().map_err(|e| format!("Connessione non riuscita ({e})"))?;
    match r.status().as_u16() {
        200 => r.body_mut().with_config().limit(massimo).read_to_vec().map_err(|e| format!("Scaricamento interrotto ({e})")),
        stato => Err(descrivi(stato)),
    }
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

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn solo_indirizzi_di_internet() {
        for si in ["8.8.8.8", "140.82.121.4", "100.63.0.1", "100.128.0.1", "172.32.0.1", "2606:4700::1111", "::ffff:8.8.8.8", "64:ff9b::808:808", "2002:808:808::1"] {
            assert!(ip_pubblico(si.parse().unwrap()), "{si}");
        }
        for no in [
            "0.0.0.0", "0.1.2.3", "127.0.0.1", "127.9.9.9", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1", "224.0.0.1", "255.255.255.255",
            "::", "::1", "fe80::1", "fd00::1", "ff02::1", "::ffff:127.0.0.1", "::ffff:192.168.1.1", "::127.0.0.1", "64:ff9b::c0a8:101", "2002:c0a8:101::1",
        ] {
            assert!(!ip_pubblico(no.parse().unwrap()), "{no}");
        }
    }

    #[test]
    fn indirizzi_da_leggere() {
        for si in ["https://example.com/a", "http://example.com./", "https://8.8.8.8/"] {
            assert!(sembra_pubblico(si), "{si}");
        }
        for no in [
            "http://localhost/", "http://localhost./", "http://router/", "http://nas.local/", "http://nas.local./", "http://a.localhost/", "http://127.0.0.1/",
            "http://127.1/", "http://2130706433/", "http://0x7f.1/", "http://[::1]/", "http://192.168.1.1/", "http://[::ffff:192.168.1.1]/", "file:///c:/a", "",
        ] {
            assert!(!sembra_pubblico(no), "{no}");
        }
    }

    /// Fa passare per pubblico un server di prova; per tutto il resto decide `SoloInternet`.
    #[derive(Debug)]
    struct UnoPubblico(u16, SoloInternet);

    impl Resolver for UnoPubblico {
        fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
            if uri.port_u16() == Some(self.0) { self.1.0.resolve(uri, config, timeout) } else { self.1.resolve(uri, config, timeout) }
        }
    }

    /// Un sito pubblico che rinvia al PC dell'utente: la richiesta interna non deve partire.
    #[test]
    fn rinvio_di_un_sito_pubblico_verso_casa() {
        let (interno, sito) = (tiny_http::Server::http("127.0.0.1:0").unwrap(), tiny_http::Server::http("127.0.0.1:0").unwrap());
        let porta = |s: &tiny_http::Server| s.server_addr().to_ip().unwrap().port();
        let (casa, pubblica) = (porta(&interno), porta(&sito));
        let t = std::thread::spawn(move || {
            let verso = tiny_http::Header::from_bytes("Location", format!("http://127.0.0.1:{casa}/router")).unwrap();
            sito.recv().unwrap().respond(tiny_http::Response::empty(302).with_header(verso))
        });
        let agente = Agent::with_parts(configurazione(30, false), DefaultConnector::default(), UnoPubblico(pubblica, SoloInternet::default()));
        let errore = scarica(&agente, &format!("http://127.0.0.1:{pubblica}/"), None, None).err().unwrap();
        t.join().unwrap().unwrap();
        assert!(errore.contains("rete di casa"), "{errore}");
        assert!(interno.try_recv().unwrap().is_none());
    }

    #[test]
    fn nomi_verso_casa() {
        let interno = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let porta = interno.server_addr().to_ip().unwrap().port();
        for nome in ["127.0.0.1", "localhost"] {
            let (stato, errore) = scarica_o_stato(&agente(), &format!("http://{nome}:{porta}/"), None, None).err().unwrap();
            assert!(stato.is_none() && errore.contains("rete di casa"), "{errore}");
        }
        assert!(interno.try_recv().unwrap().is_none());
        // La stessa richiesta parte, se la fonte locale l'ha scelta l'utente.
        let t = std::thread::spawn(move || interno.recv().unwrap().respond(tiny_http::Response::from_string("ok")));
        assert_eq!(scarica(&agente_locale(), &format!("http://127.0.0.1:{porta}/"), None, None).unwrap().corpo, b"ok");
        t.join().unwrap().unwrap();
    }
}
