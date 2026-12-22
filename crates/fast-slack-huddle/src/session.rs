use crate::audio::{AudioIoHandle, compute_rms_i16};
use anyhow::{Context, Result};
use getstream::Stream;
use getstream::models::{CallRequest, GetOrCreateCallRequest, MemberRequest, UserRequest};
use getstream::rtc::proto::models::TrackType;
use getstream::rtc::{
    JoinCallData, LocalAudioTrack, PcmFrame, RemoteTrack, Resampler, SubscriptionConfig,
};
use getstream::video::Call;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;
use stream_chat_rs::StreamCredentials;
use tokio::sync::{RwLock, mpsc, watch};
use tracing::{debug, info};

#[derive(Debug, Clone)]
pub struct HuddleParticipant {
    pub user_id: String,
    pub audio_level: f32,
    pub is_local: bool,
    pub muted: bool,
}

#[derive(Debug, Clone)]
pub struct HuddleSnapshot {
    pub channel_id: String,
    pub call_cid: String,
    pub mic_muted: bool,
    pub deafened: bool,
    pub camera_enabled: bool,
    pub participants: Vec<HuddleParticipant>,
}

/// Active native Rust Stream Video SFU Huddle session backed by `getstream` + CoreAudio `cpal`.
pub struct HuddleSession {
    channel_id: String,
    local_user_id: String,
    call: Call,
    local_track: LocalAudioTrack,
    mic_muted: Arc<AtomicBool>,
    deafened: Arc<AtomicBool>,
    camera_enabled: Arc<AtomicBool>,
    local_rms_bits: Arc<AtomicU32>,
    remote_rms: Arc<RwLock<HashMap<String, f32>>>,
    audio_io: Option<Arc<AudioIoHandle>>,
    cancel: watch::Sender<bool>,
}

