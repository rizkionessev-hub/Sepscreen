//! Audio HP: PCM mentah 48 kHz / 16-bit / stereo dari server scrcpy -> speaker PC (cpal).
use crate::stream::Shared;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use std::collections::VecDeque;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SRC_RATE: f64 = 48_000.0;
const MAX_FRAMES: usize = 9_600; // 200 ms; lebih dari ini dibuang supaya suara tidak makin telat
const KEEP_FRAMES: usize = 2_880; // sisakan 60 ms

pub struct Queue {
    frames: VecDeque<[f32; 2]>,
    pos: f64,
    prev: [f32; 2],
    cur: [f32; 2],
}

impl Queue {
    pub fn new() -> Self {
        Queue { frames: VecDeque::new(), pos: 1.0, prev: [0.0; 2], cur: [0.0; 2] }
    }

    /// `bytes` harus kelipatan 4 (2 kanal x i16 little-endian).
    pub fn push_pcm(&mut self, bytes: &[u8]) {
        for c in bytes.chunks_exact(4) {
            let l = i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0;
            let r = i16::from_le_bytes([c[2], c[3]]) as f32 / 32768.0;
            self.frames.push_back([l, r]);
        }
        if self.frames.len() > MAX_FRAMES {
            let drop = self.frames.len() - KEEP_FRAMES;
            self.frames.drain(..drop);
        }
    }

    /// Isi buffer keluaran perangkat (sample rate & jumlah kanal apa pun) dengan interpolasi linear.
    pub fn fill<T: Sample + FromSample<f32>>(&mut self, out: &mut [T], channels: usize, step: f64) {
        for frame in out.chunks_mut(channels) {
            while self.pos >= 1.0 {
                match self.frames.pop_front() {
                    Some(f) => {
                        self.prev = self.cur;
                        self.cur = f;
                        self.pos -= 1.0;
                    }
                    None => break,
                }
            }
            if self.pos >= 1.0 {
                for s in frame.iter_mut() {
                    *s = T::EQUILIBRIUM;
                }
                continue;
            }
            let t = self.pos as f32;
            let l = self.prev[0] + (self.cur[0] - self.prev[0]) * t;
            let r = self.prev[1] + (self.cur[1] - self.prev[1]) * t;
            for (i, s) in frame.iter_mut().enumerate() {
                let v = match (channels, i) {
                    (1, _) => (l + r) * 0.5,
                    (_, 0) => l,
                    (_, 1) => r,
                    _ => 0.0,
                };
                *s = T::from_sample(v);
            }
            self.pos += step;
        }
    }
}

fn build<T>(dev: &cpal::Device, cfg: &cpal::StreamConfig, q: Arc<Mutex<Queue>>) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let ch = cfg.channels as usize;
    let step = SRC_RATE / cfg.sample_rate.0 as f64;
    dev.build_output_stream(
        cfg,
        move |out: &mut [T], _| {
            if let Ok(mut q) = q.lock() {
                q.fill(out, ch, step);
            }
        },
        |_| {},
        None,
    )
    .map_err(|e| e.to_string())
}

fn open_output(q: Arc<Mutex<Queue>>) -> Result<cpal::Stream, String> {
    let dev = cpal::default_host().default_output_device().ok_or("Tidak ada speaker/output audio di PC.")?;
    let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
    let sc: cpal::StreamConfig = cfg.config();
    let stream = match cfg.sample_format() {
        SampleFormat::F32 => build::<f32>(&dev, &sc, q)?,
        SampleFormat::I16 => build::<i16>(&dev, &sc, q)?,
        SampleFormat::U16 => build::<u16>(&dev, &sc, q)?,
        f => return Err(format!("Format audio PC tidak didukung: {f:?}")),
    };
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

fn note(sh: &Shared, m: &str) {
    *sh.audio_msg.lock().unwrap() = m.to_string();
}

/// Audio dari HP (protokol berbingkai): 4 byte id codec ("raw"), lalu paket [header 12 byte][PCM].
pub fn spawn(mut sock: TcpStream, stop: Arc<AtomicBool>, sh: Arc<Shared>) {
    use crate::stream::{read_full, read_item, Item, Rd};
    std::thread::spawn(move || {
        let q = Arc::new(Mutex::new(Queue::new()));
        let _stream = match open_output(q.clone()) {
            Ok(s) => s,
            Err(e) => return note(&sh, &format!("Audio mati: {e}")),
        };
        let _ = sock.set_read_timeout(Some(Duration::from_millis(100)));
        let start = Instant::now();
        let sh2 = sh.clone();
        let mut idle = move || {
            if !sh2.audio_got.load(Ordering::Relaxed) && start.elapsed() > Duration::from_secs(6) && sh2.audio_msg.lock().unwrap().is_empty() {
                note(&sh2, "Belum ada audio dari HP (butuh Android 11 ke atas).");
            }
        };
        let mut id = [0u8; 4];
        if read_full(&mut sock, &mut id, &stop, &mut idle).is_err() {
            return;
        }
        // 0 = HP tidak bisa menangkap audio, 1 = kesalahan konfigurasi
        if id != [0x00, b'r', b'a', b'w'] {
            return note(&sh, "Audio tidak tersedia dari HP ini (butuh Android 11 ke atas).");
        }
        let mut left: Vec<u8> = Vec::new();
        loop {
            match read_item(&mut sock, &stop, &mut idle) {
                Ok(Item::Packet { data, .. }) => {
                    left.extend_from_slice(&data);
                    let usable = left.len() / 4 * 4;
                    q.lock().unwrap().push_pcm(&left[..usable]);
                    left.drain(..usable);
                    sh.audio_got.store(true, Ordering::Relaxed);
                }
                Ok(Item::Session(..)) => {}
                Err(Rd::Stop) => break,
                Err(_) => {
                    if !stop.load(Ordering::Relaxed) {
                        note(&sh, "Audio dari HP berhenti.");
                    }
                    break;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_and_channel_map() {
        let mut q = Queue::new();
        let mut pcm = Vec::new();
        for _ in 0..480 {
            pcm.extend_from_slice(&16384i16.to_le_bytes()); // kiri 0.5
            pcm.extend_from_slice(&(-16384i16).to_le_bytes()); // kanan -0.5
        }
        q.push_pcm(&pcm);
        let mut out = vec![0f32; 2 * 100];
        q.fill(&mut out, 2, 1.0);
        assert!((out[50 * 2] - 0.5).abs() < 0.01 && (out[50 * 2 + 1] + 0.5).abs() < 0.01);
        let mut mono = vec![0f32; 50];
        q.fill(&mut mono, 1, 1.0);
        assert!(mono[10].abs() < 0.01); // (0.5 + -0.5) / 2
        let mut sil = vec![1f32; 4 * 2000];
        q.fill(&mut sil, 2, 1.0); // antrean habis -> hening, bukan crash
        assert_eq!(*sil.last().unwrap(), 0.0);
    }

    #[test]
    fn drops_when_too_far_behind() {
        let mut q = Queue::new();
        q.push_pcm(&vec![0u8; 4 * 20_000]);
        assert!(q.frames.len() <= KEEP_FRAMES);
    }
}
