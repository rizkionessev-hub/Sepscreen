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
Seperti overlay di game: **FPS**, **Ping** (RTT ke HP, hanya WiFi; kabel USB tampil "USB"), **Delay** (waktu olah di PC dari video diterima sampai siap tampil), dan **Renderer** (nama GPU OpenGL).
Pilih mau tampil yang mana, gaya **Teks saja** atau **Grafik** (garis 30 detik terakhir), dan pojok posisinya. Tersimpan di `sepscreen.cfg`.
Overlay tembus pandang seperti overlay FPS di game: tanpa kotak latar, hanya teks bergaris tepi dan grafik tipis. Digambar di CPU ke bitmap alpha lalu ditampilkan sebagai jendela layered Windows (UpdateLayeredWindow), jadi tidak bergantung pada driver/GPU.
Overlay digambar di jendela terpisah yang dikecualikan dari capture Windows (`WDA_EXCLUDEFROMCAPTURE`, butuh Windows 10 versi 2004 atau lebih baru), jadi **tidak ikut terbaca di OBS Window Capture**. Titlebar mini tetap bagian dari jendela, jadi kalau mouse sedang di atasnya, ia ikut tertangkap.

### WiFi pertama kali (pairing, sekali saja per PC)
HP: Debugging nirkabel → *Pasangkan perangkat dengan kode penyambungan*. Di SepScreen buka **PAIRING WIFI** (link kecil di bawah menu), isi `IP:port pairing` dan kode 6 digit, tekan **Pair**. Setelah itu HP muncul sendiri di daftar.

### Opsi (tersimpan otomatis di `sepscreen.cfg`)
- **Resolusi**: 480p sampai 1920p, atau *Asli HP*. **FPS**: 15 sampai 60. **Bitrate**: 1 sampai 20 Mbps. Ketiganya dipilih terpisah.
- **Renderer** (dropdown paling kanan): **GPU** mengubah warna video di kartu grafis lewat shader OpenGL (lebih ringan di CPU), **CPU** jalur lama. Kalau driver tidak mendukung, otomatis CPU. Berlaku saat sambung ulang. Di PC dengan grafis Intel bawaan + kartu NVIDIA/AMD, SepScreen menyetel dirinya ke GPU *Performa tinggi* (Pengaturan Windows > Tampilan > Grafis, kunci HKCU, tanpa admin) dan restart sendiri sekali pada peluncuran pertama, supaya Renderer terbaca kartu NVIDIA/AMD, bukan Intel. Decode H.264 sendiri masih di CPU (OpenH264).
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
- Label renderer menyebut API-nya: `OpenGL (nama GPU)` dan `Software (nama CPU)`. Direct3D 11 tidak tersedia: kerangka UI (egui/eframe)
  hanya punya backend OpenGL dan wgpu (Direct3D 12 / Vulkan / OpenGL).
- v0.6: **Auto Optimize** dan **pilihan API grafis**.
  - Auto Optimize memantau frame yang tidak terkejar renderer (frame tertimpa di kotak surat) dan kenaikan delay. Kalau renderer
    kewalahan, Frame Generation lalu Anti-aliasing diturunkan bertahap, dan dinaikkan lagi setelah tenang (dengan backoff supaya
    tidak bolak-balik). Pengendali umpan-balik, bukan jaringan neural. Status tampil di overlay (baris Optimize). Uji: lihat `tools/`.
  - API grafis di menu: OpenGL, Direct3D 12 (Windows), Vulkan, Software (CPU). Direct3D 11 dan OpenGL ES tampil nonaktif karena
    kerangka UI (egui/eframe) tidak punya backend itu. Pindah antara OpenGL / Direct3D 12 / Vulkan perlu restart (ada tombol);
    kalau backend gagal dimulai, SepScreen kembali ke OpenGL dan memberi tahu. Frame Generation hanya di OpenGL.
- v0.7: dua sakelar untuk masalah OBS menampilkan jendela SepScreen kosong/tembus:
  - "Sembunyikan overlay statistik dari OBS" (mati = overlay tidak dikecualikan dari capture).
  - "Paksa GPU performa tinggi" (Windows; mati = nilai preferensi GPU yang ditulis SepScreen dihapus lagi). Kalau OBS jalan di GPU lain
    daripada SepScreen, OBS bisa gagal menangkap jendelanya; jalankan OBS di GPU yang sama (Pengaturan Windows > Tampilan > Grafis).
