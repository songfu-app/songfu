//! The Windows exe's resources: the app icon (Explorer, the taskbar, shortcuts) and its version information.

#[cfg_attr(not(windows), allow(clippy::needless_return))] // the early return is only needless off Windows
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/songfu.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icons/songfu.ico")
            .set("ProductName", "SongFu")
            .set(
                "FileDescription",
                "SongFu: turn any song into a play-along lesson (built on quickRS)",
            )
            .set("OriginalFilename", "quickrs.exe")
            .set("InternalName", "quickrs");
        if let Err(e) = res.compile() {
            // no Windows SDK resource compiler: the exe works, just without its icon in Explorer
            println!("cargo:warning=the exe has no icon resource: {e}");
        }
    }
}
