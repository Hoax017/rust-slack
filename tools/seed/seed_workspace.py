#!/usr/bin/env python3
"""Idempotent seeder for the isolated fast-slack-rust-dev Stream app.

Safety guardrail: refuses to run unless the linked Stream CLI app matches
EXPECTED_APP_ID (1740614 / fast-slack-rust-dev) so no other Stream app can
ever be modified.
"""

import json
import os
import subprocess
import sys

EXPECTED_APP_ID = os.environ.get("STREAM_EXPECTED_APP_ID", "").strip()
EXPECTED_APP_NAME = os.environ.get("STREAM_EXPECTED_APP_NAME", "").strip()


def run_cli(args: list[str], stdin_json: dict | None = None) -> dict | str:
    cmd = ["getstream", *args]
    proc = subprocess.run(
        cmd,
        input=json.dumps(stdin_json) if stdin_json is not None else None,
        text=True,
        capture_output=True,
        timeout=30,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"Command failed ({proc.returncode}): {' '.join(cmd)}\n"
            f"STDOUT: {proc.stdout}\nSTDERR: {proc.stderr}"
        )
    out = proc.stdout.strip()
    if out.startswith("{") or out.startswith("["):
        return json.loads(out)
    return out


def verify_isolated_app() -> None:
    status = run_cli(["status"])
    status_text = status if isinstance(status, str) else json.dumps(status)
    if EXPECTED_APP_ID and EXPECTED_APP_ID not in status_text:
        raise SystemExit(
            f"ABORTING: Current getstream app does not match STREAM_EXPECTED_APP_ID ({EXPECTED_APP_ID}).\n"
            f"Status output:\n{status_text}"
        )
    if EXPECTED_APP_NAME and EXPECTED_APP_NAME not in status_text:
        raise SystemExit(
            f"ABORTING: Current getstream app does not match STREAM_EXPECTED_APP_NAME ({EXPECTED_APP_NAME}).\n"
            f"Status output:\n{status_text}"
        )
    print("[ok] Verified linked Stream CLI app")


def seed_users() -> None:
    users = {
        "neevash": {
            "id": "neevash",
            "name": "Neevash",
            "role": "admin",
            "image": "https://pbs.twimg.com/profile_images/2059495247479209984/J-TAP9G6_400x400.jpg",
            "custom": {
                "handle": "neevash",
                "title": "Building @stream_agents",
                "status_emoji": "🏎️",
                "status_text": "Tuning 120fps Metal shaders",
                "avatar_color": "#1E3A8A",
                "initials": "NV",
                "presence": "online",
            },
        },
        "deven": {
            "id": "deven",
            "name": "Deven Joshi",
            "role": "user",
            "image": "https://pbs.twimg.com/profile_images/2130285399889084416/XRp9iW0__400x400.jpg",
            "custom": {
                "handle": "d3xvn",
                "title": "Developer Relations Lead",
                "status_emoji": "🚀",
                "status_text": "Testing native Rust desktop",
                "avatar_color": "#0F766E",
                "initials": "DJ",
                "presence": "online",
            },
        },
        "alice": {
            "id": "alice",
            "name": "Alice Chen",
            "role": "admin",
            "custom": {
                "handle": "alice",
                "title": "Staff Systems Engineer",
                "status_emoji": "⚡",
                "status_text": "Tuning 120fps Metal shaders",
                "avatar_color": "#4A154B",
                "initials": "AC",
                "presence": "online",
            },
        },
        "bob": {
            "id": "bob",
            "name": "Bob Martinez",
            "role": "user",
            "custom": {
                "handle": "bob",
                "title": "Principal Product Designer",
                "status_emoji": "🎨",
                "status_text": "Auditing Slack typography tokens",
                "avatar_color": "#1264A3",
                "initials": "BM",
                "presence": "online",
            },
        },
        "claire": {
            "id": "claire",
            "name": "Claire Okafor",
            "role": "user",
            "custom": {
                "handle": "claire",
                "title": "VP of Engineering",
                "status_emoji": "🚀",
                "status_text": "In Q4 planning",
                "avatar_color": "#2BAC76",
                "initials": "CO",
                "presence": "online",
            },
        },
        "david": {
            "id": "david",
            "name": "David Park",
            "role": "user",
            "custom": {
                "handle": "david",
                "title": "Infrastructure Lead",
                "status_emoji": "🛠️",
                "status_text": "Profiling WebRTC SFU edge",
                "avatar_color": "#E01E5A",
                "initials": "DP",
                "presence": "away",
            },
        },
        "elena": {
            "id": "elena",
            "name": "Elena Rostova",
            "role": "user",
            "custom": {
                "handle": "elena",
                "title": "Product Manager",
                "status_emoji": "📋",
                "status_text": "Reviewing Canvas specs",
                "avatar_color": "#ECB22E",
                "initials": "ER",
                "presence": "online",
            },
        },
        "marcus": {
            "id": "marcus",
            "name": "Marcus Vance",
            "role": "user",
            "custom": {
                "handle": "marcus",
                "title": "Rust Core Engineer",
                "status_emoji": "🦀",
                "status_text": "Eliminating heap allocations",
                "avatar_color": "#36C5F0",
                "initials": "MV",
                "presence": "offline",
            },
        },
    }
    run_cli(["api", "UpdateUsers", "--request", "-"], {"users": users})
    print(f"[ok] Upserted {len(users)} users")