- v0.8: tombol Connect pada HP yang sedang dihubungkan berubah jadi Batal (tidak ada tombol tambahan di bawah, ukuran jendela tetap). Tampilan menu bertema **liquid glass hitam** (`src/glass.rs`): latar hampir hitam dengan cahaya abu-abu lembut, kartu kaca
  tembus pandang (gradien putih tipis, garis tepi terang, kilau di tepi atas), tombol dan dropdown berbentuk kapsul, tombol Connect
  putih. Semua digambar dengan shape egui biasa (tanpa gambar/blur sungguhan), jadi sama di OpenGL, Direct3D 12, Vulkan, dan Software.
  Tampilan layar HP dan overlay statistik tidak berubah.
- v0.9: **penangkapan OBS diperbaiki dan fitur yang tidak berguna dihapus**.
  - Dihapus: Frame Generation, Anti-aliasing, Auto Optimize (yang hanya mengatur dua fitur itu), dan "Paksa GPU performa tinggi".
    Bagian lama di atas yang menyebut fitur-fitur ini hanya riwayat. Kode shader FG/AA di `yuv.rs` dan `wvideo.rs` masih ada tetapi tidak pernah dipanggil.
  - Penyebab OBS gagal menangkap jendela: SepScreen memaksa GPU diskrit lewat tiga jalan (registry Windows, ekspor NvOptimus/AmdPowerXpress,
    `PowerPreference::HighPerformance` di wgpu). Kalau OBS jalan di GPU lain, penangkapan jendela rusak. Ketiganya dicabut.
  - Saat pertama dibuka, SepScreen menghapus nilai GPU "Performa tinggi" yang ditulis versi lama (hanya yang berisi GpuPreference=2 untuk
    sepscreen.exe) lalu menjalankan dirinya sekali lagi (tanpa jendela tambahan), supaya proses tidak lagi terkunci ke GPU itu.
  - Di OBS: pilih Capture Method **Windows 10 (1903 and up)** kalau "Automatic" masih menangkap dengan cara lama (hasilnya ikut menampilkan jendela lain yang menimpa).
- v0.9.2: **overlay statistik kembali jadi jendela transparan terpisah, dan Window Capture OBS tetap normal (Capture Method "Automatic" tidak perlu diganti).**
  - Dugaan penyebab (dari membaca kode OBS dan dokumentasi Windows, belum diuji di PC): dengan "Automatic", OBS memakai BitBlt untuk
    jendela SepScreen (kelasnya tidak ada di daftar WGC OBS). Overlay terpisah tidak ikut tertangkap cara ini, jadi pengecualian capture
    (WDA_EXCLUDEFROMCAPTURE) yang dulu dipasang di overlay tidak perlu dan diduga yang mengacaukan capture.
  - Pengecualian itu sekarang **mati secara default**. Opsi "Sembunyikan overlay dari Display Capture" (kunci cfg baru `hide_capture`;
    nilai lama `hudobs` diabaikan) hanya perlu kalau OBS memakai Display Capture dan overlay tidak boleh terlihat.

- v0.9.4: **OBS Window Capture (Automatic) tidak lagi tembus.** Mode Automatic OBS memilih metode capture dari nama kelas jendela:
  kelas bawaan winit jatuh ke BitBlt, yang untuk jendela OpenGL sering menangkap isi layar di belakang jendela. SepScreen sekarang
  memakai nama kelas jendela `SDL_app` (ada di daftar OBS untuk otomatis memakai Windows Graphics Capture). Perubahannya satu blok
  kecil di `vendor/egui-winit/src/lib.rs` (cari "SepScreen"). Butuh Windows 10 versi 1903 ke atas; di versi lebih lama OBS tetap BitBlt.
  Kalau sumber Window Capture lama di OBS masih kosong, pilih ulang jendela `[sepscreen.exe]: SepScreen` di dropdown Window.

