//! Alur video: push server scrcpy -> jalankan di HP -> baca H.264 mentah lewat adb forward -> decode -> frame RGBA.
use crate::adb;
use crate::audio;
use crate::settings::Settings;
use openh264::decoder::Decoder;
use openh264::formats::YUVSource;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::collections::VecDeque;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SERVER_JAR: &[u8] = include_bytes!("../assets/scrcpy-server.jar");
/// Versi server harus sama persis dengan versi scrcpy-server.jar yang ditanam.
const SERVER_VERSION: &str = "5.1";
const REMOTE_JAR: &str = "/data/local/tmp/sepscreen-server.jar";

fn server_args(st: &Settings) -> Vec<String> {
    let mut v = vec![
        format!("max_size={}", st.max_size),
        format!("video_bit_rate={}", st.bitrate_mbps * 1_000_000),
        format!("max_fps={}", st.fps),
    ];
    if st.audio {
        v.push("audio=true".into());
        v.push("audio_codec=raw".into());
    } else {
        v.push("audio=false".into());
    }
    v
}

/// Bidang Y, U, V yang sudah dirapatkan (tanpa padding stride), untuk renderer GPU.
pub struct Yuv {
    pub y: Vec<u8>,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
}

pub struct Frame {
    pub w: usize,
    pub h: usize,
    /// terisi kalau renderer CPU
    pub rgba: Vec<u8>,
    /// terisi kalau renderer GPU
    pub yuv: Option<Yuv>,
}

fn pack(src: &[u8], stride: usize, w: usize, h: usize) -> Vec<u8> {
    if stride == w {
        return src[..(w * h).min(src.len())].to_vec();
    }
    let mut out = Vec::with_capacity(w * h);
    for r in 0..h {
        let a = r * stride;
        if a + w > src.len() {
            break;
        }
        out.extend_from_slice(&src[a..a + w]);
    }
    out
}

#[derive(Default)]
pub struct Shared {
    pub frame: Mutex<Option<Frame>>,
    pub status: Mutex<String>,
    pub error: Mutex<Option<String>>,
    pub audio_msg: Mutex<String>,
    pub got_video: AtomicBool,
    pub finished: AtomicBool,
    /// jumlah frame yang sudah dikirim ke layar (untuk hitung FPS)
    pub frames: AtomicU64,
    /// dari `frames`, yang tertimpa di kotak surat sebelum sempat digambar (renderer/UI tidak mengejar decoder)
    pub dropped: AtomicU64,
    /// rata-rata (EMA) waktu dari NAL diterima sampai frame siap ditampilkan, mikrodetik
    pub delay_us: AtomicU32,
    /// RTT TCP ke HP (hanya WiFi), mikrodetik; u32::MAX = tidak ada
    pub ping_us: AtomicU32,
    /// jalur kirim pesan kendali ke HP (ada hanya kalau kendali dinyalakan dan sudah tersambung)
    pub ctl: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    pub audio_got: AtomicBool,
}

impl Shared {
    pub fn control_ready(&self) -> bool {
        self.ctl.lock().unwrap().is_some()
    }
    pub fn send_control(&self, msg: Vec<u8>) {
        if let Some(tx) = self.ctl.lock().unwrap().as_ref() {
            let _ = tx.send(msg);
        }
    }
}

pub struct Session {
    pub shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
}

