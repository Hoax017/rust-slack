# `fast_slack`

A faithful, **100% pure native Rust** (zero WebViews, zero Electron, zero JS runtime) Slack desktop clone targeting locked **120fps** rendering and ultra-low system memory usage, powered by:

- **Stream Chat API** — custom lightweight native Rust REST + WebSocket client (`crates/stream-chat-rs`)
- **Stream Video Rust SDK** ([`GetStream/stream-video-rust`](https://github.com/GetStream/stream-video-rust) / `getstream` crate) — native Rust SFU WebRTC Huddles (`crates/fast-slack-huddle`)

## Traceability

- See [`docs/PROGRESS.md`](docs/PROGRESS.md) for current milestone status, next steps, and resumability notes.
- See [`docs/adr/`](docs/adr/) for Architecture Decision Records (native UI framework selection, Stream Chat WS protocol, Stream Video Huddles).
- See [`docs/benchmarks/`](docs/benchmarks/) for head-to-head macOS benchmarks against `/Applications/Slack.app`.
