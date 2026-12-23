fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc") {
        // Le DLL si cercano solo fra quelle di Windows (0x800): una falsa messa accanto a RadarAI.exe non viene caricata.
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
        // secur32 ne richiama un'altra, a cui l'opzione qui sopra non si applica: la si carica solo quando serve,
        // cioè dopo che il programma ha detto a Windows dove cercare (vedi `solo_dll_di_windows`).
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:secur32.dll");
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
    }
    println!("cargo:rerun-if-changed=risorse/icona.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("risorse/icona.ico");
        r.set("ProductName", "Radar AI");
        r.set("FileDescription", "Radar AI");
        if let Err(e) = r.compile() {
            println!("cargo:warning=Icona non inclusa: {e}");
        }
    }
}
