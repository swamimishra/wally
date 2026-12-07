//! Embeds the Wally Windows application icon and PE version metadata on Windows builds.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/wally.ico");
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/wally.ico");
        res.set("ProductName", "Wally");
        res.set("FileDescription", "Wally — Lightweight Daily Wallpaper");
        res.set("LegalCopyright", "Copyright (c) 2026 Swami Mishra (MIT)");
        if let Err(err) = res.compile() {
            println!("cargo:warning=winresource skipped: {err}");
        }
    }
}
