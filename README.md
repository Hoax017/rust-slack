# Fast Slack

A native macOS Slack client written in Rust with [GPUI](https://www.gpui.rs/), connected to a real Slack workspace.
Fork of [Nash0x7E2/rust-slack](https://github.com/Nash0x7E2/rust-slack), whose original demo ran on Stream.

> **Proof of concept.** It relies on Slack's unofficial web API, which is against Slack's terms of service and can break without notice.

## Resource usage

Both apps open in the background on a machine in use, sampled for one minute.
Apple M3, 24 GB, macOS 27.0.1, Slack 4.53.304.

| Metric | Slack | Fast Slack |
|---|---:|---:|
| Physical memory (`footprint`, all processes) | 869 MB | **217 MB** |
| Resident memory (RSS) | 414 MB | **89 MB** |
| Processes | 7 | **1** |
| Threads | 136 | **9** |
| Idle CPU (average) | 0.2 % | **0.2 %** |
| Size on disk | 510 MB | **30 MB** |

One run on one machine: Slack had been open for over an hour, Fast Slack for five minutes.
Cold start was not measured.

The interface is native (Metal), but the app is **not** free of web views: WebKit is used for sign-in, huddles, video and video clips, and uses more memory while one of those is open.

## Build and run

Needs macOS, the Xcode Command Line Tools and a Rust toolchain.

```bash
./packaging/build_dmg.sh
```

This writes `dist/Fast Slack.app` and a DMG. Open the app and sign in to your workspace; the session is kept in the macOS Keychain.

To keep the Keychain from asking again after each build, put the name of an Apple Development identity in `packaging/.identity`.

Use the packaged app: camera and microphone do not work with `cargo run`.

## MCP server for Claude

Turn on **Serveur MCP (Claude)** in the profile menu (off by default; remembered across restarts), then:

```bash
claude mcp add --scope user fast-slack -- "/Applications/Fast Slack.app/Contents/MacOS/fast_slack" --mcp
```

The tools read, search, send, edit, delete and react as you, with nothing marking a message as written by an assistant. Calls go to the running app over a Unix socket only your macOS user can open; the Slack session never leaves the app. While it is on, any program running as you can use it.

## More

- [`SLACK_POC.md`](SLACK_POC.md): how the connection to Slack works.
- [`HUDDLE_PLAN.md`](HUDDLE_PLAN.md): huddles (not yet tried with a real call).
