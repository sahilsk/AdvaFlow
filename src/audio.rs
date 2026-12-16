//! Microphone recording with cpal, saved as a 16-bit mono WAV file.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// The original records at 16 kHz mono (main/index.js `O=16e3`); Adva-Flow keeps the
/// microphone's rate (often 48 kHz) for Apple's recogniser.
pub const ORIGINAL_SAMPLE_RATE: u32 = 16_000;

/// Removes any DC offset and lifts quiet recordings to a healthy level (up to 8x),
/// so a soft voice or a distant mic still reaches the recogniser clearly.
fn normalize(mut s: Vec<f32>) -> Vec<f32> {
    if s.is_empty() {
        return s;
    }
    let mean = s.iter().sum::<f32>() / s.len() as f32;
    let mut peak = 0.0f32;
    for v in s.iter_mut() {
        *v -= mean;
        peak = peak.max(v.abs());
    }
    if peak > 1e-4 && peak < 0.5 {
        let gain = (0.7 / peak).min(8.0);
        for v in s.iter_mut() {
            *v *= gain;
        }
    }
    s
}

pub fn input_devices() -> Vec<String> {
    let host = cpal::default_host();
    host.input_devices()
        .map(|d| d.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

pub struct Recorder {
    stream: cpal::Stream,
    samples: Arc<Mutex<Vec<f32>>>,
    level: Arc<AtomicU32>,
    rate: u32,
    started: std::time::Instant,
}

impl Recorder {
    pub fn start(device_name: Option<&str>) -> Result<Self, String> {
        let host = cpal::default_host();
        let device = device_name
            .and_then(|n| host.input_devices().ok()?.find(|d| d.name().map(|x| x == n).unwrap_or(false)))
            .or_else(|| host.default_input_device())
            .ok_or("No microphone found")?;
        let config = device.default_input_config().map_err(|e| format!("Microphone: {e}"))?;
        let rate = config.sample_rate().0;
        let channels = config.channels() as usize;
        let samples = Arc::new(Mutex::new(Vec::<f32>::with_capacity(rate as usize * 30)));
        let level = Arc::new(AtomicU32::new(0));
        let err = |e| eprintln!("audio error: {e}");
        let s2 = samples.clone();
        let l2 = level.clone();
        let push = move |mono: &mut dyn Iterator<Item = f32>| {
            let mut buf = s2.lock().unwrap();
            let mut sum = 0.0f32;
            let mut n = 0;
            for v in mono {
                sum += v * v;
                n += 1;
                buf.push(v);
            }
            if n > 0 {
                l2.store(((sum / n as f32).sqrt()).to_bits(), Ordering::Relaxed);
            }
        };
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => {
                let push = push;
                device.build_input_stream(
                    &config.into(),
                    move |data: &[f32], _| {
                        let mut it = data.chunks(channels).map(|f| f.iter().sum::<f32>() / channels as f32);
                        push(&mut it)
                    },
                    err,
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                let push = push;
                device.build_input_stream(
                    &config.into(),
                    move |data: &[i16], _| {
                        let mut it = data
                            .chunks(channels)
                            .map(|f| f.iter().map(|&s| s as f32 / 32768.0).sum::<f32>() / channels as f32);
                        push(&mut it)
                    },
                    err,
                    None,
                )
            }
            other => return Err(format!("Unsupported microphone format {other:?}")),
        }
        .map_err(|e| format!("Microphone: {e}"))?;
        stream.play().map_err(|e| format!("Microphone: {e}"))?;
        Ok(Self { stream, samples, level, rate, started: std::time::Instant::now() })
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    pub fn elapsed(&self) -> f32 {
        self.started.elapsed().as_secs_f32()
    }

    /// Stops recording and writes the WAV file. Returns its path and the length in seconds.
    pub fn finish(self, dir: &Path) -> Result<(PathBuf, f32), String> {
        drop(self.stream);
        let raw = std::mem::take(&mut *self.samples.lock().unwrap());
        let secs = raw.len() as f32 / self.rate as f32;
        // Keep the microphone's own rate: Apple's engines resample it cleanly, and a
        // rough 16 kHz conversion here blurred consonants and cost accuracy.
        let samples = normalize(raw);
        let _ = std::fs::create_dir_all(dir);
        let path = dir.join("last-dictation.wav");
        let spec = hound::WavSpec { channels: 1, sample_rate: self.rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(&path, spec).map_err(|e| e.to_string())?;
        for s in samples {
            w.write_sample((s.clamp(-1.0, 1.0) * 32767.0) as i16).map_err(|e| e.to_string())?;
        }
        w.finalize().map_err(|e| e.to_string())?;
        Ok((path, secs))
    }
}
