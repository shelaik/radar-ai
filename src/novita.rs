//! Nuove versioni del programma: avvisa quando ne esce una su GitHub e, solo se l'utente lo chiede, la mette al
//! posto di questa. Da dove scaricare è scritto qui: né la pagina né la risposta di GitHub possono cambiarlo.

use crate::app::{App, blocca};
use crate::rete;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

const ULTIMA: &str = "https://api.github.com/repos/shelaik/radar-ai/releases/latest";
const PUBBLICATE: &str = "https://github.com/shelaik/radar-ai/releases";
const PROGRAMMA: &str = "RadarAI.exe";
const QUESTA: &str = env!("CARGO_PKG_VERSION");
const MASSIMO: u64 = 64 * 1024 * 1024;
pub const ORE_FRA_CONTROLLI: i64 = 12;

/// Con questa variabile il programma dice solo se è la versione indicata: serve a provare quello appena scaricato.
const PROVA: &str = "RADAR_AI_PROVA";
/// Porta che la versione precedente sta per lasciare a questa.
const RIAVVIO: &str = "RADAR_AI_RIAVVIO";

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Nuova {
    pub versione: String,
    pub pagina: String,
    /// Falso se non si può installare da qui: resta il collegamento alla pagina.
    pub installabile: bool,
    #[serde(skip)]
    file: Option<File>,
}

#[derive(Clone, Debug, PartialEq)]
struct File {
    byte: u64,
    sha256: String,
}

/// Solo numeri: tre, separati da punti.
fn numeri(versione: &str) -> Option<[u32; 3]> {
    let mut parti = versione.split('.').map(|p| {
        let cifre = !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit());
        cifre.then(|| p.parse::<u32>().ok()).flatten()
    });
    let v = [parti.next()??, parti.next()??, parti.next()??];
    parti.next().is_none().then_some(v)
}

/// La versione descritta da GitHub, se è più recente di `questa`.
fn piu_recente(risposta: &[u8], questa: &str) -> Result<Option<Nuova>, String> {
    let v: Value = serde_json::from_slice(risposta).map_err(|_| "Risposta di GitHub non leggibile")?;
    let numero = v["tag_name"].as_str().and_then(|t| t.strip_prefix('v')).and_then(numeri).ok_or("Risposta di GitHub inattesa")?;
    if v["draft"] == true || v["prerelease"] == true || Some(numero) <= numeri(questa) {
        return Ok(None);
    }
    // Il nome si ricompone dai numeri: ciò che arriva da fuori non entra così com'è negli indirizzi.
    let versione = numero.map(|n| n.to_string()).join(".");
    let file = v["assets"].as_array().into_iter().flatten().find(|a| a["name"] == PROGRAMMA).and_then(|a| {
        let sha256 = a["digest"].as_str()?.strip_prefix("sha256:")?.to_lowercase();
        let byte = a["size"].as_u64().filter(|b| (1..=MASSIMO).contains(b))?;
        (sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit())).then_some(File { byte, sha256 })
    });
    Ok(Some(Nuova { pagina: format!("{PUBBLICATE}/tag/v{versione}"), installabile: cfg!(windows) && file.is_some(), versione, file }))
}

/// Chiede a GitHub qual è l'ultima versione pubblicata.
pub fn controlla(app: &App) -> Result<Option<Nuova>, String> {
    let r = rete::scarica(&rete::agente_programma(), ULTIMA, None, None)?;
    let nuova = piu_recente(&r.corpo, QUESTA)?;
    blocca(&app.nuova).clone_from(&nuova);
    Ok(nuova)
}

/// Scarica l'ultima versione, la controlla e la mette al posto di questa. Se riesce, il programma nuovo è già
/// partito e aspetta che questo si chiuda. Se qualcosa non va, tutto resta com'era.
pub fn installa(app: &App, porta: u16) -> Result<(), String> {
    if app.installo.swap(true, SeqCst) {
        return Err("L'aggiornamento è già in corso".into());
    }
    let esito = scarica_e_sostituisci(app, porta);
    if esito.is_err() {
        app.installo.store(false, SeqCst);
    }
    esito
}

