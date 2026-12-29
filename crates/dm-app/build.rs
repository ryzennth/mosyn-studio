fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon.ico");
        res.set("ProductName", "Mosyn Studio");
        res.set("FileDescription", "Mosyn Studio — Desktop Motion Editor");
        res.set("CompanyName", "Mosyn Studio");
        res.set("OriginalFilename", "Mosyn.exe");
        res.set("InternalName", "Mosyn");
        res.set("FileVersion", env!("CARGO_PKG_VERSION"));
        res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        if let Err(e) = res.compile() {
            println!("cargo:warning=Failed to embed Windows icon resource: {e}");
        }
        println!("cargo:rerun-if-changed=../../assets/icon.ico");
    }
}
