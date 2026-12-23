fn main() {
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
