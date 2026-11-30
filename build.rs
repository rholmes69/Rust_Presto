//! Embeds the application icon and version info into puppeteer.exe on Windows,
//! so Explorer, the taskbar and desktop shortcuts show the Puppeteer RS badge.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icons/puppeteer.ico");
    #[cfg(windows)]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
            && std::path::Path::new("assets/icons/puppeteer.ico").exists()
        {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/icons/puppeteer.ico")
                .set("ProductName", "Puppeteer RS")
                .set("FileDescription", "Puppeteer RS character animation");
            // A missing resource compiler shouldn't break the build; just skip the icon.
            if let Err(e) = res.compile() {
                println!("cargo:warning=could not embed the Windows icon ({e}); the build continues without it");
            }
        }
    }
}