fn scarica_e_sostituisci(app: &App, porta: u16) -> Result<(), String> {
    // Richiedo la descrizione adesso: dall'avviso possono essere passati giorni.
    let nuova = controlla(app)?.ok_or("Hai già l'ultima versione")?;
    let file = nuova.file.filter(|_| nuova.installabile).ok_or("Questa versione si può solo scaricare dalla sua pagina")?;
    let indirizzo = format!("{PUBBLICATE}/download/v{}/{PROGRAMMA}", nuova.versione);
    let byte = rete::scarica_fino_a(&rete::agente_programma(), &indirizzo, file.byte)?;
    integro(&byte, &file)?;
    let questo = std::env::current_exe().map_err(|e| e.to_string())?;
    let posti = Posti::accanto_a(&questo);
    let esito = sostituisci(&posti, &byte, &nuova.versione, |exe| riapri(exe, porta));
    let _ = std::fs::remove_file(&posti.nuovo);
    esito
}

/// Avvia la versione nuova con le stesse opzioni di questa.
#[cfg(windows)]
fn riapri(exe: &Path, porta: u16) -> std::io::Result<()> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCommandLineW() -> *const u16;
    }
    // SAFETY: Windows restituisce la riga di comando del programma, chiusa da uno zero e valida finché è aperto.
    let mut riga = unsafe {
        let inizio = GetCommandLineW();
        let lunga = (0..).take_while(|&i| *inizio.add(i) != 0).count();
        std::slice::from_raw_parts(inizio, lunga + 1).to_vec()
    };
    // SAFETY: su Windows si può fare anche con altri thread aperti.
    unsafe { std::env::set_var(RIAVVIO, porta.to_string()) };
    let esito = avvia_senza_eredita(exe, &mut riga);
    // SAFETY: come sopra.
    unsafe { std::env::remove_var(RIAVVIO) };
    esito
}

/// Come `Command`, che però passerebbe al nuovo programma anche le connessioni aperte del server: resterebbero vive
/// senza che nessuno risponda, e il browser aspetterebbe a lungo su quelle.
#[cfg(windows)]
fn avvia_senza_eredita(exe: &Path, riga: &mut [u16]) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    type Maniglia = *mut std::ffi::c_void;
    #[repr(C)]
    struct Avvio {
        lunga: u32,
        testi: [*mut u16; 3],
        misure: [u32; 7],
        opzioni: u32,
        finestra: u16,
        riservato: u16,
        riservati: *mut u8,
        flussi: [Maniglia; 3],
    }
    #[repr(C)]
    struct Avviato {
        processo: Maniglia,
        thread: Maniglia,
        numeri: [u32; 2],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        #[rustfmt::skip]
        fn CreateProcessW(
            exe: *const u16, riga: *mut u16, sicurezza: *const u8, del_thread: *const u8, eredita: i32, opzioni: u32,
            ambiente: *const u8, cartella: *const u16, avvio: *const Avvio, avviato: *mut Avviato,
        ) -> i32;
        fn CloseHandle(m: Maniglia) -> i32;
    }
    const STARTF_USESTDHANDLES: u32 = 0x100;
    if riga.last() != Some(&0) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let exe: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    // I tre flussi restano vuoti: quelli di questo programma non varrebbero nell'altro.
    let avvio = Avvio {
        lunga: size_of::<Avvio>() as u32,
        testi: [null_mut(); 3],
        misure: [0; 7],
        opzioni: STARTF_USESTDHANDLES,
        finestra: 0,
        riservato: 0,
        riservati: null_mut(),
        flussi: [null_mut(); 3],
    };
    let mut avviato = Avviato { processo: null_mut(), thread: null_mut(), numeri: [0; 2] };
    // SAFETY: i testi finiscono con uno zero, le strutture hanno la forma che Windows si aspetta e vivono per tutta la chiamata.
    unsafe {
        if CreateProcessW(exe.as_ptr(), riga.as_mut_ptr(), null(), null(), 0, 0, null(), null(), &avvio, &mut avviato) == 0 {
            return Err(std::io::Error::last_os_error());
        }
        CloseHandle(avviato.thread);
        CloseHandle(avviato.processo);
    }
    Ok(())
}