impl HuddleSession {
    /// Join (or create & join) a Stream Video Huddle for `channel_id` as `user_id`.
    /// When `enable_audio_hardware` is true, bridges live macOS CoreAudio mic/speaker I/O.
    pub async fn join(
        creds: &StreamCredentials,
        user_id: &str,
        channel_id: &str,
        enable_audio_hardware: bool,
    ) -> Result<Self> {
        let client =
            Stream::new(&creds.api_key, &creds.api_secret).context("build Stream Video client")?;
        let call_id = format!("huddle-{channel_id}");

        client
            .upsert_users([UserRequest::new(user_id)])
            .await
            .context("upsert Stream Video user")?;

        let call = client.video().call("default", &call_id);
        call.get_or_create(GetOrCreateCallRequest {
            data: Some(CallRequest {
                created_by_id: Some(user_id.to_owned()),
                members: Some(vec![MemberRequest::new(user_id)]),
                ..Default::default()
            }),
            ..Default::default()
        })
        .await
        .context("get_or_create Stream Video huddle call")?;

        call.join(JoinCallData::create(user_id))
            .await
            .context("join Stream Video SFU huddle")?;

        let local_track = LocalAudioTrack::opus().context("create Opus local audio track")?;
        call.publish_audio(local_track.clone())
            .await
            .context("publish local Opus audio track")?;

        let mic_muted = Arc::new(AtomicBool::new(false));
        let deafened = Arc::new(AtomicBool::new(false));
        let camera_enabled = Arc::new(AtomicBool::new(false));
        let local_rms_bits = Arc::new(AtomicU32::new(0f32.to_bits()));
        let remote_rms = Arc::new(RwLock::new(HashMap::<String, f32>::new()));

        let audio_io = if enable_audio_hardware {
            Some(Arc::new(AudioIoHandle::start(
                local_track.clone(),
                Arc::clone(&mic_muted),
                Arc::clone(&deafened),
                Arc::clone(&local_rms_bits),
            )))
        } else {
            None
        };

        let (track_tx, mut track_rx) = mpsc::channel::<RemoteTrack>(32);
        call.on_track(move |track| {
            let _ = track_tx.try_send(track);
        });

        call.update_subscriptions(SubscriptionConfig::audio_all())
            .await
            .context("subscribe to remote huddle audio tracks")?;

        let (cancel, mut cancel_rx) = watch::channel(false);
        let remote_rms_task = Arc::clone(&remote_rms);
        let audio_io_task = audio_io.clone();

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = cancel_rx.changed() => break,
                    maybe_track = track_rx.recv() => {
                        let Some(track) = maybe_track else { break };
                        if matches!(track.track_type(), TrackType::Audio | TrackType::ScreenShareAudio) {
                            let uid = track.participant().user_id.clone();
                            info!(user = %uid, "subscribed to remote huddle audio track");
                            let rms_map = Arc::clone(&remote_rms_task);
                            let io = audio_io_task.clone();
                            let mut track_cancel = cancel_rx.clone();
                            tokio::spawn(async move {
                                let resampler = io.as_ref().map(|h| {
                                    let (rate, ch) = h.output_format();
                                    Resampler::new(rate, ch)
                                });
                                loop {
                                    tokio::select! {
                                        _ = track_cancel.changed() => break,
                                        maybe_pcm = track.next_pcm() => {
                                            let Some(pcm) = maybe_pcm else { break };
                                            let rms = compute_rms_i16(&pcm.samples);
                                            let mut map = rms_map.write().await;
                                            if let Some(slot) = map.get_mut(&uid) {
                                                *slot = rms;
                                            } else {
                                                map.insert(uid.clone(), rms);
                                            }
                                            drop(map);
                                            if let (Some(h), Some(rs)) = (&io, &resampler) {
                                                h.push_remote_pcm(&pcm, rs);
                                            }
                                        }
                                    }
                                }
                                rms_map.write().await.remove(&uid);
                                debug!(user = %uid, "remote huddle audio track ended");
                            });
                        }
                    }
                }
            }
        });

        info!(cid = %call.cid(), user = %user_id, "joined live Stream Video Huddle");

        Ok(Self {
            channel_id: channel_id.to_owned(),
            local_user_id: user_id.to_owned(),
            call,
            local_track,
            mic_muted,
            deafened,
            camera_enabled,
            local_rms_bits,
            remote_rms,
            audio_io,
            cancel,
        })
    }

    pub fn channel_id(&self) -> &str {
        &self.channel_id
    }

    pub fn call_cid(&self) -> String {
        self.call.cid()
    }

    /// Push a synthetic/test PCM frame directly into the published SFU Opus track.
    pub async fn send_pcm_frame(&self, frame: PcmFrame) -> Result<()> {
        self.local_track
            .write_pcm(frame)
            .await
            .context("write PCM frame to SFU audio track")
    }

    pub fn toggle_mic_muted(&self) -> bool {
        let prev = self.mic_muted.fetch_xor(true, Ordering::Relaxed);
        !prev
    }

    pub fn toggle_deafened(&self) -> bool {
        let prev = self.deafened.fetch_xor(true, Ordering::Relaxed);
        !prev
    }

    pub fn toggle_camera(&self) -> bool {
        let prev = self.camera_enabled.fetch_xor(true, Ordering::Relaxed);
        !prev
    }

    pub async fn snapshot(&self) -> HuddleSnapshot {
        let mic_muted = self.mic_muted.load(Ordering::Relaxed);
        let deafened = self.deafened.load(Ordering::Relaxed);
        let camera_enabled = self.camera_enabled.load(Ordering::Relaxed);
        let local_level = f32::from_bits(self.local_rms_bits.load(Ordering::Relaxed));
        let remote_levels = self.remote_rms.read().await;

        let mut participants = Vec::new();
        let mut seen_local = false;

        for p in self.call.participants() {
            let is_local = p.user_id == self.local_user_id;
            if is_local {
                seen_local = true;
            }
            let level = if is_local {
                local_level
            } else {
                remote_levels.get(&p.user_id).copied().unwrap_or(0.0)
            };
            participants.push(HuddleParticipant {
                user_id: p.user_id,
                audio_level: level,
                is_local,
                muted: is_local && mic_muted,
            });
        }

        if !seen_local {
            participants.insert(
                0,
                HuddleParticipant {
                    user_id: self.local_user_id.clone(),
                    audio_level: local_level,
                    is_local: true,
                    muted: mic_muted,
                },
            );
        }

        HuddleSnapshot {
            channel_id: self.channel_id.clone(),
            call_cid: self.call.cid(),
            mic_muted,
            deafened,
            camera_enabled,
            participants,
        }
    }

    pub async fn leave(self) -> Result<()> {
        let _ = self.cancel.send(true);
        if let Some(io) = &self.audio_io {
            io.stop();
        }
        tokio::time::timeout(Duration::from_secs(5), self.call.leave())
            .await
            .context("timed out leaving Stream Video call")?
            .context("leave Stream Video call")?;
        info!(channel = %self.channel_id, "left Stream Video Huddle");
        Ok(())
    }
}

impl Drop for HuddleSession {
    fn drop(&mut self) {
        let _ = self.cancel.send(true);
        if let Some(io) = &self.audio_io {
            io.stop();
        }
    }
}
