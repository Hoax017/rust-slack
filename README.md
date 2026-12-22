# Rust Slack

![Cold start comparison between Slack and Rust Slack](docs/assets/startup_comparison.gif)

An experiment to rebuild the macOS Slack desktop app in native Rust (zero Electron, zero WebViews) with working real-time messaging and voice huddles. Built with [GPUI](https://www.gpui.rs/) on Metal, a custom Rust [Stream Chat](https://getstream.io/chat/) REST/WebSocket client, and [stream-video-rust](https://github.com/GetStream/stream-video-rust) + CoreAudio for huddles.

## Benchmarks

Measured head-to-head against `/Applications/Slack.app` (v4.53.304) on an Apple M4 Pro (24 GB, macOS). Full methodology and `otool -L` linkage output are in [`docs/benchmarks/slack_vs_fast_slack.md`](docs/benchmarks/slack_vs_fast_slack.md).

| Metric | Slack (Electron) | Rust Slack (Native) | Diff |
|---|---:|---:|---:|
| Total RAM (RSS, all processes) | 1,172.4 MB | **70.5 MB** | 16.6× lower |
| Physical Memory (`footprint`) | 579.2 MB | **58.0 MB** | 10.0× lower |
| Cold Start (ready to use) | 2.95 s | **0.90 s** (50 ms first frame) | 3.3× faster |
| OS Processes | 7 | **1** | 7 → 1 |
| OS Threads | 131 | **9** | 14.6× fewer |
| Idle CPU | 2.2% | **0.0%** | — |
| App Size on Disk | 273.0 MB | **20.8 MB** | 13.1× smaller |
| WebView / JS Runtime Links | Chromium / Electron | **0** | Pure Metal |

## Setup

### Prerequisites
- macOS (Apple Silicon or Intel) with Xcode Command Line Tools
- Rust toolchain (`rustup` / `cargo`)
- A [Stream](https://getstream.io/) app (Chat + Video enabled) and optionally the [Stream CLI](https://github.com/GetStream/stream-cli) (`getstream`) + Python 3 for seeding sample data

### 1. Configure Stream credentials

Either set environment variables:

```bash
export STREAM_API_KEY="your_api_key"
export STREAM_API_SECRET="your_api_secret"
```

Or link a Stream app via the Stream CLI, which writes `.stream/creds.yaml` (gitignored):

```bash
getstream init
```

### 2. Seed sample channels and messages (optional)

```bash
python3 tools/seed/seed_workspace.py
```

This creates sample users (`neevash`, `deven`, plus team members), public/private channels, direct messages, reactions, threads, and Canvas docs in your configured Stream app.

## Running

Build and run a single client:

```bash
cargo build --release --bin fast_slack
./target/release/fast_slack --profile neevash
```

Run two clients side-by-side to test live messaging, typing indicators, Canvas sync, and voice huddles:

```bash
./tools/launch_two_clients.sh
```

Or launch them manually with custom profiles and window positions:

```bash
./target/release/fast_slack --profile neevash --left &
./target/release/fast_slack --profile deven --right &
```

Re-run the head-to-head macOS benchmark against `/Applications/Slack.app`:

```bash
python3 tools/bench/benchmark_vs_slack.py
```

## Screenshots

### Main workspace
![Rust Slack main window](docs/assets/rust_slack_main.png)

### Live two-client messaging
![Two native Rust Slack clients messaging live](docs/assets/rust_slack_two_clients.png)
