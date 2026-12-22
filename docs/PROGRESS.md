# `fast_slack` Progress Log

Living engineering log kept in sync with micro-commits so the project can be resumed seamlessly at any point.

## Current Status

- **Phase 0 — Bootstrap & Isolated Stream App**: Done
  - [x] Initialize local git repo (`main`) with secret-safe `.gitignore`
  - [x] Provision dedicated Stream dev app `fast-slack-rust-dev` (`1740614`) under **Stream Dev Team** (`5380`, US East), strictly isolated via `.stream/` (gitignored)
  - [x] Build & run idempotent sample data seeder (`tools/seed/seed_workspace.py`) — 6 users, 2 workspaces, 14 channels/groups/DMs, 25 messages, threads, reactions, and Canvas docs
- **Phase 1 — Native Rust Spikes & ADRs**: Done
  - [x] Spike 1A: Evaluated `rust-ui.com` (`rust-ui/ui`) vs. GPUI `0.2.2` (`runtime_shaders`) → [ADR-0001](adr/0001-ui-framework.md) (GPUI selected; `rust-ui` requires `web-sys`/`js-sys`/WebView)
  - [x] Spike 1B: Stream Chat REST + `/api/v2/connect` WebSocket client (`crates/stream-chat-rs`) → [ADR-0002](adr/0002-stream-chat-protocol.md); live two-client DM roundtrip verified (`alice` ↔ `bob`, 14 channels watched)
  - [x] Spike 1C: `GetStream/stream-video-rust` (`getstream 0.2.1`) + `cpal` CoreAudio Huddle crate (`crates/fast-slack-huddle`) → [ADR-0003](adr/0003-stream-video-huddles.md); live 2-participant SFU audio join/subscribe/leave verified
- **Phase 2 — `stream-chat-rs` & `fast-slack-core`**: Done
  - [x] `crates/stream-chat-rs` — native Rust REST + `/api/v2/connect` WSS client with keepalive, reconnect, and nanosecond timestamp support
  - [x] `crates/fast-slack-core` — normalized Slack state store, multi-workspace support, live Canvas sync, and non-blocking Tokio service bridge
- **Phase 3 — Faithful Native Rust Slack UI**: Done
  - [x] `crates/fast-slack-ui` — pure GPUI `0.2.2` (direct macOS Metal, zero WebViews): Workspace Switcher, App Switcher Rail, Collapsible Sidebar (Starred/Channels/Private Groups/DMs), Scrollable Message Feed with inline Markdown & floating hover action toolbar, Reactions, Threads, Live Canvas, `Cmd+K` Quick Switcher, Aubergine Dark/Light toggle
- **Phase 4 — Live Huddles / Calling**: Done
  - [x] Integrated `fast-slack-huddle` (`getstream 0.2.1` SFU WebRTC + `cpal` CoreAudio) into sidebar Huddle mini-bar, channel header toggle, peer live-huddle banner, and expanded Huddle Stage with real Opus RMS speaking rings
- **Phase 5 — Two-Client Verification & Head-to-Head Benchmark vs. Slack.app**: Done
  - [x] Installed explicit `rustls` `aws-lc-rs` CryptoProvider for live WSS + WebRTC TLS
  - [x] Added two-client side-by-side launcher (`tools/launch_two_clients.sh`)
  - [x] Built & ran reproducible macOS benchmark (`tools/bench/benchmark_vs_slack.py`) → [Benchmark Report](benchmarks/slack_vs_fast_slack.md):
    - **RSS:** `1,172.4 MB` (Slack.app, 7 procs) vs. **`70.5 MB`** (`fast_slack`, 1 proc) — **16.6× lower**
    - **Physical Footprint (`footprint`):** `579.2 MB` vs. **`58.0 MB`** — **10.0× lower**
    - **Threads:** `131` vs. **`9`** — **14.6× fewer**
    - **Disk Footprint:** `273.0 MB` vs. **`20.8 MB`** — **13.1× smaller**
    - **WebView / WebKit Links:** **0** (`otool -L` verified)
    - **Active Scroll Frame Pacing:** `9.91 ms` avg / `10.50 ms` p99 (`~100.9 FPS` under 8.33ms timer drive, tight 0.11ms p50→p99 jitter)

## Quick Commands to Resume / Demo

```bash
# Run live two-client DM + Canvas + Huddle side-by-side (Alice & Bob)
./tools/launch_two_clients.sh

# Run automated live Stream Chat WSS 2-client smoke test
cargo run -p stream-chat-rs --example two_client_dm

# Run automated live Stream Video SFU 2-participant Huddle smoke test
cargo run -p fast-slack-huddle --example two_client_huddle

# Re-run head-to-head macOS benchmark vs /Applications/Slack.app
python3 tools/bench/benchmark_vs_slack.py
```

## Environment Verified

- OS: macOS (local Slack installed at `/Applications/Slack.app`)
- Rust: `rustc 1.99.1`
- Stream CLI: `getstream 1.29.0` (authenticated via Stream CLI)
