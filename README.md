# SepScreen

Mirror layar HP Android ke PC, ditulis dengan **Rust**, mekanisme seperti scrcpy (lewat ADB), lewat **USB** atau **WiFi (debugging nirkabel)**.
Satu file `sepscreen.exe` + folder `adb`. Tidak ada instalasi lain.

## Cara pakai
1. Di HP: Opsi Pengembang → aktifkan **Debugging USB** (untuk kabel) dan/atau **Debugging nirkabel** (untuk WiFi).
2. Jalankan `sepscreen.exe`. Jendela kecil muncul berisi daftar HP. Ikon di kiri nama menunjukkan jalurnya (ikon USB untuk kabel, ikon WiFi untuk nirkabel). HP dengan debugging nirkabel dicari dan disambungkan otomatis.
3. Tekan tombol hijau **Connect** di baris HP, langsung tersambung. Klik dua kali barisnya juga bisa. Tinggi jendela menu menyesuaikan isi.
4. Saat layar HP tampil, menu hilang dan hanya layar HP yang terlihat. Klik **X** (atau tekan `Esc`) untuk kembali ke menu awal; klik **X** di menu awal untuk keluar.
5. Jendela menu ukurannya tetap (tidak bisa digedein). Saat layar HP tampil, ukuran bisa diubah dari tepi kiri/kanan/bawah, dan jendela bisa dipindah dengan menyeret layar HP. Titlebar mini (setting, minimize, X) muncul saat mouse di bagian atas jendela.

### Overlay statistik (ikon gear di titlebar)
Seperti overlay di game: **FPS**, **Ping** (RTT ke HP, hanya WiFi; kabel USB tampil "USB"), **Delay** (waktu olah di PC dari video diterima sampai siap tampil), dan **Renderer** (API dan nama GPU/CPU yang dipakai).
Pilih mau tampil yang mana, gaya **Teks saja** atau **Grafik** (garis 30 detik terakhir), dan pojok posisinya. Tersimpan di `sepscreen.cfg`.
Overlay tembus pandang seperti overlay FPS di game: tanpa kotak latar, hanya teks bergaris tepi dan grafik tipis. Digambar di CPU ke bitmap alpha lalu ditampilkan sebagai jendela layered Windows (UpdateLayeredWindow), jadi tidak bergantung pada driver/GPU.
Overlay digambar di jendela terpisah yang dikecualikan dari capture Windows (`WDA_EXCLUDEFROMCAPTURE`, butuh Windows 10 versi 2004 atau lebih baru), jadi **tidak ikut terbaca di OBS Window Capture**. Titlebar mini tetap bagian dari jendela, jadi kalau mouse sedang di atasnya, ia ikut tertangkap.

### WiFi pertama kali (pairing, sekali saja per PC)
HP: Debugging nirkabel → *Pasangkan perangkat dengan kode penyambungan*. Di SepScreen buka **PAIRING WIFI** (link kecil di bawah menu), isi `IP:port pairing` dan kode 6 digit, tekan **Pair**. Setelah itu HP muncul sendiri di daftar.

### Opsi (tersimpan otomatis di `sepscreen.cfg`)
- **Resolusi**: 480p sampai 1920p, atau *Asli HP*. **FPS**: 15 sampai 60. **Bitrate**: 1 sampai 20 Mbps. Ketiganya dipilih terpisah.
- **Renderer** (dropdown di baris kedua): **Direct3D 11**, **OpenGL**, atau **Software**. Label menyebut API dan nama perangkat PC kamu, misalnya `Direct3D 11 (NVIDIA GeForce GTX 750 Ti)`, `OpenGL (...)`, `Software (Intel Core i5-6400)`. Berlaku saat sambung ulang. Kalau yang dipilih tidak tersedia, otomatis jatuh ke OpenGL lalu Software.
  - **Direct3D 11** (Windows): konversi warna, anti-aliasing, dan Frame Generation dikerjakan GPU lewat shader HLSL. Hasilnya digambar sebesar area tampil lalu diserahkan ke egui, jadi titlebar mini dan overlay tetap tampil normal.
  - **OpenGL**: sama, tapi lewat shader GLSL. Pilihan ini cocok kalau Direct3D 11 bermasalah di driver kamu, dan sebaliknya.
  - **Software**: semuanya di prosesor, tanpa shader. Frame Generation tetap tersedia, dihitung di CPU (lebih berat).
  Di PC dengan grafis Intel bawaan + kartu NVIDIA/AMD, SepScreen menyetel dirinya ke GPU *Performa tinggi* (Pengaturan Windows > Tampilan > Grafis, kunci HKCU, tanpa admin) dan restart sendiri sekali pada peluncuran pertama. Decode H.264 sendiri masih di CPU (OpenH264).
- **Suara HP**: audio HP diputar di speaker PC (butuh Android 11 ke atas). Matikan kalau WiFi lemah.
- Rotasi: saat HP diputar ke landscape/portrait, jendela otomatis menyesuaikan (tinggi tetap, lebar mengikuti), jadi tidak mengecil.

