# `fast_slack` Progress Log

Living engineering log kept in sync with micro-commits so the project can be resumed seamlessly at any point.

## Current Status

- **Phase 0 — Bootstrap & Isolated Stream App**: Done
  - [x] Initialize local git repo (`main`) with secret-safe `.gitignore`
  - [x] Provision dedicated Stream dev app `fast-slack-rust-dev` (`1740614`) under **Stream Dev Team** (`5380`, US East), strictly isolated via `.stream/` (gitignored)
  - [x] Build & run idempotent sample data seeder (`tools/seed/seed_workspace.py`) — 6 users, 2 workspaces, 14 channels/groups/DMs, 25 messages, threads, reactions, and Canvas docs
- **Phase 1 — Native Rust Spikes & ADRs**: In progress
  - [ ] Spike 1A: Pure native Rust UI bake-off (`rust-ui.com` on Dioxus Native/Blitz vs. GPUI + `gpui-component`) → ADR-0001
  - [ ] Spike 1B: Stream Chat REST + WebSocket wire protocol spike → ADR-0002
  - [ ] Spike 1C: `GetStream/stream-video-rust` (`getstream` crate) + `cpal` CoreAudio Huddle spike → ADR-0003
- **Phase 2 — `stream-chat-rs` & `fast-slack-core`**: Pending
- **Phase 3 — Faithful Native Rust Slack UI**: Pending
- **Phase 4 — Live Huddles / Calling**: Pending
- **Phase 5 — Two-Client Verification & Head-to-Head Benchmark vs. Slack.app**: Pending

## Environment Verified

- OS: macOS (local Slack installed at `/Applications/Slack.app`)
- Rust: `rustc 1.99.1`
- Stream CLI: `getstream 1.29.0` (authenticated as `nash@getstream.io`)
