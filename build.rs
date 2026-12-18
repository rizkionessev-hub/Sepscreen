// Menanam ikon ke sepscreen.exe (hanya saat build di Windows). Gagal tidak membatalkan build.
fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        if let Err(e) = res.compile() {
            println!("cargo:warning=gagal menanam ikon exe: {e}");
        }
        // ekspor penanda "pakai GPU performa tinggi" dari exe (dibaca driver NVIDIA/AMD)
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            println!("cargo:rustc-link-arg-bins=/EXPORT:NvOptimusEnablement,DATA");
            println!("cargo:rustc-link-arg-bins=/EXPORT:AmdPowerXpressRequestHighPerformance,DATA");
        }
    }
}
