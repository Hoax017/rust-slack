# ADR-0003: Native Rust Huddles via `GetStream/stream-video-rust` (`getstream`)

- **Status:** Accepted
- **Date:** 2026-12-21
- **Decision:** Use the official Stream Video Rust SDK (`getstream = "0.2.1"`, from [`GetStream/stream-video-rust`](https://github.com/GetStream/stream-video-rust)) paired with `cpal` (macOS CoreAudio) and lock-free `ringbuf` queues for live two-way voice Huddles (with optional video tile stretch goal).

## Architecture

1. **Deterministic Huddle Call IDs:**
   - Every Slack channel or DM maps to a Stream Video call: type `"default"`, ID `"huddle-{channel_id}"`.
   - Starting or joining a Huddle calls `call.get_or_create(...)` then `call.join(JoinCallData::create(user_id))`.
   - Active Huddle state is announced in the channel via Stream Chat (`channel.custom.huddle` partial update / custom event) so the second client displays Slack's live Huddle badge and can join with one click.

2. **Real-Time Audio Pipeline (Zero Browser / Zero WebRTC-JS):**
   - `getstream` statically links `libopus 1.6.1` and `libvpx 1.17.0` on `aarch64-apple-darwin` (no external ffmpeg/brew libs needed).
   - **Capture (Mic → SFU):** `cpal` CoreAudio input callback pushes `f32`/`i16` samples into a lock-free SPSC `ringbuf`, drained by an async Tokio task into `LocalAudioTrack::opus()` (`publish_audio`) at 48 kHz mono/stereo with RMS level metering for UI speaking rings.
   - **Playback (SFU → Speakers):** `call.on_track(...)` + `call.update_subscriptions(SubscriptionConfig::audio_all())` receives remote `RemoteTrack`s, decodes Opus → PCM via `remote.next_pcm().await`, mixes into a lock-free SPSC `ringbuf`, and plays out via `cpal` CoreAudio output callback.
   - **Controls:** Instant local mic mute (silences outbound PCM / mutes publication), deafen toggle, live RMS audio level per participant, and clean `call.leave().await`.

3. **Stretch Goal — Video Tiles:**
   - `getstream` natively decodes inbound VP8/VP9 video tracks to I420 frames and accepts outbound video frames via local video tracks, enabling Huddle camera tiles rendered directly on GPUI Metal textures if enabled.