/// Altrove l'aggiornamento si fa a mano (vedi `installabile`).
#[cfg(not(windows))]
fn riapri(_: &Path, _: u16) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

fn integro(byte: &[u8], atteso: &File) -> Result<(), String> {
    if byte.len() as u64 != atteso.byte || sha256(byte).as_deref() != Some(&atteso.sha256) {
        return Err("Il file scaricato non corrisponde a quello pubblicato: non l'ho installato. Riprova più tardi".into());
    }
    Ok(())
}

struct Posti {
    programma: PathBuf,
    nuovo: PathBuf,
    precedente: PathBuf,
}

impl Posti {
    fn accanto_a(programma: &Path) -> Self {
        Self { programma: programma.into(), nuovo: programma.with_extension("nuovo.exe"), precedente: programma.with_extension("precedente.exe") }
    }
}

/// Un programma aperto non si può sovrascrivere, ma si può rinominare: il percorso resta lo stesso, quindi
/// collegamenti e icone fissate aprono la versione nuova.
fn sostituisci<T>(p: &Posti, byte: &[u8], versione: &str, avvia: impl FnOnce(&Path) -> std::io::Result<T>) -> Result<T, String> {
    std::fs::write(&p.nuovo, byte).map_err(|e| format!("Non posso scrivere nella cartella del programma ({e}). Scarica la versione nuova dalla sua pagina"))?;
    if !funziona(&p.nuovo, versione) {
        return Err("La versione nuova non parte su questo PC, forse l'antivirus la blocca: tengo quella attuale".into());
    }
    let _ = std::fs::remove_file(&p.precedente);
    std::fs::rename(&p.programma, &p.precedente).map_err(|e| format!("Non riesco a sostituire il programma ({e})"))?;
    let ripristina = |motivo: String| {
        let _ = std::fs::remove_file(&p.programma);
        match std::fs::rename(&p.precedente, &p.programma) {
            Ok(()) => format!("{motivo}: tengo la versione attuale"),
            Err(_) => format!("{motivo}. La versione attuale ora si chiama {}", p.precedente.display()),
        }
    };
    std::fs::rename(&p.nuovo, &p.programma).map_err(|e| ripristina(format!("Non riesco a sostituire il programma ({e})")))?;
    avvia(&p.programma).map_err(|e| ripristina(format!("La versione nuova non parte ({e})")))
}

/// Prima di fidarsi del file scaricato lo si avvia una volta: deve partire e dire di essere la versione attesa.
fn funziona(exe: &Path, versione: &str) -> bool {
    let Ok(mut p) = Command::new(exe).env(PROVA, versione).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    let inizio = Instant::now();
    // Il primo avvio può essere lento: l'antivirus esamina il file.
    while inizio.elapsed() < Duration::from_secs(40) {
        match p.try_wait() {
            Ok(Some(s)) => return s.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => break,
        }
    }
    let _ = p.kill();
    let _ = p.wait();
    false
}

/// Da chiamare all'avvio: risponde alla prova di `funziona`, se è per quello che il programma è stato aperto.
pub fn rispondi_alla_prova() {
    if let Some(v) = std::env::var_os(PROVA) {
        std::process::exit(if v == QUESTA { 0 } else { 3 });
    }
}

