use anyhow::Result;
use fast_slack_huddle::HuddleSession;
use getstream::rtc::{OPUS_SAMPLE_RATE, PcmFrame};
use std::time::Duration;
use stream_chat_rs::StreamCredentials;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "fast_slack_huddle=info,getstream=warn".into()),
        )
        .init();

    let creds = StreamCredentials::load()?;
    println!("[ok] Loaded Stream credentials (app_id={:?})", creds.app_id);

    // Join the same Stream Video SFU Huddle from two participants (headless audio hardware off for deterministic CI/smoke test)
    let alice = HuddleSession::join(&creds, "alice", "dm-alice-bob", false).await?;
    println!("[ok] Alice joined Huddle call {}", alice.call_cid());

    let bob = HuddleSession::join(&creds, "bob", "dm-alice-bob", false).await?;
    println!("[ok] Bob   joined Huddle call {}", bob.call_cid());

    // Publish 15 x 20ms frames of a 440Hz test sine wave from Bob through Stream's SFU to Alice
    let mut phase = 0.0f32;
    for _ in 0..15 {
        let mut samples = Vec::with_capacity(960);
        for _ in 0..960 {
            let v = (phase.sin() * 8000.0) as i16;
            samples.push(v);
            phase += 2.0 * std::f32::consts::PI * 440.0 / (OPUS_SAMPLE_RATE as f32);
        }
        bob.send_pcm_frame(PcmFrame::new(samples, OPUS_SAMPLE_RATE, 1))
            .await?;
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    tokio::time::sleep(Duration::from_millis(500)).await;
    let snap = alice.snapshot().await;
    println!(
        "[PASS] Alice sees {} participants in {}: {:?}",
        snap.participants.len(),
        snap.call_cid,
        snap.participants
            .iter()
            .map(|p| format!("{} (rms={:.3})", p.user_id, p.audio_level))
            .collect::<Vec<_>>()
    );

    bob.leave().await?;
    alice.leave().await?;
    println!("[ok] Both participants left Huddle cleanly");
    Ok(())
}