- v0.9.5:
  - **Pilihan API grafis lengkap**: Otomatis, Direct3D 11, Direct3D 12, Vulkan, OpenGL, OpenGL ES, Software.
    Direct3D 11 berjalan lewat ANGLE (OpenGL ES di atas Direct3D 11) dan butuh `libEGL.dll` + `libGLESv2.dll` di folder yang sama
    dengan `sepscreen.exe` (workflow GitHub Actions mengunduhnya dari rilis Electron; ANGLE berlisensi BSD-3). Tanpa dua DLL itu pilihannya abu-abu.
    OpenGL ES memakai profil ES dari driver GPU (WGL). Jalur video GPU otomatis memakai shader versi ES di dua mode ini.
    Pengaman: kalau API yang dipilih gagal dimulai atau crash sebelum menggambar satu frame, SepScreen kembali ke OpenGL dan memberi tahu di menu.
    Detail teknis: `vendor/eframe/src/native/glow_integration.rs` (cari "SepScreen") memilih jenis konteks lewat variabel `SEPSCREEN_GL_API`.
  - **ADB ikut ditutup saat SepScreen ditutup** (`adb kill-server`). Aktivitas penting dicatat di `sepscreen.log` (sebelah exe):
    mulai/tutup aplikasi, API grafis yang aktif, sesi mirroring, dan penutupan ADB.

- v0.9.6: **Kendalikan HP lewat PC.** Centang "Kendalikan HP lewat PC" di menu depan (bawaan: tercentang). Kalau dicentang, mouse dan keyboard
  diteruskan ke HP lewat saluran kontrol scrcpy: klik kiri/seret = sentuh/geser, klik kanan = Back, klik tengah = Home, roda mouse = scroll,
  ketikan = teks, Enter/Backspace/Delete/Tab/panah = tombol. Pintasan: Ctrl+H Home, Ctrl+B Back, Ctrl+S aplikasi terbaru,
  Ctrl+N panel notifikasi (Ctrl+Shift+N tutup), Ctrl+P Power. Kalau tidak dicentang, SepScreen hanya menampilkan layar (seret layar = pindah jendela seperti biasa).
  Saat kendali aktif, pindah jendela lewat titlebar di tepi atas (muncul saat mouse di sana); `Esc` tetap kembali ke menu.
  Xiaomi/MIUI: aktifkan "Debugging USB (Pengaturan keamanan)" di Opsi pengembang, kalau tidak HP menolak input (SepScreen menampilkan pesannya).

- v0.9.7: **WiFi lebih stabil.**
  - Video dibaca dengan protokol berbingkai scrcpy (ukuran paket pasti), bukan lagi menebak batas paket dari jeda 20 ms. Di WiFi yang jitter,
    tebakan itu bisa memotong frame di tengah dan merusak gambar sampai keyframe berikutnya.
  - Di WiFi, frame ditahan sebentar (penyangga jitter 16–120 ms, menyesuaikan otomatis) lalu ditampilkan dengan irama tetap sesuai cap waktu dari HP,
    jadi paket yang datang bergerombol tidak membuat gerakan loncat-loncat. USB tidak memakai penyangga (tanpa tambahan latensi).
  - Kalau WiFi putus di tengah sesi, SepScreen menyambung ulang otomatis (sampai 5 kali) dan melanjutkan tampilan.
  - Di WiFi, HP diminta memakai mode WiFi performa tinggi / latensi rendah selama sesi (`cmd wifi force-low-latency-mode`, tidak semua HP mendukung;
    dikembalikan saat sesi selesai; hasilnya dicatat di sepscreen.log), dan frame kunci dikirim tiap 4 detik (USB tiap 2 detik) supaya lonjakan ukuran paket lebih jarang.

- v0.9.8: **FPS naik-turun / gambar patah-patah (suara normal).**
  - Frame yang menumpuk setelah jaringan tersendat sekarang keluar bertahap (setengah selang aslinya), tidak lagi dibuang sekaligus.
  - Kalau PC tertinggal (antrean decode > 12 paket), SepScreen melompat ke keyframe dan langsung meminta HP membuat keyframe baru
    (butuh "Kendalikan HP lewat PC" aktif; kalau tidak, menunggu keyframe terjadwal tiap 3 detik di WiFi / 2 detik di USB).
  - `sepscreen.log` menulis statistik tiap 5 detik: paket masuk/detik, frame tampil/detik, frame dibuang, waktu decode (rata-rata dan maks),
    antrean decode, jumlah lompat keyframe, dan jitter. Kalau PC kewalahan decode atau WiFi tidak rata, muncul pesan kuning di layar.