/// La porta da ereditare, se il programma è stato riaperto dopo un aggiornamento.
pub fn dopo_aggiornamento() -> Option<u16> {
    let porta = std::env::var(RIAVVIO).ok()?.parse().ok();
    // SAFETY: si chiama all'avvio, prima di creare altri thread. I programmi aperti da qui non devono ereditarla.
    unsafe { std::env::remove_var(RIAVVIO) };
    porta
}

/// Toglie i file lasciati da un aggiornamento, appena la versione precedente si è chiusa.
pub fn riordina() {
    let Ok(exe) = std::env::current_exe() else { return };
    let p = Posti::accanto_a(&exe);
    let _ = std::fs::remove_file(&p.nuovo);
    std::thread::spawn(move || {
        for _ in 0..20 {
            std::thread::sleep(Duration::from_secs(3));
            if !p.precedente.exists() || std::fs::remove_file(&p.precedente).is_ok() {
                break;
            }
        }
    });
}

#[cfg(windows)]
fn sha256(byte: &[u8]) -> Option<String> {
    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptHash(algoritmo: usize, segreto: *const u8, n: u32, dati: *const u8, quanti: u32, impronta: *mut u8, lunga: u32) -> i32;
    }
    const BCRYPT_SHA256_ALG_HANDLE: usize = 0x41;
    let mut impronta = [0u8; 32];
    let quanti = u32::try_from(byte.len()).ok()?;
    // SAFETY: i puntatori e le lunghezze sono quelli dei due vettori, vivi per tutta la chiamata.
    let esito = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, std::ptr::null(), 0, byte.as_ptr(), quanti, impronta.as_mut_ptr(), 32) };
    (esito == 0).then(|| impronta.iter().map(|b| format!("{b:02x}")).collect())
}

/// Altrove l'aggiornamento si fa a mano (vedi `installabile`).
#[cfg(not(windows))]
fn sha256(_: &[u8]) -> Option<String> {
    None
}

#[cfg(test)]
mod test {
    use super::*;
    use serde_json::json;

    const IMPRONTA: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn risposta(tag: &str, cambia: impl FnOnce(&mut Value)) -> Vec<u8> {
        let mut v = json!({
            "tag_name": tag, "draft": false, "prerelease": false, "html_url": "https://altrove.example/",
            "assets": [
                { "name": "SHA256SUMS.txt", "size": 1, "digest": "sha256:00" },
                { "name": "RadarAI.exe", "size": 3, "digest": format!("sha256:{IMPRONTA}"), "browser_download_url": "https://altrove.example/falso.exe" },
            ],
        });
        cambia(&mut v);
        v.to_string().into_bytes()
    }

