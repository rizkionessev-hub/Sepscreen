//! Alur video: push server scrcpy -> jalankan di HP -> baca H.264 mentah lewat adb forward -> decode -> frame RGBA.
use crate::adb;
use crate::audio;
use crate::settings::Settings;
use openh264::decoder::Decoder;
use openh264::formats::YUVSource;
use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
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

pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

#[derive(Default)]
pub struct Shared {
    pub frame: Mutex<Option<Frame>>,
    pub status: Mutex<String>,
    pub error: Mutex<Option<String>>,
    pub audio_msg: Mutex<String>,
    pub got_video: AtomicBool,
    pub finished: AtomicBool,
}

pub struct Session {
    pub shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
}

impl Session {
    pub fn start(serial: String, settings: Settings, ctx: eframe::egui::Context) -> Session {
        let shared = Arc::new(Shared::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (sh, st) = (shared.clone(), stop.clone());
        std::thread::spawn(move || {
            if let Err(e) = run(&serial, &settings, &sh, &st, &ctx) {
                if !st.load(Ordering::Relaxed) {
                    *sh.error.lock().unwrap() = Some(e);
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
    let extra = server_args(settings);
    let classpath = format!("CLASSPATH={REMOTE_JAR}");
    let mut args: Vec<&str> = vec![
        "-s", serial, "shell", &classpath, "app_process", "/", "com.genymobile.scrcpy.Server",
        SERVER_VERSION, "tunnel_forward=true", "control=false", "cleanup=false",
        "raw_stream=true", "video_codec_options=i-frame-interval=2",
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

    let result = stream(port, settings, sh, stop, ctx, &log);

    let _ = child.kill();
    let _ = child.wait();
    let _ = adb::run(&["-s", serial, "forward", "--remove", &fwd]);
    result
}

fn last_log(log: &Arc<Mutex<String>>) -> String {
    let l = log.lock().unwrap();
    let t: Vec<&str> = l.lines().filter(|x| !x.trim().is_empty()).collect();
    t.iter().rev().take(3).rev().cloned().collect::<Vec<_>>().join(" | ")
}

fn stream(
    port: u16,
    settings: &Settings,
    sh: &Arc<Shared>,
    stop: &Arc<AtomicBool>,
    ctx: &eframe::egui::Context,
    log: &Arc<Mutex<String>>,
) -> Result<(), String> {
    // sambung ke port forward; server butuh beberapa detik untuk siap
    set_status(sh, "Menunggu video dari HP...");
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut first: Vec<u8> = Vec::new();
    let mut sock: Option<TcpStream> = None;
    let mut audio_sock: Option<TcpStream> = None;
    while Instant::now() < deadline && !stop.load(Ordering::Relaxed) {
        // urutan server: socket video dulu, baru audio; server baru mulai kirim setelah keduanya tersambung
        if let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) {
            let _ = s.set_nodelay(true);
            let _ = s.set_read_timeout(Some(Duration::from_millis(2500)));
            let a = if settings.audio { TcpStream::connect(("127.0.0.1", port)).ok() } else { None };
            let mut b = [0u8; 65536];
            match s.read(&mut b) {
                Ok(n) if n > 0 => {
                    first.extend_from_slice(&b[..n]);
                    sock = Some(s);
                    audio_sock = a;
                    break;
                }
                _ => {}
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
    let _ = sock.set_read_timeout(Some(Duration::from_millis(20)));
    if let Some(a) = audio_sock {
        audio::spawn(a, stop.clone(), sh.clone());
    }

    // decoder di thread sendiri; pembaca jaringan tidak pernah menunggu decoder
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let backlog = Arc::new(AtomicUsize::new(0));
    {
        let (sh, ctx, backlog) = (sh.clone(), ctx.clone(), backlog.clone());
        std::thread::spawn(move || decode_loop(rx, sh, ctx, backlog));
    }

    let mut pend: Vec<u8> = Vec::new();
    let push = |data: &[u8], pend: &mut Vec<u8>, flush: bool| {
        pend.extend_from_slice(data);
        split_nals(pend, flush, |nal| {
            backlog.fetch_add(1, Ordering::Relaxed);
            let _ = tx.send(nal);
        });
    };
    push(&first, &mut pend, false);

    let mut buf = vec![0u8; 128 * 1024];
    while !stop.load(Ordering::Relaxed) {
        match sock.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => push(&buf[..n], &mut pend, false),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                // jeda singkat: anggap paket terakhir sudah lengkap supaya frame tidak tertahan
                if pend.len() > 4 {
                    push(&[], &mut pend, true);
                }
            }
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

fn nal_type(nal: &[u8]) -> u8 {
    let off = if nal.len() > 3 && nal[2] == 1 { 3 } else { 4 };
    nal.get(off).map(|b| b & 0x1f).unwrap_or(0)
}

fn decode_loop(
    rx: mpsc::Receiver<Vec<u8>>,
    sh: Arc<Shared>,
    ctx: eframe::egui::Context,
    backlog: Arc<AtomicUsize>,
) {
    let Ok(mut dec) = Decoder::new() else {
        *sh.error.lock().unwrap() = Some("Gagal membuat decoder H.264.".into());
        return;
    };
    let mut skipping = false;
    while let Ok(nal) = rx.recv() {
        let left = backlog.fetch_sub(1, Ordering::Relaxed).saturating_sub(1);
        let t = nal_type(&nal);
        // HP/PC tidak kuat: antrean menumpuk -> loncat ke keyframe berikutnya supaya tidak makin telat (anti slow-motion)
        if left > 45 {
            skipping = true;
        }
        if skipping {
            if t == 5 {
                skipping = false;
            } else if t != 7 && t != 8 {
                continue;
            }
        }
        match dec.decode(&nal) {
            Ok(Some(yuv)) if left == 0 => {
                let (w, h) = yuv.dimensions();
                let mut rgba = vec![0u8; w * h * 4];
                yuv.write_rgba8(&mut rgba);
                *sh.frame.lock().unwrap() = Some(Frame { w, h, rgba });
                sh.got_video.store(true, Ordering::Relaxed);
                ctx.request_repaint();
            }
            _ => {}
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
}
