//! Records the default microphone into an `.m4a` file, for voice messages.

use anyhow::{Context, Result, bail, ensure};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// Recording stops growing past this.
const MAX_SECONDS: usize = 5 * 60;

/// Recording until [`Recorder::finish`]; dropping it throws the sound away.
pub struct Recorder {
    stop: Sender<()>,
    thread: JoinHandle<()>,
    samples: Arc<Mutex<Vec<f32>>>,
    rate: u32,
}

impl Recorder {
    pub fn start() -> Result<Self> {
        let samples = Arc::new(Mutex::new(Vec::new()));
        let (stop, stopped) = channel::<()>();
        let (opened, opening) = channel::<Result<u32>>();
        let captured = samples.clone();
        // CoreAudio streams stay on the thread that opened them.
        let thread = std::thread::spawn(move || match open(captured) {
            Ok((_stream, rate)) => {
                let _ = opened.send(Ok(rate));
                // Returns on `finish`, or when the recorder is dropped.
                let _ = stopped.recv();
            }
            Err(e) => {
                let _ = opened.send(Err(e));
            }
        });
        let rate = opening.recv().context("audio thread stopped")??;
        Ok(Self {
            stop,
            thread,
            samples,
            rate,
        })
    }

    pub fn seconds(&self) -> f32 {
        let len = self.samples.lock().map_or(0, |s| s.len());
        len as f32 / self.rate.max(1) as f32
    }

    /// Loudness (0 to 1) of the last `n` slices of 80 ms, oldest first.
    pub fn levels(&self, n: usize) -> Vec<f32> {
        let Ok(samples) = self.samples.lock() else {
            return Vec::new();
        };
        let slice = (self.rate as usize * 2 / 25).max(1);
        let from = samples.len().saturating_sub(n * slice) / slice * slice;
        samples[from..].chunks_exact(slice).map(loudness).collect()
    }

    /// Loudness of the whole recording, in `n` slices.
    pub fn outline(&self, n: usize) -> Vec<f32> {
        let Ok(samples) = self.samples.lock() else {
            return Vec::new();
        };
        let slice = (samples.len() / n.max(1)).max(1);
        samples.chunks_exact(slice).take(n).map(loudness).collect()
    }

    /// Stops and writes the recording as `<folder>/<name>.m4a`.
    pub fn finish(self, folder: &Path, name: &str) -> Result<PathBuf> {
        let _ = self.stop.send(());
        let _ = self.thread.join();
        let samples = std::mem::take(&mut *self.samples.lock().unwrap_or_else(|e| e.into_inner()));
        ensure!(samples.len() > self.rate as usize / 2, "message trop court");
        // A refused microphone gives pure silence rather than an error.
        if samples.iter().all(|s| *s == 0.0) {
            bail!("micro muet : autorise-le dans Réglages > Confidentialité > Microphone");
        }
        encode(&samples, self.rate, folder, name)
    }
}

/// Root mean square, stretched so that speech fills the scale.
fn loudness(slice: &[f32]) -> f32 {
    let mean = slice.iter().map(|s| s * s).sum::<f32>() / slice.len().max(1) as f32;
    (mean.sqrt() * 6.0).min(1.0)
}

/// Starts capturing mono samples into `samples`.
fn open(samples: Arc<Mutex<Vec<f32>>>) -> Result<(cpal::Stream, u32)> {
    let device = cpal::default_host()
        .default_input_device()
        .context("aucun micro")?;
    let config = device.default_input_config().context("micro indisponible")?;
    let rate = config.sample_rate();
    let channels = usize::from(config.channels()).max(1);
    let limit = rate as usize * MAX_SECONDS;
    let stream = device
        .build_input_stream(
            config.into(),
            move |data: &[f32], _: &cpal::InputCallbackInfo| {
                let Ok(mut samples) = samples.lock() else {
                    return;
                };
                if samples.len() < limit {
                    samples.extend(
                        data.chunks(channels)
                            .map(|frame| frame.iter().sum::<f32>() / frame.len() as f32),
                    );
                }
            },
            |e| tracing::warn!(error = %e, "microphone"),
            None,
        )
        .context("ouverture du micro")?;
    stream.play().context("démarrage du micro")?;
    Ok((stream, rate))
}

/// 16-bit mono WAV.
fn wav(samples: &[f32], rate: u32) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

/// AAC through macOS's own `afconvert`.
fn encode(samples: &[f32], rate: u32, folder: &Path, name: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let source = folder.join(format!("{name}.wav"));
    let target = folder.join(format!("{name}.m4a"));
    std::fs::write(&source, wav(samples, rate))?;
    let status = std::process::Command::new("/usr/bin/afconvert")
        .args(["-f", "m4af", "-d", "aac"])
        .arg(&source)
        .arg(&target)
        .status()
        .context("afconvert");
    let _ = std::fs::remove_file(&source);
    ensure!(status?.success(), "encodage audio impossible");
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::encode;

    #[test]
    fn a_tone_becomes_an_m4a_and_leaves_no_wav() {
        let folder = std::env::temp_dir().join(format!("fast-slack-rec-{}", std::process::id()));
        let tone: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let file = encode(&tone, 48_000, &folder, "test").unwrap();
        let bytes = std::fs::read(&file).unwrap();
        assert_eq!(&bytes[4..8], b"ftyp");
        assert!(!folder.join("test.wav").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
