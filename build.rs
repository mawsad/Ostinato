fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        assert!(
            std::path::Path::new("icon.ico").exists(),
            "icon.ico not found in project root!"
        );
        let mut res = winres::WindowsResource::new();
        res.set_icon("icon.ico");
        res.set("ProductName", "Ostinato");
        res.set("FileDescription", "Ostinato Music Player");
        res.set("CompanyName", "Ostinato");
        res.set("OriginalFilename", "ostinato.exe");
        res.set("InternalName", "ostinato");
        res.set("LegalCopyright", "Ostinato");
        res.compile().expect("Failed to compile Windows icon/version resources");
    }
}
