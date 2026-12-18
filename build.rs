// Menanam ikon ke sepscreen.exe (hanya saat build di Windows). Gagal tidak membatalkan build.
fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        if let Err(e) = res.compile() {
            println!("cargo:warning=gagal menanam ikon exe: {e}");
        }
    }
}
