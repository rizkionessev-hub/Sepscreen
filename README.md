# SepScreen

Mirror layar HP Android ke PC, ditulis dengan **Rust**, mekanisme seperti scrcpy (lewat ADB), lewat **USB** atau **WiFi (debugging nirkabel)**.
Satu file `sepscreen.exe` + folder `adb`. Tidak ada instalasi lain.

## Cara pakai
1. Di HP: Opsi Pengembang → aktifkan **Debugging USB** (untuk kabel) dan/atau **Debugging nirkabel** (untuk WiFi).
2. Jalankan `sepscreen.exe`. Jendela kecil muncul: daftar HP di atas, tombol **USB** dan **WiFi** di bawah.
3. Tekan salah satu tombol, langsung tersambung. Klik dua kali HP di daftar juga langsung menyambung.
4. Saat layar HP tampil, menu hilang dan hanya layar HP yang terlihat. Klik **X** (atau tekan `Esc`) untuk kembali ke menu awal; klik **X** di menu awal untuk keluar.

### WiFi pertama kali (pairing, sekali saja per PC)
HP: Debugging nirkabel → *Pasangkan perangkat dengan kode penyambungan*. Di SepScreen buka **Opsi**, isi `IP:port pairing` dan kode 6 digit, tekan **Pair**. Setelah itu cukup tombol **WiFi**.

### Kalau di WiFi 2,4 GHz masih patah-patah
Buka **Opsi** → **Kualitas** → pilih **Hemat** (720p, 3 Mbps). Kalau antrean video menumpuk, SepScreen otomatis loncat ke keyframe berikutnya, jadi tidak jadi slow motion yang makin telat.

## Build
Otomatis lewat GitHub Actions (`.github/workflows/build.yml`): push ke `main`, lalu ambil hasil di tab Actions → artifact **SepScreen-windows** (sudah berisi `adb`).
Manual: Rust 1.81+, `cargo build --release`, lalu taruh folder `adb` (dari Android platform-tools) di sebelah exe.

## Cara kerja
- Server scrcpy (`assets/scrcpy-server.jar`, v5.1, Apache-2.0) ditanam di exe, dikirim ke HP lewat `adb push`, dijalankan dengan `app_process`.
- Video H.264 mentah dibaca lewat `adb forward`, di-decode memakai OpenH264, ditampilkan dengan egui (OpenGL).
- Versi server harus sama dengan `SERVER_VERSION` di `src/stream.rs`. Kalau mengganti jar, ganti juga konstanta itu.

## Status
Versi awal: hanya menampilkan layar (belum ada kontrol sentuh/keyboard dan audio).
Belum diuji di HP sungguhan; yang sudah diuji: kompilasi dan pipeline decode (`cargo test`).

Lisensi: kode SepScreen bebas dipakai; scrcpy-server © Genymobile (Apache-2.0); OpenH264 © Cisco (BSD).