impl Session {
    pub fn start(serial: String, settings: Settings, ctx: eframe::egui::Context) -> Session {
        let shared = Arc::new(Shared::default());
        shared.ping_us.store(u32::MAX, Ordering::Relaxed);
        let stop = Arc::new(AtomicBool::new(false));
        // ping: sambung TCP ke alamat adb HP (serial "ip:port"); USB tidak punya alamat jaringan
        if let Ok(addr) = serial.parse::<SocketAddr>() {
            let (sh, st) = (shared.clone(), stop.clone());
            std::thread::spawn(move || {
                while !st.load(Ordering::Relaxed) && !sh.finished.load(Ordering::Relaxed) {
                    let t0 = Instant::now();
                    let v = match TcpStream::connect_timeout(&addr, Duration::from_millis(1000)) {
                        Ok(_) => t0.elapsed().as_micros().min(u32::MAX as u128 - 1) as u32,
                        Err(_) => u32::MAX,
                    };
                    sh.ping_us.store(v, Ordering::Relaxed);
                    for _ in 0..10 {
                        if st.load(Ordering::Relaxed) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            });
        }
        let (sh, st) = (shared.clone(), stop.clone());
        std::thread::spawn(move || {
            let wifi = is_wifi(&serial);
            let mut attempt = 0u32;
            loop {
                let t_start = Instant::now();
                match run(&serial, &settings, &sh, &st, &ctx) {
                    Ok(()) => break,
                    Err(e) => {
                        if st.load(Ordering::Relaxed) {
                            break;
                        }
                        // WiFi putus di tengah jalan: sambung ulang otomatis (maks 5 kali) kalau sebelumnya sudah sempat tampil
                        if t_start.elapsed() > Duration::from_secs(20) {
                            attempt = 0;
                        }
                        if wifi && attempt < 5 && sh.got_video.load(Ordering::Relaxed) {
                            attempt += 1;
                            crate::log::sys(&format!("Koneksi WiFi terputus ({e}); sambung ulang {attempt}/5"));
                            *sh.audio_msg.lock().unwrap() = format!("Koneksi WiFi terputus, menyambung ulang ({attempt}/5)...");
                            ctx.request_repaint();
                            for _ in 0..(10 * attempt.min(4)) {
                                if st.load(Ordering::Relaxed) {
                                    break;
                                }
                                std::thread::sleep(Duration::from_millis(100));
                            }
                            if st.load(Ordering::Relaxed) {
                                break;
                            }
                            reconnect_wifi(&serial);
                            continue;
                        }
                        *sh.error.lock().unwrap() = Some(e);
                        break;
                    }
                }
            }
            sh.finished.store(true, Ordering::Relaxed);
            ctx.request_repaint();
        });
        Session { shared, stop }
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Serial berbentuk ip:port atau nama mDNS = sambungan WiFi (debugging nirkabel); selain itu USB.
fn is_wifi(serial: &str) -> bool {
    serial.contains(':') || serial.contains("_adb-tls")
}

fn reconnect_wifi(serial: &str) {
    if serial.parse::<SocketAddr>().is_ok() {
        let _ = adb::run(&["connect", serial]);
    } else {
        let _ = adb::connect_wifi();
    }
}

fn set_status(sh: &Shared, s: &str) {
    *sh.status.lock().unwrap() = s.to_string();
}

fn run(
    serial: &str,
    settings: &Settings,
    sh: &Arc<Shared>,
    stop: &Arc<AtomicBool>,
    ctx: &eframe::egui::Context,
) -> Result<(), String> {
    crate::log::sys(&format!(
        "Memulai sesi mirroring: {serial} | {} @ {} Mbps, {} fps | adb: {}",
        crate::settings::size_label(settings.max_size),
        settings.bitrate_mbps,
        settings.fps,
        adb::adb_path().display()
    ));
    set_status(sh, "Mengirim server ke HP...");
    let local_jar = std::env::temp_dir().join("sepscreen-server.jar");
    std::fs::write(&local_jar, SERVER_JAR).map_err(|e| format!("Gagal menulis file sementara: {e}"))?;
    let out = adb::run(&["-s", serial, "push", local_jar.to_str().unwrap(), REMOTE_JAR])?;
    if out.contains("error") || out.contains("failed") {
        return Err(format!("adb push gagal: {}", out.trim()));
    }

    // port lokal bebas
    let port = TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| e.to_string())?;
    let fwd = format!("tcp:{port}");
    adb::run(&["-s", serial, "forward", &fwd, "localabstract:scrcpy"])?;

    set_status(sh, "Menjalankan server di HP...");
    let wifi = is_wifi(serial);
    if wifi {
        // best-effort: minta WiFi HP tidak masuk mode hemat daya selama mirroring (mengurangi lonjakan latensi).
        // Tidak semua HP/Android mendukung; hasilnya dicatat di sepscreen.log dan kegagalan diabaikan.
        for c in ["force-low-latency-mode", "force-hi-perf-mode"] {
            let out = adb::run(&["-s", serial, "shell", "cmd", "wifi", c, "enabled"]).unwrap_or_default();
            crate::log::sys(&format!("WiFi HP {c}: {}", out.trim().lines().next().unwrap_or("ok")));
        }
    }
    let extra = server_args(settings);
    let control_arg = if settings.control { "control=true" } else { "control=false" };
    // frame kunci jarang (WiFi) = lonjakan ukuran paket lebih jarang; USB tidak masalah
    let iframe_arg = if wifi { "video_codec_options=i-frame-interval=3" } else { "video_codec_options=i-frame-interval=2" };
    let classpath = format!("CLASSPATH={REMOTE_JAR}");
    let mut args: Vec<&str> = vec![
        "-s", serial, "shell", &classpath, "app_process", "/", "com.genymobile.scrcpy.Server",
        SERVER_VERSION, "tunnel_forward=true", control_arg, "cleanup=false",
        iframe_arg,
    ];
    args.extend(extra.iter().map(|x| x.as_str()));
    let mut child: Child = adb::command(&args)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .map_err(|e| e.to_string())?;

    // tampung log server untuk pesan error
    let log = Arc::new(Mutex::new(String::new()));
    for pipe in [
        child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>),
        child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    {
        let log = log.clone();
        std::thread::spawn(move || {
            let mut p = pipe;
            let mut buf = [0u8; 1024];
            while let Ok(n) = p.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut l = log.lock().unwrap();
                if l.len() < 4000 {
                    l.push_str(&String::from_utf8_lossy(&buf[..n]));
                }
            }
        });
    }

    let result = stream(port, settings, wifi, sh, stop, ctx, &log);
    *sh.ctl.lock().unwrap() = None;

    let _ = child.kill();
    let _ = child.wait();
    let _ = adb::run(&["-s", serial, "forward", "--remove", &fwd]);
    if wifi {
        for c in ["force-low-latency-mode", "force-hi-perf-mode"] {
            let _ = adb::run(&["-s", serial, "shell", "cmd", "wifi", c, "disabled"]);
        }
    }
    crate::log::sys(&format!("Sesi mirroring selesai: {serial}"));
    result
}

fn last_log(log: &Arc<Mutex<String>>) -> String {
    let l = log.lock().unwrap();
    let t: Vec<&str> = l.lines().filter(|x| !x.trim().is_empty()).collect();
    t.iter().rev().take(3).rev().cloned().collect::<Vec<_>>().join(" | ")
}

/// Hasil pembacaan satu "bingkai" dari soket scrcpy.
pub enum Item {
    /// ukuran video berubah (awal sesi atau HP diputar)
    Session(u32, u32),
    Packet { pts: u64, key: bool, config: bool, data: Vec<u8> },
}

pub enum Rd {
    Eof,
    Stop,
    Io,
}

/// Baca tepat `buf.len()` byte; `idle` dipanggil tiap kali soket kehabisan data sementara (timeout).
pub fn read_full<R: Read>(r: &mut R, buf: &mut [u8], stop: &AtomicBool, idle: &mut dyn FnMut()) -> Result<(), Rd> {
    let mut off = 0;
    while off < buf.len() {
        if stop.load(Ordering::Relaxed) {
            return Err(Rd::Stop);
        }
        match r.read(&mut buf[off..]) {
            Ok(0) => return Err(Rd::Eof),
            Ok(n) => off += n,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => idle(),
            Err(_) => return Err(Rd::Io),
        }
    }
    Ok(())
}

/// Format scrcpy v5.1: header 12 byte. Bit tertinggi menyala = paket sesi [flags][lebar][tinggi];
/// kalau tidak = [pts 61 bit + bit 62 config + bit 61 keyframe][ukuran 4 byte] diikuti data.
pub fn read_item<R: Read>(r: &mut R, stop: &AtomicBool, idle: &mut dyn FnMut()) -> Result<Item, Rd> {
    let mut h = [0u8; 12];
    read_full(r, &mut h, stop, idle)?;
    if h[0] & 0x80 != 0 {
        return Ok(Item::Session(u32::from_be_bytes([h[4], h[5], h[6], h[7]]), u32::from_be_bytes([h[8], h[9], h[10], h[11]])));
    }
    let pf = u64::from_be_bytes([h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]]);
    let size = u32::from_be_bytes([h[8], h[9], h[10], h[11]]) as usize;
    if size > 32 * 1024 * 1024 {
        return Err(Rd::Io);
    }
    let mut data = vec![0u8; size];
    read_full(r, &mut data, stop, idle)?;
    Ok(Item::Packet { pts: pf & ((1u64 << 61) - 1), key: pf & (1 << 61) != 0, config: pf & (1 << 62) != 0, data })
}

struct Pkt {
    arrived: Instant,
    pts_us: u64,
    key: bool,
    config: bool,
    data: Vec<u8>,
}

fn stream(
    port: u16,
    settings: &Settings,
    wifi: bool,
    sh: &Arc<Shared>,
    stop: &Arc<AtomicBool>,
    ctx: &eframe::egui::Context,
    log: &Arc<Mutex<String>>,
) -> Result<(), String> {
    // sambung ke port forward; server butuh beberapa detik untuk siap
    set_status(sh, "Menunggu video dari HP...");
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut sock: Option<TcpStream> = None;
    let mut audio_sock: Option<TcpStream> = None;
    let mut control_sock: Option<TcpStream> = None;
    while Instant::now() < deadline && !stop.load(Ordering::Relaxed) {
        // urutan server: socket video dulu, lalu audio, lalu kendali; server baru mulai kirim setelah semuanya tersambung
        if let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) {
            let _ = s.set_nodelay(true);
            let _ = s.set_read_timeout(Some(Duration::from_millis(2500)));
            let a = if settings.audio { TcpStream::connect(("127.0.0.1", port)).ok() } else { None };
            let c = if settings.control { TcpStream::connect(("127.0.0.1", port)).ok() } else { None };
            // byte pertama = "dummy byte": tanda server benar-benar menerima sambungan
            let mut b = [0u8; 1];
            if matches!(s.read(&mut b), Ok(1)) {
                sock = Some(s);
                audio_sock = a;
                control_sock = c;
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let mut sock = sock.ok_or_else(|| {
        let l = last_log(log);
        if l.is_empty() { "Server di HP tidak merespon.".to_string() } else { format!("Server HP gagal: {l}") }
    })?;
    let _ = sock.set_read_timeout(Some(Duration::from_millis(200)));

    // nama perangkat (64 byte) + id codec (4 byte)
    let mut meta = [0u8; 68];
    let mut no_idle = || {};
    if read_full(&mut sock, &mut meta, stop, &mut no_idle).is_err() {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        return Err(format!("Koneksi ke HP terputus saat memulai. {}", last_log(log)));
    }
    let name_end = meta[..64].iter().position(|b| *b == 0).unwrap_or(64);
    crate::log::sys(&format!("Terhubung ke HP: {}", String::from_utf8_lossy(&meta[..name_end])));
    if &meta[64..68] != b"h264" {
        return Err(format!("Codec video dari HP tidak dikenal ({:02x?}). {}", &meta[64..68], last_log(log)));
    }
    sh.audio_msg.lock().unwrap().clear();
    if let Some(a) = audio_sock {
        audio::spawn(a, stop.clone(), sh.clone());
    }
    if let Some(c) = control_sock {
        // penulis: pesan kendali dari UI; pembaca: buang pesan dari HP (mis. clipboard) supaya server tidak tersumbat
        let _ = c.set_nodelay(true);
        let (ctx_tx, ctx_rx) = mpsc::channel::<Vec<u8>>();
        *sh.ctl.lock().unwrap() = Some(ctx_tx);
        if let Ok(mut rd) = c.try_clone() {
            std::thread::spawn(move || {
                let mut b = [0u8; 4096];
                while matches!(rd.read(&mut b), Ok(n) if n > 0) {}
            });
        }
        std::thread::spawn(move || {
            let mut w = c;
            while let Ok(m) = ctx_rx.recv() {
                if w.write_all(&m).is_err() {
                    break;
                }
            }
        });
    }

    // decoder di thread sendiri; pembaca jaringan tidak pernah menunggu decoder
    let (tx, rx) = mpsc::channel::<Pkt>();
    let backlog = Arc::new(AtomicUsize::new(0));
    {
        let (sh, ctx, backlog) = (sh.clone(), ctx.clone(), backlog.clone());
        let gpu = settings.renderer == 0;
        let fps_t = settings.fps;
        std::thread::spawn(move || decode_loop(rx, sh, ctx, backlog, gpu, wifi, fps_t));
    }

    let (mut last_check, mut warned) = (Instant::now(), false);
    let mut no_idle = || {};
    loop {
        // HP (mis. Xiaomi) menolak input dari ADB kalau "Debugging USB (Pengaturan keamanan)" belum aktif
        if settings.control && !warned && last_check.elapsed() > Duration::from_millis(1000) {
            last_check = Instant::now();
            if log.lock().unwrap().contains("INJECT_EVENTS") {
                warned = true;
                *sh.audio_msg.lock().unwrap() =
                    "HP menolak kendali dari PC. Aktifkan \"Debugging USB (Pengaturan keamanan)\" di Opsi pengembang.".to_string();
            }
        }
        match read_item(&mut sock, stop, &mut no_idle) {
            Ok(Item::Session(w, h)) => crate::log::sys(&format!("Ukuran video dari HP: {w}x{h}")),
            Ok(Item::Packet { pts, key, config, data }) => {
                backlog.fetch_add(1, Ordering::Relaxed);
                let _ = tx.send(Pkt { arrived: Instant::now(), pts_us: pts, key, config, data });
            }
            Err(Rd::Stop) => return Ok(()),
            Err(_) => break,
        }
    }
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let l = last_log(log);
    Err(if l.is_empty() { "Koneksi ke HP terputus.".into() } else { format!("Koneksi terputus: {l}") })
}

fn find_start(b: &[u8], from: usize) -> Option<(usize, usize)> {
    let mut i = from;
    while i + 3 <= b.len() {
        if b[i] == 0 && b[i + 1] == 0 && b[i + 2] == 1 {
            return if i > 0 && b[i - 1] == 0 && i - 1 >= from.saturating_sub(1) {
                Some((i - 1, 4))
            } else {
                Some((i, 3))
            };
        }
        i += 1;
    }
    None
}

/// Pecah aliran Annex-B jadi NAL lengkap. Sisa NAL terakhir disimpan di `pend` (kecuali `flush`).
fn split_nals(pend: &mut Vec<u8>, flush: bool, mut emit: impl FnMut(Vec<u8>)) {
    let mut starts: Vec<usize> = Vec::new();
    let mut from = 0;
    while let Some((p, len)) = find_start(pend, from) {
        starts.push(p);
        from = p + len;
    }
    if starts.is_empty() {
        if pend.len() > 4 * 1024 * 1024 {
            pend.clear();
        }
        return;
    }
    for w in starts.windows(2) {
        emit(pend[w[0]..w[1]].to_vec());
    }
    let last = *starts.last().unwrap();
    if flush {
        emit(pend[last..].to_vec());
        pend.clear();
    } else {
        pend.drain(..last);
    }
}

fn publish(sh: &Shared, ctx: &eframe::egui::Context, frame: Frame, arrived: Instant) {
    {
        let mut slot = sh.frame.lock().unwrap();
        if slot.is_some() {
            sh.dropped.fetch_add(1, Ordering::Relaxed);
        }
        *slot = Some(frame);
    }
    let us = arrived.elapsed().as_micros().min(u32::MAX as u128 - 1) as u32;
    let old = sh.delay_us.load(Ordering::Relaxed);
    sh.delay_us.store(if old == 0 { us } else { (old * 7 + us) / 8 }, Ordering::Relaxed);
    sh.frames.fetch_add(1, Ordering::Relaxed);
    sh.got_video.store(true, Ordering::Relaxed);
    ctx.request_repaint();
}

/// Decode H.264. Di WiFi, frame ditahan sebentar lalu ditampilkan dengan irama tetap sesuai cap waktu dari HP
/// (penyangga jitter): paket yang datang bergerombol karena jaringan tidak lagi membuat gerakan terlihat loncat-loncat.
fn decode_loop(
    rx: mpsc::Receiver<Pkt>,
    sh: Arc<Shared>,
    ctx: eframe::egui::Context,
    backlog: Arc<AtomicUsize>,
    gpu: bool,
    jitter_buffer: bool,
    fps_target: u32,
) {
    let Ok(mut dec) = Decoder::new() else {
        *sh.error.lock().unwrap() = Some("Gagal membuat decoder H.264.".into());
        return;
    };
    let mut skipping = false;
    let t0 = Instant::now();
    let mut queue: VecDeque<(Instant, Instant, Frame)> = VecDeque::new(); // (waktu tampil, waktu tiba, frame)
    let mut base_off: Option<i64> = None; // tiba - pts terkecil yang pernah terlihat (µs)
    let mut jit = 0.0f64; // rata-rata penyimpangan dari base (µs)
    let mut last_due: Option<Instant> = None;
    let mut last_pts: u64 = 0;
    // statistik 5 detik (ditulis ke sepscreen.log) untuk mencari penyebab patah-patah
    let (mut st_t, mut st_pkts, mut st_dec_us, mut st_dec_n, mut st_dec_max, mut st_back_max, mut st_skips) =
        (Instant::now(), 0u32, 0u64, 0u32, 0u64, 0usize, 0u32);
    let (mut st_frames0, mut st_drop0) = (sh.frames.load(Ordering::Relaxed), sh.dropped.load(Ordering::Relaxed));
    let mut last_notice = Instant::now() - Duration::from_secs(60);
    let mut last_reset = Instant::now() - Duration::from_secs(10);
    loop {
        if st_t.elapsed() >= Duration::from_secs(5) {
            let secs = st_t.elapsed().as_secs_f64();
            let (f, d) = (sh.frames.load(Ordering::Relaxed), sh.dropped.load(Ordering::Relaxed));
            let avg = if st_dec_n > 0 { st_dec_us as f64 / st_dec_n as f64 / 1000.0 } else { 0.0 };
            crate::log::sys(&format!(
                "Statistik: paket {:.0}/dtk, tampil {:.0}/dtk, dibuang {}, decode {:.1} ms (maks {:.1}), antrean decode maks {}, lompat keyframe {}, jitter {:.0} ms{}",
                st_pkts as f64 / secs,
                f.wrapping_sub(st_frames0) as f64 / secs,
                d.wrapping_sub(st_drop0),
                avg,
                st_dec_max as f64 / 1000.0,
                st_back_max,
                st_skips,
                jit / 1000.0,
                if jitter_buffer { " (WiFi, ada penyangga)" } else { "" }
            ));
            if last_notice.elapsed() > Duration::from_secs(30) {
                let budget = if fps_target > 0 { 1000.0 / fps_target as f64 } else { 33.0 };
                if st_dec_n >= 20 && avg > budget * 0.85 {
                    last_notice = Instant::now();
                    *sh.audio_msg.lock().unwrap() =
                        format!("PC kewalahan men-decode ({avg:.0} ms per frame). Turunkan resolusi, bitrate, atau FPS di menu.");
                } else if jitter_buffer && jit > 40_000.0 {
                    last_notice = Instant::now();
                    *sh.audio_msg.lock().unwrap() =
                        format!("Jaringan WiFi tidak rata (jitter ~{:.0} ms). Dekatkan HP ke router atau turunkan bitrate.", jit / 1000.0);
                }
            }
            (st_t, st_pkts, st_dec_us, st_dec_n, st_dec_max, st_back_max, st_skips) = (Instant::now(), 0, 0, 0, 0, 0, 0);
            (st_frames0, st_drop0) = (f, d);
        }
        // tampilkan satu frame yang sudah waktunya (jadwalnya sudah diatur supaya frame yang menumpuk keluar bertahap)
        if queue.front().is_some_and(|(d, ..)| *d <= Instant::now()) {
            if let Some((_, arrived, frame)) = queue.pop_front() {
                publish(&sh, &ctx, frame, arrived);
            }
        }
        let wait = queue.front().map(|(d, ..)| d.saturating_duration_since(Instant::now())).unwrap_or(Duration::from_millis(500));
        let pkt = match rx.recv_timeout(wait) {
            Ok(p) => p,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let left = backlog.fetch_sub(1, Ordering::Relaxed).saturating_sub(1);
        st_pkts += 1;
        st_back_max = st_back_max.max(left);
        // PC tidak kuat mengejar: antrean menumpuk -> loncat ke keyframe berikutnya supaya tidak makin telat (anti slow-motion)
        if left > 12 && !skipping {
            skipping = true;
            st_skips += 1;
        }
        if skipping {
            // minta HP langsung membuat keyframe baru (butuh kendali aktif) supaya tidak menunggu keyframe terjadwal
            if last_reset.elapsed() > Duration::from_millis(1500) {
                last_reset = Instant::now();
                sh.send_control(crate::control::reset_video());
            }
            if pkt.key {
                skipping = false;
            } else if !pkt.config {
                continue;
            }
        }
        // satu paket = satu frame (atau SPS/PPS); pecah per NAL untuk decoder
        let mut data = pkt.data;
        let mut nals: Vec<Vec<u8>> = Vec::new();
        split_nals(&mut data, true, |n| nals.push(n));
        let mut out: Option<Frame> = None;
        for nal in &nals {
            let t_d = Instant::now();
            let r = dec.decode(nal);
            let us = t_d.elapsed().as_micros() as u64;
            st_dec_us += us;
            st_dec_n += 1;
            st_dec_max = st_dec_max.max(us);
            if let Ok(Some(yuv)) = r {
                // tanpa penyangga: hanya frame terbaru yang dikonversi; dengan penyangga: semua frame dibutuhkan
                if left > 0 && !jitter_buffer {
                    continue;
                }
                let (w, h) = yuv.dimensions();
                out = Some(if gpu {
                    let (ys, us, vs) = yuv.strides();
                    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
                    Frame {
                        w,
                        h,
                        rgba: Vec::new(),
                        yuv: Some(Yuv { y: pack(yuv.y(), ys, w, h), u: pack(yuv.u(), us, cw, ch), v: pack(yuv.v(), vs, cw, ch) }),
                    }
                } else {
                    let mut rgba = vec![0u8; w * h * 4];
                    yuv.write_rgba8(&mut rgba);
                    Frame { w, h, rgba, yuv: None }
                });
            }
        }
        let Some(frame) = out else { continue };
        if !jitter_buffer || pkt.config {
            publish(&sh, &ctx, frame, pkt.arrived);
            continue;
        }
        // jadwal tampil = cap waktu HP + selisih jaringan terkecil + penyangga yang menyesuaikan besarnya jitter
        let off = (pkt.arrived.saturating_duration_since(t0)).as_micros() as i64 - pkt.pts_us as i64;
        let base = base_off.get_or_insert(off);
        if off < *base {
            *base = off;
        } else {
            *base += 10; // pelan-pelan mengikuti selisih jam HP dan PC
        }
        jit += (((off - *base).max(0)) as f64 - jit) / 16.0;
        let target = (jit * 2.0 + 8_000.0).clamp(16_000.0, 120_000.0) as i64;
        let rel = pkt.pts_us as i64 + *base + target;
        let mut due = t0 + Duration::from_micros(rel.max(0) as u64);
        let now = Instant::now();
        if due > now + Duration::from_millis(400) {
            // jam melenceng jauh: ulangi dari awal
            base_off = None;
            due = now + Duration::from_micros(target as u64);
        }
        // frame yang datang bergerombol keluar bertahap (setengah selang aslinya) alih-alih dibuang sekaligus
        let gap = if last_pts > 0 && pkt.pts_us > last_pts { ((pkt.pts_us - last_pts) / 2).clamp(3_000, 33_000) } else { 8_000 };
        last_pts = pkt.pts_us;
        if let Some(l) = last_due {
            if due < l + Duration::from_micros(gap) {
                due = l + Duration::from_micros(gap);
            }
        }
        last_due = Some(due);
        queue.push_back((due, pkt.arrived, frame));
        if queue.len() > 8 {
            // terlalu banyak menumpuk: lompat ke yang terbaru
            let (_, arrived, newest) = queue.pop_back().unwrap();
            sh.dropped.fetch_add(queue.len() as u32 as _, Ordering::Relaxed);
            queue.clear();
            publish(&sh, &ctx, newest, arrived);
            last_due = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openh264::encoder::Encoder;
    use openh264::formats::{RgbSliceU8, YUVBuffer};

    #[test]
    fn encode_split_decode_roundtrip() {
        let (w, h) = (128usize, 96usize);
        let mut enc = Encoder::new().unwrap();
        let mut stream: Vec<u8> = Vec::new();
        for i in 0..6u8 {
            let rgb: Vec<u8> = (0..w * h * 3).map(|k| (k as u8).wrapping_add(i * 20)).collect();
            let yuv = YUVBuffer::from_rgb_source(RgbSliceU8::new(&rgb, (w, h)));
            stream.extend_from_slice(&enc.encode(&yuv).unwrap().to_vec());
        }
        // kirim potongan acak-acakan seperti TCP
        let mut dec = Decoder::new().unwrap();
        let mut pend = Vec::new();
        let mut nals = Vec::new();
        for chunk in stream.chunks(37) {
            pend.extend_from_slice(chunk);
            split_nals(&mut pend, false, |n| nals.push(n));
        }
        split_nals(&mut pend, true, |n| nals.push(n));
        let mut frames = 0;
        for n in &nals {
            if let Ok(Some(f)) = dec.decode(n) {
                assert_eq!(f.dimensions(), (w, h));
                let mut out = vec![0u8; w * h * 4];
                f.write_rgba8(&mut out);
                frames += 1;
            }
        }
        assert!(frames >= 5, "hanya {frames} frame ter-decode dari {} NAL", nals.len());
    }

    #[test]
    fn framed_protocol_parse() {
        let stop = AtomicBool::new(false);
        let mut bytes: Vec<u8> = Vec::new();
        // paket sesi: bit tertinggi menyala, lalu lebar dan tinggi
        bytes.extend_from_slice(&0x8000_0000u32.to_be_bytes());
        bytes.extend_from_slice(&720u32.to_be_bytes());
        bytes.extend_from_slice(&1560u32.to_be_bytes());
        // paket config (SPS/PPS)
        bytes.extend_from_slice(&(1u64 << 62).to_be_bytes());
        bytes.extend_from_slice(&5u32.to_be_bytes());
        bytes.extend_from_slice(&[0, 0, 0, 1, 0x67]);
        // keyframe pts 1234 us
        bytes.extend_from_slice(&((1u64 << 61) | 1234).to_be_bytes());
        bytes.extend_from_slice(&3u32.to_be_bytes());
        bytes.extend_from_slice(&[1, 2, 3]);
        // frame biasa
        bytes.extend_from_slice(&5000u64.to_be_bytes());
        bytes.extend_from_slice(&2u32.to_be_bytes());
        bytes.extend_from_slice(&[9, 9]);
        // dibaca lewat pembaca yang memberi data sepotong-sepotong
        struct Slow<'a>(&'a [u8]);
        impl Read for Slow<'_> {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                let n = self.0.len().min(b.len()).min(3);
                b[..n].copy_from_slice(&self.0[..n]);
                self.0 = &self.0[n..];
                Ok(n)
            }
        }
        let mut r = Slow(&bytes);
        let mut idle = || {};
        assert!(matches!(read_item(&mut r, &stop, &mut idle), Ok(Item::Session(720, 1560))));
        match read_item(&mut r, &stop, &mut idle) {
            Ok(Item::Packet { config: true, key: false, data, .. }) => assert_eq!(data, vec![0, 0, 0, 1, 0x67]),
            _ => panic!("config"),
        }
        match read_item(&mut r, &stop, &mut idle) {
            Ok(Item::Packet { pts: 1234, key: true, config: false, data }) => assert_eq!(data, vec![1, 2, 3]),
            _ => panic!("keyframe"),
        }
        match read_item(&mut r, &stop, &mut idle) {
            Ok(Item::Packet { pts: 5000, key: false, config: false, data }) => assert_eq!(data, vec![9, 9]),
            _ => panic!("frame"),
        }
        assert!(matches!(read_item(&mut r, &stop, &mut idle), Err(Rd::Eof)));
    }
}
