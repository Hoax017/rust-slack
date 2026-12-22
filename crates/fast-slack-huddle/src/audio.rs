use getstream::rtc::{LocalAudioTrack, OPUS_SAMPLE_RATE, PcmFrame, Resampler, RtcError};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::HeapRb;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;
use tokio::sync::watch;
use tracing::{debug, info, warn};

/// Bridge macOS CoreAudio capture + playback on a dedicated OS thread so
/// `HuddleSession` remains `Send + Sync` without holding non-`Send` `cpal::Stream`s.
pub struct AudioIoHandle {
    cancel: watch::Sender<bool>,
    playback_tx: Arc<std::sync::Mutex<ringbuf::HeapProd<f32>>>,
    output_sample_rate: u32,
    output_channels: u16,
}

impl AudioIoHandle {
    /// Start macOS CoreAudio input + output streams on a dedicated OS thread.
    /// If audio hardware or permissions are unavailable (e.g. headless mode),
    /// returns `Ok(handle)` in degraded/no-hardware mode without panicking.
    pub fn start(
        local_track: LocalAudioTrack,
        mic_muted: Arc<AtomicBool>,
        deafened: Arc<AtomicBool>,
        local_rms_bits: Arc<AtomicU32>,
    ) -> Self {
        let (cancel, cancel_rx) = watch::channel(false);
        let playback_rb = HeapRb::<f32>::new(48_000 * 2); // ~1s stereo buffer
        let (playback_prod, mut playback_cons) = playback_rb.split();
        let playback_tx = Arc::new(std::sync::Mutex::new(playback_prod));

        let (meta_tx, meta_rx) = std::sync::mpsc::sync_channel::<(u32, u16)>(1);
        let runtime_handle = tokio::runtime::Handle::current();

        std::thread::Builder::new()
            .name("fast-slack-audio".into())
            .spawn(move || {
                let host = cpal::default_host();

                // --- Output stream ---
                let mut out_rate = OPUS_SAMPLE_RATE;
                let mut out_channels = 2u16;
                let _out_stream = host.default_output_device().and_then(|dev| {
                    let cfg = dev.default_output_config().ok()?;
                    out_rate = cfg.sample_rate();
                    out_channels = cfg.channels();
                    let deaf = Arc::clone(&deafened);
                    let stream = dev
                        .build_output_stream(
                            cfg.into(),
                            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                                if deaf.load(Ordering::Relaxed) {
                                    data.fill(0.0);
                                    // Drain stale queued samples while deafened
                                    while playback_cons.try_pop().is_some() {}
                                    return;
                                }
                                for sample in data.iter_mut() {
                                    *sample = playback_cons.try_pop().unwrap_or(0.0);
                                }
                            },
                            |err| warn!(error = %err, "CoreAudio output stream error"),
                            None,
                        )
                        .ok()?;
                    let _ = stream.play();
                    info!(rate = out_rate, channels = out_channels, "CoreAudio output started");
                    Some(stream)
                });

                let _ = meta_tx.send((out_rate, out_channels));

                // --- Input stream (Mic -> SPSC -> Tokio -> getstream LocalAudioTrack) ---
                let _in_stream = host.default_input_device().and_then(|dev| {
                    let cfg = dev.default_input_config().ok()?;
                    let in_rate = cfg.sample_rate();
                    let in_channels = cfg.channels();
                    let cap_rb = HeapRb::<i16>::new(in_rate as usize * in_channels as usize);
                    let (mut cap_prod, mut cap_cons) = cap_rb.split();

                    let stream = dev
                        .build_input_stream(
                            cfg.into(),
                            move |data: &[f32], _: &cpal::InputCallbackInfo| {
                                for &s in data {
                                    let clamped = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
                                    let _ = cap_prod.try_push(clamped);
                                }
                            },
                            |err| warn!(error = %err, "CoreAudio input stream error"),
                            None,
                        )
                        .ok()?;
                    let _ = stream.play();
                    info!(rate = in_rate, channels = in_channels, "CoreAudio microphone capture started");

                    let mut cancel_task = cancel_rx.clone();
                    runtime_handle.spawn(async move {
                        let resampler = Resampler::new(OPUS_SAMPLE_RATE, 1);
                        let samples_per_20ms = (in_rate as usize / 50) * in_channels as usize;
                        let mut raw_frame = PcmFrame::new(
                            Vec::with_capacity(samples_per_20ms * 2),
                            in_rate,
                            in_channels,
                        );
                        let mut tick = tokio::time::interval(Duration::from_millis(20));

                        loop {
                            tokio::select! {
                                _ = cancel_task.changed() => break,
                                _ = tick.tick() => {
                                    raw_frame.samples.clear();
                                    let avail = cap_cons.occupied_len().min(samples_per_20ms * 2);
                                    for _ in 0..avail {
                                        if let Some(s) = cap_cons.try_pop() {
                                            raw_frame.samples.push(s);
                                        }
                                    }
                                    if raw_frame.samples.is_empty() {
                                        continue;
                                    }
                                    if mic_muted.load(Ordering::Relaxed) {
                                        local_rms_bits.store(0f32.to_bits(), Ordering::Relaxed);
                                        continue;
                                    }

                                    let rms = compute_rms_i16(&raw_frame.samples);
                                    local_rms_bits.store(rms.to_bits(), Ordering::Relaxed);

                                    let opus_frame = resampler.resample(&raw_frame);
                                    match local_track.write_pcm(opus_frame).await {
                                        Ok(()) | Err(RtcError::PcmQueueOverflow { .. }) => {}
                                        Err(e) => {
                                            debug!(error = %e, "stopped local mic audio pump");
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    });

                    Some(stream)
                });

                // Keep CoreAudio streams alive until canceled (event-driven, zero polling).
                let mut wait_rx = cancel_rx;
                let _ = runtime_handle.block_on(wait_rx.wait_for(|&stopped| stopped));
                debug!("CoreAudio thread shutting down");
            })
            .expect("spawn audio thread");

        let (output_sample_rate, output_channels) =
            meta_rx.recv().unwrap_or((OPUS_SAMPLE_RATE, 2));

        Self {
            cancel,
            playback_tx,
            output_sample_rate,
            output_channels,
        }
    }

    /// Push a decoded remote `PcmFrame` into the lock-free CoreAudio playback ring buffer.
    pub fn push_remote_pcm(&self, frame: &PcmFrame, resampler: &Resampler) {
        let converted = resampler.resample(frame);
        if let Ok(mut prod) = self.playback_tx.lock() {
            for &s in &converted.samples {
                if prod.try_push(f32::from(s) / 32768.0).is_err() {
                    break;
                }
            }
        }
    }

    pub fn output_format(&self) -> (u32, u16) {
        (self.output_sample_rate, self.output_channels)
    }

    pub fn stop(&self) {
        let _ = self.cancel.send(true);
    }
}

impl Drop for AudioIoHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn compute_rms_i16(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let f = f64::from(s) / 32768.0;
            f * f
        })
        .sum();
    (sum_sq / samples.len() as f64).sqrt() as f32
}

#[cfg(test)]
mod tests {
    use super::compute_rms_i16;

    #[test]
    fn compute_rms_i16_empty_and_silent() {
        assert_eq!(compute_rms_i16(&[]), 0.0);
        assert_eq!(compute_rms_i16(&[0; 960]), 0.0);
    }

    #[test]
    fn compute_rms_i16_full_scale_and_mid_levels() {
        let full_neg = compute_rms_i16(&[i16::MIN; 256]);
        assert!((full_neg - 1.0).abs() < 1e-6, "expected ~1.0, got {full_neg}");

        let full_pos = compute_rms_i16(&[i16::MAX; 256]);
        assert!(
            (full_pos - (32767.0 / 32768.0)).abs() < 1e-5,
            "expected ~0.99997, got {full_pos}"
        );

        let half = compute_rms_i16(&[16_384, -16_384, 16_384, -16_384]);
        assert!((half - 0.5).abs() < 1e-6, "expected 0.5, got {half}");
    }
}
