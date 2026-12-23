#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Radar AI: notizie, video e uscite di modelli AI in un'unica finestra, tutto in locale.

mod app;
mod archivio;
mod argomenti;
mod fonti;
mod lettore;
mod novita;
mod pagina;
mod parlato;
mod rete;
mod salvati;
mod server;
mod uscite;

use app::{App, blocca};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::{NewWindowResponse, WebContext, WebViewBuilder};

const PORTA: u16 = 8737;

const AIUTO: &str = concat!(
    "Radar AI ",
    env!("CARGO_PKG_VERSION"),
    "\n\n  RadarAI                 apre la finestra\n  RadarAI --server [porta] solo server locale, da aprire nel browser\n  RadarAI --verifica FILE  aggiorna tutto una volta e scrive un riepilogo nel file\n  RadarAI --cartella DIR   usa un'altra cartella per fonti e archivio\n"
);

fn main() {
    solo_dll_di_windows();
    novita::rispondi_alla_prova();
    let mut argomenti = std::env::args().skip(1).peekable();
    let (mut solo_server, mut porta, mut cartella, mut verifica) = (false, PORTA, None, None);
    while let Some(a) = argomenti.next() {
        match a.as_str() {
            "--server" => {
                solo_server = true;
                if let Some(p) = argomenti.peek().and_then(|p| p.parse().ok()) {
                    porta = p;
                    argomenti.next();
                }
            }
            "--cartella" => cartella = argomenti.next().map(PathBuf::from),
            "--verifica" => verifica = argomenti.next().map(PathBuf::from),
            _ => return print!("{AIUTO}"),
        }
    }
    if let Err(e) = esegui(solo_server, porta, cartella.unwrap_or_else(cartella_predefinita), verifica) {
        avvisa(&e);
        std::process::exit(1);
    }
}

fn esegui(solo_server: bool, porta: u16, cartella: PathBuf, verifica: Option<PathBuf>) -> Result<(), String> {
    if let Some(file) = verifica {
        let app = Arc::new(App::nuova(&cartella)?);
        app.aggiorna();
        while app.avanzamento().0 {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        return std::fs::write(file, server::riepilogo(&app)).map_err(|e| e.to_string());
    }
    // Se il programma è già aperto, porto davanti la sua finestra invece di aprirne un'altra.
    let ereditata = novita::dopo_aggiornamento();
    if !solo_server && ereditata.is_none() && gia_aperto(porta) {
        return Ok(());
    }
    let apri = |p: u16| tiny_http::Server::http(("127.0.0.1", p)).ok().map(|s| (s, p));
    let (http, porta) = ereditata
        .and_then(|p| {
            // La versione precedente si sta chiudendo: aspetto che lasci la sua porta.
            (0..150).find_map(|_| apri(p).or_else(|| {
                std::thread::sleep(std::time::Duration::from_millis(100));
                None
            }))
        })
        .or_else(|| (porta..porta.saturating_add(20)).find_map(apri))
        .ok_or("Nessuna porta locale libera")?;
    novita::riordina();
    let app = Arc::new(App::nuova(&cartella)?);
    server::avvia(app.clone(), http, porta);
    app.clone().aggiornamento_periodico();
    let indirizzo = format!("http://127.0.0.1:{porta}/");
    if solo_server {
        println!("Radar AI è attivo su {indirizzo}");
        loop {
            std::thread::park();
        }
    }
    if let Err(e) = finestra(&app, &indirizzo, &cartella) {
        // Senza WebView2 il programma resta utilizzabile dal browser.
        eprintln!("Finestra non disponibile ({e}), apro il browser");
        app.con_finestra.store(false, SeqCst);
        open::that_detached(&indirizzo).map_err(|e| format!("Apri {indirizzo} nel browser ({e})"))?;
        loop {
            std::thread::park();
        }
    }
    Ok(())
}

fn finestra(app: &Arc<App>, indirizzo: &str, cartella: &Path) -> Result<(), String> {
    let ciclo = EventLoopBuilder::<()>::with_user_event().build();
    let finestra = WindowBuilder::new()
        .with_title("Radar AI")
        .with_inner_size(tao::dpi::LogicalSize::new(1280.0, 860.0))
        .with_min_inner_size(tao::dpi::LogicalSize::new(420.0, 480.0))
        .with_window_icon(icona())
        .build(&ciclo)
        .map_err(|e| e.to_string())?;
    let mut contesto = WebContext::new(Some(cartella.join("dati").join("finestra")));
    let base = indirizzo.to_owned();
    let vista = WebViewBuilder::new_with_web_context(&mut contesto)
        .with_url(indirizzo)
        // Gli articoli si aprono nel browser abituale, non dentro il programma.
        .with_new_window_req_handler(|url, _| {
            apri_nel_browser(&url);
            NewWindowResponse::Deny
        })
        .with_navigation_handler(move |url| {
            let interno = url.starts_with(&base) || url.starts_with("https://www.youtube-nocookie.com/") || url.starts_with("about:");
            if !interno {
                apri_nel_browser(&url);
            }
            interno
        })
        .build(&finestra)
        .map_err(|e| e.to_string())?;
    app.con_finestra.store(true, SeqCst);
    let messaggero = ciclo.create_proxy();
    *blocca(&app.mostra) = Some(Box::new(move || {
        let _ = messaggero.send_event(());
    }));
    ciclo.run(move |evento, _, controllo| {
        let _ = &vista;
        *controllo = ControlFlow::Wait;
        match evento {
            Event::UserEvent(()) => {
                finestra.set_minimized(false);
                finestra.set_visible(true);
                finestra.set_focus();
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *controllo = ControlFlow::Exit,
            _ => {}
        }
    })
}

fn apri_nel_browser(url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") {
        let _ = open::that_detached(url);
    }
}

fn gia_aperto(porta: u16) -> bool {
    let base = format!("http://127.0.0.1:{porta}");
    let agente: ureq::Agent =
        ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_millis(800))).build().into();
    let trovato = agente
        .get(format!("{base}/api/ping"))
        .call()
        .ok()
        .and_then(|mut r| r.body_mut().read_to_string().ok())
        .is_some_and(|t| t.contains("radar-ai"));
    trovato && agente.post(format!("{base}/api/mostra")).header("X-Radar", "1").send_empty().is_ok()
}

