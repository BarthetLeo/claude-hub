//! Intègre l'icône et les métadonnées Windows dans l'exe.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("FileDescription", "claude-hub");
        res.set("ProductName", "claude-hub");
        if let Err(e) = res.compile() {
            // Sans le SDK Windows (rc.exe), l'exe est construit sans icône.
            println!("cargo:warning=icône non intégrée : {e}");
        }
    }
}