    #[test]
    fn solo_versioni_piu_recenti() {
        let versione = |tag: &str, questa: &str| piu_recente(&risposta(tag, |_| ()), questa).unwrap().map(|n| n.versione);
        for (tag, questa) in [("v1.4.3", "1.4.2"), ("v1.10.0", "1.9.9"), ("v2.0.0", "1.99.99"), ("v1.4.10", "1.4.9")] {
            assert_eq!(versione(tag, questa).as_deref(), tag.strip_prefix('v'), "{tag}");
        }
        for (tag, questa) in [("v1.4.2", "1.4.2"), ("v1.4.1", "1.4.2"), ("v1.9.9", "1.10.0"), ("v0.99.99", "1.0.0")] {
            assert_eq!(versione(tag, questa), None, "{tag}");
        }
        for tag in ["1.4.3", "v1.4", "v1.4.3.1", "v1.4.3-beta", "v1.4.x", "v+1.4.3", "v1..3", "v1.4.3/../../altro", "v9999999.0.0", ""] {
            assert!(piu_recente(&risposta(tag, |_| ()), "1.0.0").is_err(), "{tag}");
        }
        for campo in ["draft", "prerelease"] {
            assert_eq!(piu_recente(&risposta("v9.0.0", |v| v[campo] = true.into()), "1.0.0").unwrap(), None);
        }
        assert!(piu_recente(b"<html>", "1.0.0").is_err() && piu_recente(br#"{"message":"rate limit"}"#, "1.0.0").is_err());
    }

    #[test]
    fn indirizzi_mai_dalla_risposta() {
        let n = piu_recente(&risposta("v01.4.3", |_| ()), "1.4.2").unwrap().unwrap();
        assert_eq!((n.pagina.as_str(), n.installabile), ("https://github.com/shelaik/radar-ai/releases/tag/v1.4.3", cfg!(windows)));
        assert!(!serde_json::to_string(&n).unwrap().contains("altrove"));
    }

    #[test]
    fn senza_impronta_non_si_installa() {
        for (campo, valore) in [
            ("digest", Value::Null), ("digest", json!("sha256:abc")), ("digest", json!(format!("sha512:{IMPRONTA}"))), ("digest", json!(format!("sha256:{}", "g".repeat(64)))),
            ("size", json!(0)), ("size", json!(MASSIMO + 1)), ("name", json!("Altro.exe")),
        ] {
            let n = piu_recente(&risposta("v9.0.0", |v| v["assets"][1][campo] = valore.clone()), "1.0.0").unwrap().unwrap();
            assert!(!n.installabile && n.file.is_none(), "{campo}: {valore}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn file_alterato_rifiutato() {
        let atteso = File { byte: 3, sha256: IMPRONTA.into() };
        assert_eq!(integro(b"abc", &atteso), Ok(()));
        for altro in [&b"abd"[..], b"ab", b"abcd", b""] {
            assert!(integro(altro, &atteso).is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn le_connessioni_non_passano_alla_versione_nuova() {
        use std::io::Read;
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut browser = std::net::TcpStream::connect(server.local_addr().unwrap()).unwrap();
        browser.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let (connessione, _) = server.accept().unwrap();
        // Un programma che resta aperto circa 4 secondi.
        let mut riga: Vec<u16> = "ping -n 5 127.0.0.1\0".encode_utf16().collect();
        avvia_senza_eredita(Path::new(r"C:\Windows\System32\ping.exe"), &mut riga).unwrap();
        drop(connessione);
        assert_eq!(browser.read(&mut [0; 1]).unwrap(), 0, "la connessione deve chiudersi");
        assert!(avvia_senza_eredita(Path::new(r"C:\non-esiste.exe"), &mut riga).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn se_qualcosa_non_va_resta_la_versione_di_prima() {
        let cartella = std::env::temp_dir().join(format!("radar-ai-novita-{}", std::process::id()));
        std::fs::create_dir_all(&cartella).unwrap();
        let p = Posti::accanto_a(&cartella.join("RadarAI.exe"));
        let attuale = || std::fs::read(&p.programma).unwrap();
        std::fs::write(&p.programma, b"vecchio").unwrap();
        // Non è un programma.
        assert!(sostituisci::<()>(&p, b"niente", "1.0.0", |_| unreachable!()).is_err());
        assert_eq!(attuale(), b"vecchio");
        // Parte (whoami esce con 0), ma poi l'avvio vero non riesce: si torna indietro.
        let vero = std::fs::read(r"C:\Windows\System32\whoami.exe").unwrap();
        let e = sostituisci::<()>(&p, &vero, "1.0.0", |_| Err(std::io::Error::other("bloccato"))).err().unwrap();
        assert!(e.contains("tengo la versione attuale"), "{e}");
        assert!(attuale() == b"vecchio" && !p.precedente.exists());
        // Riesce: il percorso è lo stesso, la versione di prima resta accanto finché non si chiude.
        let mut figlio = sostituisci(&p, &vero, "1.0.0", |exe| Command::new(exe).stdout(Stdio::null()).spawn()).unwrap();
        figlio.wait().unwrap();
        assert!(attuale() == vero && std::fs::read(&p.precedente).unwrap() == b"vecchio" && !p.nuovo.exists());
        std::fs::remove_dir_all(cartella).unwrap();
    }
}
