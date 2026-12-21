# ADR-0002: Native Rust Stream Chat REST + WebSocket Client (`stream-chat-rs`)

- **Status:** Accepted
- **Date:** 2026-12-21
- **Decision:** Build a lightweight, zero-bloat native Rust client crate (`crates/stream-chat-rs`) directly against Stream Chat's HTTPS REST API and `/api/v2/connect` WebSocket protocol.

## Wire Protocol (Verified Against `GetStream/stream-chat-js`)

### 1. Authentication
- **JWT Generation (Local Dev / Two-Client Demo):** Standard HS256 JWT signed with `STREAM_API_SECRET`, claims `{ "user_id": "<id>" }` (or minted via `getstream token <user_id>`).
- **REST Headers & Query Params:**
  - Base URL: `https://chat.stream-io-api.com`
  - Headers:
    - `Authorization: <jwt>`
    - `stream-auth-type: jwt`
    - `x-stream-client: fast-slack-rust-0.1.0`
  - Query params: `api_key=<key>&user_id=<id>` (plus `connection_id=<conn_id>` for watch/query requests so Stream binds server-side event subscriptions to our WebSocket!).

### 2. Real-Time WebSocket (`/api/v2/connect`)
- **URL:** `wss://chat.stream-io-api.com/api/v2/connect?api_key=<key>&stream-auth-type=jwt&X-Stream-Client=fast-slack-rust-0.1.0`
- **First-Frame Auth (within 10s of open):**
  ```json
  {
    "token": "<jwt>",
    "user_details": { "id": "<user_id>" },
    "products": ["chat"]
  }
  ```
  *Critical:* `"products": ["chat"]` is required; without it, the server treats the socket as video-only and drops chat events and unread counts.
- **Handshake Completion:** Server replies with `{"type":"health.check","connection_id":"...","me":{...}}` (or `connection.ok`). Capture `connection_id` immediately before calling `POST /channels` with `watch: true`.
- **Keepalive Ping:** Every 20s after handshake, send `[{"type":"health.check","client_id":"<user_id>--<uuid>"}]`.
- **Reconnect:** Exponential backoff (500ms → 10s), re-authenticate, capture new `connection_id`, and re-watch channels.

### 3. REST Endpoints Used
- `POST /channels` — query channels/groups/DMs with `filter_conditions`, `sort`, `watch: true`, `state: true`, `presence: true`, `message_limit`.
- `POST /channels/{type}/{id}/query` — fetch/paginate channel history & watch single channel.
- `POST /channels/{type}/{id}/message` — send new message or thread reply (`parent_id`).
- `POST /messages/{id}/reaction` / `DELETE /messages/{id}/reaction/{type}` — add/remove emoji reactions.
- `POST /channels/{type}/{id}/event` — broadcast `typing.start`, `typing.stop`, or custom huddle/canvas signals.
- `POST /channels/{type}/{id}/read` — mark channel read.
- `PATCH /channels/{type}/{id}` — partial update channel `custom.canvas` for live Canvas sync (`channel.updated`).
- `GET /messages/{id}/replies` — fetch thread replies.

## Crate Dependencies
- `reqwest` (rustls-tls, json) + `tokio-tungstenite` (rustls-tls-webpki-roots) + `jsonwebtoken` + `serde`/`serde_json` + `tokio`.