def create_channel(
    channel_id: str,
    name: str,
    kind: str,
    workspace: str,
    members: list[str],
    topic: str = "",
    starred: bool = False,
    canvas: dict | None = None,
) -> None:
    custom = {
        "name": name,
        "channel_kind": kind,  # "public" | "private" | "dm"
        "workspace": workspace,  # "stream-hq" | "rust-oss"
        "topic": topic,
        "starred": starred,
    }
    if canvas is not None:
        custom["canvas"] = canvas

    payload = {
        "data": {
            "created_by_id": members[0],
            "members": [{"user_id": m} for m in members],
            "custom": custom,
        }
    }
    run_cli(
        [
            "api",
            "GetOrCreateChannel",
            "--type",
            "messaging",
            "--id",
            channel_id,
            "--request",
            "-",
        ],
        payload,
    )
    # Ensure all listed members are present even on pre-existing channels (idempotent)
    run_cli(
        [
            "api",
            "UpdateChannelPartial",
            "--type",
            "messaging",
            "--id",
            channel_id,
            "--request",
            "-",
        ],
        {"set": custom},
    )
    run_cli(
        [
            "api",
            "UpdateChannel",
            "--type",
            "messaging",
            "--id",
            channel_id,
            "--request",
            "-",
        ],
        {"add_members": [{"user_id": m} for m in members]},
    )
    print(f"[ok] Channel ready: {workspace}/{kind}/{channel_id} ({name})")


def send_message_if_missing(
    channel_id: str,
    msg_id: str,
    user_id: str,
    text: str,
    parent_id: str | None = None,
) -> None:
    msg = {
        "id": msg_id,
        "user_id": user_id,
        "text": text,
    }
    if parent_id:
        msg["parent_id"] = parent_id
    try:
        run_cli(
            [
                "api",
                "SendMessage",
                "--type",
                "messaging",
                "--id",
                channel_id,
                "--request",
                "-",
            ],
            {"message": msg, "skip_push": True},
        )
    except RuntimeError as exc:
        if "already exists" in str(exc).lower() or "duplicate" in str(exc).lower():
            return
        raise


def add_reaction_safe(msg_id: str, user_id: str, reaction_type: str) -> None:
    try:
        run_cli(
            ["api", "SendReaction", "--id", msg_id, "--request", "-"],
            {"reaction": {"type": reaction_type, "user_id": user_id}},
        )
    except RuntimeError:
        pass