/// Accanto all'eseguibile, così il programma è portatile; se lì non si può scrivere, nei dati dell'utente.
fn cartella_predefinita() -> PathBuf {
    let accanto = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| ".".into());
    let prova = accanto.join(".radar-prova");
    if std::fs::write(&prova, b"").is_ok() {
        let _ = std::fs::remove_file(prova);
        return accanto;
    }
    let casa = std::env::var_os("LOCALAPPDATA").or(std::env::var_os("HOME")).map(PathBuf::from).unwrap_or(accanto);
    let dir = casa.join("RadarAI");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Tabellone giallo su blu, lo stesso disegno dell'icona del file.
fn icona() -> Option<tao::window::Icon> {
    const L: u32 = 32;
    let mut px = Vec::with_capacity((L * L * 4) as usize);
    for y in 0..L {
        for x in 0..L {
            let riga = (7..=10).contains(&y) || (14..=17).contains(&y) || (21..=24).contains(&y);
            let fine = if y < 12 { 25 } else if y < 19 { 20 } else { 14 };
            let giallo = riga && (6..=fine).contains(&x);
            px.extend_from_slice(if giallo { &[255, 201, 23, 255] } else { &[11, 60, 120, 255] });
        }
    }
    tao::window::Icon::from_rgba(px, L, L).ok()
}

/// Anche le DLL chieste mentre il programma gira si cercano solo fra quelle di Windows, mai nella sua cartella.
fn solo_dll_di_windows() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetDefaultDllDirectories(quali: u32) -> i32;
        }
        const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
        // SAFETY: nessun puntatore; riguarda solo questo processo.
        unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
    }
}

/// Il programma non ha una console: gli errori di avvio vanno mostrati in una finestra.
fn avvisa(messaggio: &str) {
    eprintln!("{messaggio}");
    #[cfg(all(windows, not(debug_assertions)))]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBoxW(h: *mut std::ffi::c_void, t: *const u16, c: *const u16, u: u32) -> i32;
        }
        let largo = |s: &str| std::ffi::OsStr::new(s).encode_wide().chain([0]).collect::<Vec<u16>>();
        let (t, c) = (largo(messaggio), largo("Radar AI"));
        // SAFETY: puntatori a stringhe UTF-16 terminate da zero, vive per tutta la chiamata.
        unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), 0x10) };
    }
}