### Kalau di WiFi 2,4 GHz masih patah-patah
Coba resolusi 720p, 3 Mbps, 30 fps, dan matikan Suara HP. Kalau antrean video menumpuk, SepScreen otomatis loncat ke keyframe berikutnya, jadi tidak jadi slow motion yang makin telat.

## Build
Otomatis lewat GitHub Actions (`.github/workflows/build.yml`): push ke `main`, lalu ambil hasil di tab Actions → artifact **SepScreen-windows** (sudah berisi `adb`).
Manual: Rust 1.81+, `cargo build --release`, lalu taruh folder `adb` (dari Android platform-tools) di sebelah exe.

## Cara kerja
- Server scrcpy (`assets/scrcpy-server.jar`, v5.1, Apache-2.0) ditanam di exe, dikirim ke HP lewat `adb push`, dijalankan dengan `app_process`.
- Video H.264 mentah dibaca lewat `adb forward`, di-decode memakai OpenH264, ditampilkan dengan egui (OpenGL).
- Versi server harus sama dengan `SERVER_VERSION` di `src/stream.rs`. Kalau mengganti jar, ganti juga konstanta itu.

## Status
Menampilkan layar dan suara (belum ada kontrol sentuh/keyboard).
Audio memakai PCM mentah 48 kHz stereo (sekitar 1,5 Mbps), tanpa decoder tambahan.

Lisensi: kode SepScreen bebas dipakai; scrcpy-server © Genymobile (Apache-2.0); OpenH264 © Cisco (BSD).

## Pengaturan kualitas (v0.3)

- **Resolusi**: 480p sampai 1920p, plus 2K (2560) dan 4K (3840). Angkanya sisi terpanjang layar HP.
- **FPS**: 15 sampai 144 (ditambah 90, 120, 144). HP harus mendukung, dan encoder HP bisa membatasi.
- **Bitrate**: sampai 50 Mbps (resolusi tinggi butuh bitrate besar).
- **Renderer**: tulisannya menyesuaikan PC, misalnya `GPU (NVIDIA GeForce GTX 750 Ti)` atau `CPU (Intel Core i5-6400)`.
- **AA (anti-aliasing)**: Mati, 2x, 4x, 8x, 16x, di kanan dropdown Renderer. Di renderer GPU ini supersampling di shader
  (N sampel per piksel layar), terasa saat video diperkecil ke jendela. Di renderer CPU berupa mipmap (aktif bila tidak Mati).
  Makin tinggi makin berat bagi GPU.
- Versi build tampil kecil di titlebar (mis. `v0.3`) supaya jelas build mana yang jalan.

- v0.4: overlay statistik diganti ke jendela layered (bitmap alpha per-piksel) supaya benar-benar tembus pandang di semua GPU.
- v0.5: **Frame Generation** (Mati / 2x / 3x / 4x), hanya di renderer OpenGL. Menyisipkan frame buatan di antara frame HP
  lewat interpolasi gerak di shader GPU (block-matching di luma yang diperkecil 4x, blok 8x8, jangkauan sekitar 40 piksel video
  per frame, lalu kedua frame digeser sepanjang gerak dan dicampur; area yang gerakannya tidak cocok memakai frame terdekat).
  Bukan AI neural dan tidak butuh RTX. Menambah delay sekitar (n-1)/n interval frame. Tidak bisa memulihkan frame yang tidak
  pernah sampai (patah karena jaringan). Artefak bisa muncul di tepi objek yang bergerak cepat. Jeda antar frame > 0,12 detik
  (layar diam lalu berubah) tidak diinterpolasi.
- Label renderer menyebut API-nya: `OpenGL (nama GPU)` dan `Software (nama CPU)`.

- v0.6: **pilihan renderer bertambah: Direct3D 11 / OpenGL / Software**, dan **Frame Generation kini tersedia di ketiganya**.
  - Direct3D 11 (`src/d3d11.rs`, shader di `src/shaders/*.hlsl`): crate `windows`, shader dikompilasi saat jalan lewat
    `d3dcompiler_47.dll` bawaan Windows 10 (tidak ada DLL tambahan yang perlu dibawa). Algoritma Frame Generation sama
    dengan versi OpenGL (luma 4x, block-matching 8x8, geser dua frame sepanjang gerak lalu campur).
  - Software (`src/fg_cpu.rs`): Frame Generation di CPU, multi-thread. Pencarian gerak kasar tiap 2 piksel (+-12) lalu
    dirapikan setengah piksel. Video di atas ~1 juta piksel diproses pada ukuran lebih kecil supaya CPU tidak kewalahan.
  - Kalau Direct3D 11 gagal (driver/shader) saat sambung atau saat berjalan, SepScreen pindah sendiri ke OpenGL.
  - Frame Generation tetap interpolasi gerak klasik, bukan jaringan neural (RIFE/DLSS). Ia memperhalus gerakan, tapi tidak
    bisa membuat frame yang tidak pernah sampai dari HP (patah karena jaringan) dan bisa menimbulkan artefak di tepi objek
    yang bergerak cepat.
