fn item_icons() {
    println!("cargo:rerun-if-changed=assets/items");
    let root = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/items");
    let tsv = std::fs::read_to_string(root.join("index.tsv")).expect("assets/items/index.tsv");
    let mut ids: Vec<&str> = Vec::new();
    let mut rows = String::new();
    for (name, file) in tsv.lines().filter_map(|l| l.split_once('\t')) {
        let file = file.trim();
        let id = ids.iter().position(|f| *f == file).unwrap_or_else(|| {
            ids.push(file);
            ids.len() - 1
        });
        rows += &format!("({:?}, F{id}), ", name.trim());
    }
    let mut out = String::new();
    for (i, f) in ids.iter().enumerate() {
        out += &format!("static F{i}: &[u8] = include_bytes!({:?});\n", root.join(f).to_str().unwrap());
    }
    out += &format!("static ITEM_ICONS: &[(&str, &[u8])] = &[{rows}];\n");
    std::fs::write(std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("item_icons.rs"), out).unwrap();
}

fn main() {
    item_icons();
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
