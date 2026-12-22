use anyhow::Result;
use serde_json::json;
use std::time::{Duration, Instant};
use stream_chat_rs::{StreamChatClient, StreamChatConfig, StreamCredentials};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "stream_chat_rs=info".into()),
        )
        .init();

    let creds = StreamCredentials::load()?;
    println!("[ok] Loaded Stream credentials (app_id={:?})", creds.app_id);

    let alice_token = creds.mint_user_token("alice")?;
    let bob_token = creds.mint_user_token("bob")?;

    let alice = StreamChatClient::new(StreamChatConfig::new(&creds.api_key, "alice", alice_token))?;
    let bob = StreamChatClient::new(StreamChatConfig::new(&creds.api_key, "bob", bob_token))?;

    let (alice_conn, bob_conn) = tokio::try_join!(alice.connect_ws(), bob.connect_ws())?;
    println!("[ok] Alice WS connected: {alice_conn}");
    println!("[ok] Bob   WS connected: {bob_conn}");

    let alice_channels = alice
        .query_channels(json!({ "members": { "$in": ["alice"] } }), 25, 30)
        .await?;
    println!(
        "[ok] Alice queried & watched {} channels",
        alice_channels.channels.len()
    );

    let mut alice_rx = alice.subscribe();
    let ping_text = format!(
        "Live Rust WS smoke test ping ({})",
        chrono::Utc::now().format("%H:%M:%S")
    );
    let t0 = Instant::now();
    let sent = bob
        .send_message("messaging", "dm-alice-bob", &ping_text, None)
        .await?;
    println!("[ok] Bob sent DM message id={}", sent.id);

    let deadline = tokio::time::sleep(Duration::from_secs(8));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => {
                anyhow::bail!("Timed out waiting for Alice to receive Bob's message.new over WebSocket");
            }
            ev = alice_rx.recv() => {
                let ev = ev?;
                if ev.event_type == "message.new"
                    && ev.message.as_ref().is_some_and(|m| m.id == sent.id)
                {
                    let elapsed = t0.elapsed().as_millis();
                    println!(
                        "[PASS] Alice received Bob's live DM over WSS in {elapsed}ms: {:?}",
                        ev.message.unwrap().text
                    );
                    break;
                }
            }
        }
    }

    alice.shutdown();
    bob.shutdown();
    Ok(())
}
