# Uji beban renderer (Auto Optimize)

`stress.rs` menjalankan renderer GPU OpenGL asli (`YuvRenderer`) dan `Optimizer` asli dengan sumber video 60 fps yang tidak
menunggu renderer, lalu menaikkan beban di tengah tes (detik 15-40) dan mencatat FPS tampil per 0,5 detik ke CSV.

Cara pakai (di folder proyek, bukan bagian build normal):

    mkdir -p src/bin && cp tools/stress.rs src/bin/stress.rs
    # siapkan frame uji I420 960x540 di /tmp/st.y /tmp/st.u /tmp/st.v
    cargo build --bin stress
    AUTO=0 DUR=110 OUT=/tmp/off.csv target/debug/stress   # Auto Optimize mati
    AUTO=1 DUR=110 OUT=/tmp/on.csv  target/debug/stress   # Auto Optimize nyala
    rm -r src/bin

Unit test pengendali: `cargo test optimizer`.