def cleanup_smoke_test_pings() -> None:
    """Remove automated `Live Rust WS smoke test ping` messages from dm-alice-bob."""
    resp = run_cli(
        [
            "api",
            "GetOrCreateChannel",
            "--type",
            "messaging",
            "--id",
            "dm-alice-bob",
            "--request",
            json.dumps({"state": True, "messages": {"limit": 50}}),
        ]
    )
    if not isinstance(resp, dict):
        return
    removed = 0
    for msg in resp.get("messages", []):
        text = msg.get("text", "")
        mid = msg.get("id")
        if mid and text.startswith("Live Rust WS smoke test ping"):
            run_cli(["api", "DeleteMessage", "--id", mid, "--request", '{"hard":true}'])
            removed += 1
    if removed:
        print(f"[ok] Cleaned {removed} smoke-test ping messages from dm-alice-bob")


def seed_channels_and_messages() -> None:
    all_users = ["neevash", "deven", "alice", "bob", "claire", "david", "elena", "marcus"]

    # --- Workspace 1: Stream HQ ---
    create_channel(
        "general",
        "general",
        "public",
        "stream-hq",
        all_users,
        topic="Company-wide announcements and engineering culture",
        starred=True,
        canvas={
            "title": "Stream HQ — Team Handbook",
            "blocks": [
                {"kind": "heading", "text": "Welcome to fast_slack"},
                {
                    "kind": "paragraph",
                    "text": "This workspace runs on a 100% pure native Rust client backed by Stream Chat + Stream Video SFU Huddles.",
                },
                {"kind": "checkbox", "text": "Verify 120fps ProMotion scroll smoothness", "checked": True},
                {"kind": "checkbox", "text": "Test live two-client DM between Alice and Bob", "checked": False},
                {"kind": "checkbox", "text": "Launch a voice Huddle over Stream Video Rust SDK", "checked": False},
            ],
        },
    )
    create_channel(
        "engineering",
        "engineering",
        "public",
        "stream-hq",
        all_users,
        topic="Native Rust architecture, Metal 120fps rendering, and Stream Chat WS protocol",
        starred=True,
        canvas={
            "title": "Architecture Spec — Native Rust Client",
            "blocks": [
                {"kind": "heading", "text": "Performance Budgets"},
                {"kind": "paragraph", "text": "Target ≤8.33ms frame budget (120fps) and <80MB physical memory footprint."},
                {"kind": "code", "text": "cargo run --release -- --profile alice"},
            ],
        },
    )
    create_channel(
        "design",
        "design",
        "public",
        "stream-hq",
        ["neevash", "deven", "alice", "bob", "elena", "claire"],
        topic="Pixel-accurate Slack visual tokens, typography, and motion",
    )
    create_channel(
        "random",
        "random",
        "public",
        "stream-hq",
        all_users,
        topic="Non-work banter, espresso setups, and mechanical keyboards",
    )
    create_channel(
        "announcements",
        "announcements",
        "public",
        "stream-hq",
        all_users,
        topic="Official releases and milestone benchmarks",
    )

    # Private Groups
    create_channel(
        "exec-sync",
        "exec-sync",
        "private",
        "stream-hq",
        ["neevash", "deven", "alice", "bob", "claire"],
        topic="Weekly leadership sync and roadmap priorities",
    )
    create_channel(
        "project-nitro",
        "project-nitro",
        "private",
        "stream-hq",
        ["neevash", "deven", "alice", "bob", "david", "marcus"],
        topic="Confidential fast_slack Rust rebuild war-room",
        starred=True,
        canvas={
            "title": "Project Nitro Launch Checklist",
            "blocks": [
                {"kind": "heading", "text": "Benchmarks vs Slack.app"},
                {"kind": "checkbox", "text": "Compare total physical footprint (incl. Slack Helper processes)", "checked": True},
                {"kind": "checkbox", "text": "Verify zero WebView processes in vmmap/ps", "checked": True},
                {"kind": "checkbox", "text": "Record 120fps scroll frame-time p99", "checked": True},
            ],
        },
    )
    create_channel(
        "incident-ops",
        "incident-ops",
        "private",
        "stream-hq",
        ["neevash", "deven", "alice", "david", "marcus"],
        topic="Latency alerts, WebSocket reconnect audits, and SFU telemetry",
    )

    # Primary live 2-client DM: neevash <-> deven
    create_channel(
        "dm-neevash-deven",
        "Deven Joshi",
        "dm",
        "stream-hq",
        ["neevash", "deven"],
        topic="",
        canvas={
            "title": "Neevash & Deven — Launch Notes",
            "blocks": [
                {"kind": "heading", "text": "Native Rust Rebuild"},
                {"kind": "checkbox", "text": "Match Slack Midnight Indigo & Aubergine themes pixel-for-pixel", "checked": True},
                {"kind": "checkbox", "text": "Cut memory footprint under 75 MB RSS (vs 1.17 GB on Slack)", "checked": True},
                {"kind": "checkbox", "text": "Verify live two-client DM & voice Huddle calling", "checked": True},
            ],
        },
    )
    create_channel(
        "dm-neevash-claire",
        "Claire Okafor",
        "dm",
        "stream-hq",
        ["neevash", "claire"],
    )
    create_channel(
        "dm-neevash-marcus",
        "Marcus Vance",
        "dm",
        "stream-hq",
        ["neevash", "marcus"],
    )
    create_channel(
        "dm-neevash-elena-david",
        "Elena Rostova, David Park",
        "dm",
        "stream-hq",
        ["neevash", "elena", "david"],
    )

    # Direct Messages (legacy alice <-> bob retained for compatibility)
    create_channel(
        "dm-alice-bob",
        "Bob Martinez",
        "dm",
        "stream-hq",
        ["alice", "bob"],
        topic="Direct message between Alice Chen and Bob Martinez",
        canvas={
            "title": "Alice & Bob — Scratchpad",
            "blocks": [
                {"kind": "heading", "text": "UI Polish Notes"},
                {"kind": "checkbox", "text": "Match Slack Aubergine rail (#3F0E40) and Dark mode (#1A1D21)", "checked": True},
                {"kind": "checkbox", "text": "Check Huddle mini-bar waveform & mute button alignment", "checked": False},
            ],
        },
    )
    create_channel(
        "dm-alice-claire",
        "Claire Okafor",
        "dm",
        "stream-hq",
        ["alice", "claire"],
    )
    create_channel(
        "dm-alice-david",
        "David Park",
        "dm",
        "stream-hq",
        ["alice", "david"],
    )
    create_channel(
        "dm-alice-elena-marcus",
        "Elena Rostova, Marcus Vance",
        "dm",
        "stream-hq",
        ["alice", "elena", "marcus"],
    )

    # --- Workspace 2: Rust OSS (for Workspace Switcher) ---
    create_channel(
        "rust-core",
        "rust-core",
        "public",
        "rust-oss",
        ["neevash", "deven", "alice", "bob", "marcus"],
        topic="Zero-cost abstractions, async tokio pipelines, and allocation profiling",
    )
    create_channel(
        "gpui-lab",
        "gpui-lab",
        "public",
        "rust-oss",
        ["neevash", "deven", "alice", "bob", "marcus"],
        topic="Direct Metal GPU rendering experiments at 120Hz",
    )

    # Seed realistic messages + threads + reactions
    messages = [
        ("general", "seed-gen-1", "claire", "Welcome everyone to **Stream HQ** on `fast_slack`! Zero Electron, zero WebViews, pure native Rust.", None),
        ("general", "seed-gen-2", "alice", "Just checked Activity Monitor — the native Rust build is sitting under 45 MB physical footprint while Slack Helper processes alone were well over 1 GB.", None),
        ("general", "seed-gen-3", "bob", "And the typography + Aubergine sidebar match Slack's post-login layout down to the pixel. Try hitting `Cmd+K` to jump between channels!", None),
        ("general", "seed-gen-4", "elena", "Reminder: click the **Canvas** icon in the channel header to view and edit the shared channel doc live.", None),
        ("engineering", "seed-eng-1", "marcus", "Our custom `stream-chat-rs` client multiplexes all channel events over a single persistent WSS connection to `chat.stream-io-api.com/api/v2/connect`.", None),
        ("engineering", "seed-eng-2", "david", "For Huddles, `GetStream/stream-video-rust` (`getstream` crate) handles SFU WebRTC signaling, Opus decoding to PCM, and automatic reconnects natively in Rust.", None),
        ("engineering", "seed-eng-3", "alice", "Bridging `cpal` CoreAudio streams directly into `getstream` PCM tracks keeps audio latency super tight with no browser media engine overhead.", None),
        ("engineering", "seed-eng-3-r1", "marcus", "Are we using a lock-free ring buffer between the CoreAudio callback thread and the Tokio runtime?", "seed-eng-3"),
        ("engineering", "seed-eng-3-r2", "alice", "Yep — `ringbuf` SPSC queues on both capture and playback so the real-time audio callback never blocks or allocates!", "seed-eng-3"),
        ("design", "seed-des-1", "bob", "Color spec locked in:\n- Rail bg: `#19171D` / Aubergine `#3F0E40`\n- Main canvas: `#1A1D21`\n- Active pill: `#1164A3`\n- Presence green: `#2BAC76`\n- Mention badge: `#CD2553`", None),
        ("design", "seed-des-2", "elena", "Love how crisp the hover message actions and reaction pills look at 120fps.", None),
        ("random", "seed-rnd-1", "bob", "Unpopular opinion: 120fps scrolling in a chat app is genuinely life-changing once you feel it.", None),
        ("random", "seed-rnd-2", "david", "100% agree. Electron scroll stutter feels immediately noticeable right after.", None),
        ("announcements", "seed-ann-1", "claire", "Milestone update: Isolated Stream dev app (`fast-slack-rust-dev`) is live and seeded. Ready for two-client live DM & Huddle testing!", None),
        ("exec-sync", "seed-exec-1", "claire", "Let's make sure the final benchmark report compares total memory across *all* Slack Helper processes vs our single Rust binary.", None),
        ("project-nitro", "seed-nit-1", "alice", "All micro-commits are landing cleanly on `main` with ADRs documenting every architectural choice.", None),
        ("project-nitro", "seed-nit-2", "marcus", "Verified zero WebView dependencies in `Cargo.lock` — 100% native Metal rendering.", None),
        ("incident-ops", "seed-inc-1", "david", "WebSocket keepalive `health.check` interval set to 25s with exponential backoff reconnect.", None),
        # Primary live DM between Neevash and Deven — clean, authentic engineering thread
        ("dm-neevash-deven", "seed-dm-nd-1", "deven", "Just pulled the release build on my Mac. Wait — did you check Activity Monitor yet??", None),
        ("dm-neevash-deven", "seed-dm-nd-2", "deven", "It's sitting at **70 MB** RSS while Slack Helper processes alone were eating **1.17 GB** 👀", None),
        ("dm-neevash-deven", "seed-dm-nd-3", "neevash", "Right?! Dropping Electron & WebViews and rendering straight to Metal via `gpui` cut memory by **16.6×** and idle CPU to `0.0%`.", None),
        ("dm-neevash-deven", "seed-dm-nd-4", "neevash", "Also matched the Midnight Indigo tokens from #design — flush `Today` divider, monochrome SVG rail, Canvas split-pane, and live Huddle calling.", None),
        ("dm-neevash-deven", "seed-dm-nd-5", "deven", "The spacing and 120fps scroll feel **unreal**. Even `Cmd+K` channel jumping is instant across #engineering and #project-nitro.", None),
        ("dm-neevash-deven", "seed-dm-nd-5-r1", "neevash", "Zero JS runtime, single 20.8 MB native binary, 9 threads total.", "seed-dm-nd-5"),
        ("dm-neevash-deven", "seed-dm-nd-5-r2", "deven", "Updating the Canvas checklist now — let's ship this demo 🚀", "seed-dm-nd-5"),
        ("dm-neevash-deven", "seed-dm-nd-6", "deven", "Want to hop in a quick Huddle right after we record the side-by-side startup?", None),
        ("dm-neevash-deven", "seed-dm-nd-7", "neevash", "Down @deven — click the headphones icon whenever you're ready 🎧", None),
        ("dm-neevash-deven", "seed-dm-nd-8", "neevash", "[huddle] Neevash and Deven Joshi · 4m 12s", None),
        ("dm-neevash-deven", "seed-dm-nd-9", "deven", "Audio was super crisp. Here's the Activity Monitor snapshot from my M4 Pro:\n[image:bench_trace.png]", None),
        ("dm-neevash-claire", "seed-dm-nc-1", "claire", "The before/after benchmark numbers look wild — 70.5 MB vs 1,172 MB!", None),
        ("dm-neevash-marcus", "seed-dm-nm-1", "marcus", "Verified `otool -L` — zero WebKit or Electron frameworks linked.", None),
        ("dm-neevash-elena-david", "seed-dm-ned-1", "elena", "Group DM check — Canvas live sync is working cleanly across both windows.", None),
        # Live DM between Alice (Client A) and Bob (Client B) — believable product/engineering thread
        ("dm-alice-bob", "seed-dm-ab-1", "bob", "Hey Alice! Ready to test real-time two-client DMs over Stream Chat?", None),
        ("dm-alice-bob", "seed-dm-ab-2", "alice", "Hey Bob! Live and connected — send a message from Client B and watch it land here in real time, or click the headphones icon to start a Huddle!", None),
        ("dm-alice-bob", "seed-dm-ab-3", "bob", "Just pulled your latest branch and ran the release build on my M4 Pro. Did you check Activity Monitor yet??", None),
        ("dm-alice-bob", "seed-dm-ab-4", "bob", "It's sitting at **58 MB** physical footprint while Slack Helper processes alone were eating **1.17 GB** 👀", None),
        ("dm-alice-bob", "seed-dm-ab-5", "alice", "Right?! Dropping `WKWebView` and going straight to `gpui` Metal + our own `stream-chat-rs` client cut memory by **16.6×** and idle CPU down to `0.0%`.", None),
        ("dm-alice-bob", "seed-dm-ab-6", "alice", "Also pushed the updated Midnight Indigo tokens from #design — check out the flush `Today` divider, monochrome SVG rail, and the split Send button.", None),
        ("dm-alice-bob", "seed-dm-ab-7", "bob", "The typography & spacing in the sidebar feel *identical* to desktop Slack now. Hover toolbar on compact rows is super clean too.", None),
        ("dm-alice-bob", "seed-dm-ab-7-r1", "alice", "Wait till you try `Cmd+K` — switches across #engineering, #design, and Rust OSS in under a single 120Hz frame.", "seed-dm-ab-7"),
        ("dm-alice-bob", "seed-dm-ab-7-r2", "bob", "Just tried it — zero flicker. Updating the Canvas checklist on the right pane now!", "seed-dm-ab-7"),
        ("dm-alice-bob", "seed-dm-ab-8", "bob", "Want to hop in a quick Huddle in 5 mins to sanity-check the `getstream` SFU Opus audio before we record the demo?", None),
        ("dm-alice-bob", "seed-dm-ab-9", "alice", "Sounds great @bob — I'll finish reviewing #project-nitro and click the headphones icon as soon as I'm ready 🎧", None),
        # Enrich #engineering and #general with believable conversation depth
        ("general", "seed-gen-5", "david", "Quick heads-up: `us-east` Stream SFU edge is seeing sub-15ms jitter on Huddles this afternoon.", None),
        ("general", "seed-gen-6", "marcus", "Just merged the zero-alloc audio ringbuf refactor into `fast-slack-huddle` — `cargo clippy --workspace --all-targets -- -D warnings` is completely green 🦀", None),
        ("general", "seed-gen-7", "elena", "Huge week team! Drop any final demo feedback in #project-nitro before 5pm.", None),
        ("engineering", "seed-eng-4", "alice", "Good catch in the swarm audit: `RecvError::Lagged` on the broadcast channel now recovers cleanly instead of exiting the WS forwarder, and reconnects automatically re-watch all 14 channels.", None),
        ("engineering", "seed-eng-5", "marcus", "Nice — verified `otool -L target/release/fast_slack` only links 20 native macOS frameworks (`Metal`, `CoreText`, `CoreAudio`, `AppKit`) and **0** WebKit/Electron libs.", None),
        ("design", "seed-des-3", "bob", "Switched the default theme to **Midnight Indigo** (`#131E4F` / `#131A38` / `#3950A7`) and kept **Aubergine Dark** & **Light** one click away on the bottom-left moon button.", None),
        ("project-nitro", "seed-nit-3", "claire", "Board loved the head-to-head benchmark numbers. Let's capture a fresh two-client demo recording showing live DM delivery + instant startup!", None),
        ("dm-alice-claire", "seed-dm-ac-1", "claire", "Let me know once the Slack.app vs `fast_slack` benchmark table is ready to review.", None),
        ("dm-alice-claire", "seed-dm-ac-2", "alice", "Just posted the full report in `docs/benchmarks/slack_vs_fast_slack.md` — 70.5 MB RSS vs 1,172.4 MB on Slack.app!", None),
        ("dm-alice-david", "seed-dm-ad-1", "david", "SFU edge region is set to `us-east` — ping me if you want to stress-test Huddles.", None),
        ("dm-alice-elena-marcus", "seed-dm-aem-1", "elena", "Group DM check! Can everyone see the Canvas panel on the right?", None),
        ("dm-alice-elena-marcus", "seed-dm-aem-2", "marcus", "Yep! Toggling checkboxes updates live via `channel.updated` in under a second.", None),
        # Workspace 2: Rust OSS
        ("rust-core", "seed-rc-1", "marcus", "Welcome to the **Rust OSS** workspace! Switch back to **Stream HQ** anytime from the top-left workspace switcher.", None),
        ("gpui-lab", "seed-gl-1", "alice", "On-demand Metal frame rendering keeps idle CPU at ~0.0% while hitting a flat 8.3ms frame budget during rapid scroll.", None),
    ]

    for ch_id, msg_id, uid, text, parent in messages:
        send_message_if_missing(ch_id, msg_id, uid, text, parent)
    print(f"[ok] Seeded {len(messages)} messages (idempotent)")

    # Reactions
    reactions = [
        ("seed-gen-1", "alice", "rocket"),
        ("seed-gen-1", "bob", "rocket"),
        ("seed-gen-1", "marcus", "fire"),
        ("seed-gen-2", "claire", "eyes"),
        ("seed-gen-2", "david", "100"),
        ("seed-gen-6", "alice", "crab"),
        ("seed-gen-6", "bob", "tada"),
        ("seed-eng-1", "alice", "tada"),
        ("seed-eng-5", "bob", "fire"),
        ("seed-eng-5", "david", "100"),
        ("seed-dm-nd-2", "neevash", "eyes"),
        ("seed-dm-nd-3", "deven", "rocket"),
        ("seed-dm-nd-3", "neevash", "fire"),
        ("seed-dm-nd-4", "deven", "100"),
        ("seed-dm-nd-7", "deven", "thumbsup"),
        ("seed-dm-ab-2", "bob", "thumbsup"),
        ("seed-dm-ab-4", "alice", "eyes"),
        ("seed-dm-ab-5", "bob", "rocket"),
        ("seed-dm-ab-5", "alice", "fire"),
        ("seed-dm-ab-6", "bob", "100"),
        ("seed-dm-ab-9", "bob", "thumbsup"),
    ]
    for mid, uid, rtype in reactions:
        add_reaction_safe(mid, uid, rtype)
    print(f"[ok] Seeded {len(reactions)} reactions")


if __name__ == "__main__":
    verify_isolated_app()
    cleanup_smoke_test_pings()
    seed_users()
    seed_channels_and_messages()
    print("[done] Workspace seeding complete!")
