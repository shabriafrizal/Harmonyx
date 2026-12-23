fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    #[cfg(target_os = "windows")]
    {
        let mut res = winres::WindowsResource::new();
        res.set_language(0x0409); // English (US) so Explorer/PowerShell read VersionInfo cleanly.
        res.set_icon("icon.ico");
        // MinGW already links a default manifest; adding a second causes an .rsrc merge warning.
        if !cfg!(target_env = "gnu") {
            res.set_manifest_file("app.manifest");
        }
        if let Err(err) = res.compile() {
            println!("cargo:warning=Failed to embed Windows resources: {err}");
        } else if cfg!(target_env = "gnu") {
            if let Ok(out_dir) = std::env::var("OUT_DIR") {
                let obj = std::path::Path::new(&out_dir).join("resource.o");
                if obj.is_file() {
                    // GNU ld ignores unreferenced .a archives containing only .rsrc; link .o directly.
                    println!("cargo:rustc-link-arg={}", obj.display());
                }
            }
        }
    }
}
