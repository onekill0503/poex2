fn main() {
    println!("cargo:rerun-if-changed=assets/logo/poex2.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    // Cross-building from Linux/macOS: set WINDRES / AR via env, e.g.
    // WINDRES=x86_64-w64-mingw32-windres (see README, "Build & release").
    if let Ok(w) = std::env::var("WINDRES") {
        res.set_windres_path(&w);
    }
    res.set_icon("assets/logo/poex2.ico")
        .set("ProductName", "PoEx2")
        .set("FileDescription", "PoEx2 price-check overlay")
        .set("LegalCopyright", "PoEx2 contributors")
        .set("OriginalFilename", "poex2.exe");
    res.compile().expect("embed windows resources");
}
