//! The MCP server for Claude. `fast_slack --mcp` speaks MCP on stdin/stdout
//! and passes each tool call to the running app over a Unix socket, so the
//! Slack session never leaves the app. Off until switched on in the app.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::OnceLock;
use tokio::sync::watch;

/// The app's own folder. Only the app serves: tests never set it.
static DIR: OnceLock<PathBuf> = OnceLock::new();
static SWITCH: OnceLock<watch::Sender<bool>> = OnceLock::new();

pub fn default_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/Fast Slack"))
}

pub(crate) fn dir() -> Option<&'static PathBuf> {
    DIR.get()
}

pub fn socket_path(dir: &std::path::Path) -> PathBuf {
    dir.join("mcp.sock")
}

fn flag(dir: &std::path::Path) -> PathBuf {
    dir.join("mcp-enabled")
}

/// Called once by the app, before the backend starts.
pub fn init(dir: PathBuf) {
    let on = flag(&dir).exists();
    let _ = DIR.set(dir);
    switch().send_replace(on);
}

pub(crate) fn switch() -> &'static watch::Sender<bool> {
    SWITCH.get_or_init(|| watch::channel(false).0)
}

pub fn enabled() -> bool {
    *switch().borrow()
}

/// Remembered for the next starts of the app.
pub fn set_enabled(on: bool) -> std::io::Result<()> {
    let Some(dir) = dir() else { return Ok(()) };
    if on {
        std::fs::create_dir_all(dir)?;
        std::fs::write(flag(dir), "")?;
    } else {
        match std::fs::remove_file(flag(dir)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    switch().send_replace(on);
    Ok(())
}

fn tool(name: &str, description: &str, props: Value, required: &[&str], kind: Kind) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {"type": "object", "properties": props, "required": required},
        "annotations": {
            "readOnlyHint": kind == Kind::Read,
            "destructiveHint": kind == Kind::Destroy,
        },
    })
}

#[derive(PartialEq)]
enum Kind {
    Read,
    Write,
    Destroy,
}

pub fn tools() -> Vec<Value> {
    use Kind::*;
    let text = |d: &str| json!({"type": "string", "description": d});
    let channel = || text("Conversation: its id (C…, D…, G…) or its exact name; a person's name for a direct message.");
    let ts = || text("Message timestamp, as returned by read_messages.");
    let limit = || json!({"type": "integer", "description": "1 to 100, default 20."});
    vec![
        tool("list_conversations", "Channels and direct messages.", json!({"query": text("Part of a name.")}), &[], Read),
        tool("search_users", "People of the workspace.", json!({"query": text("Part of a name or handle.")}), &["query"], Read),
        tool("read_messages", "Latest messages of a conversation.", json!({"channel": channel(), "limit": limit()}), &["channel"], Read),
        tool("read_thread", "A thread.", json!({"channel": channel(), "thread_ts": ts()}), &["channel", "thread_ts"], Read),
        tool("search_messages", "Slack search, with its operators (in:, from:, …).", json!({"query": text("What to look for."), "limit": limit()}), &["query"], Read),
        tool("unread_conversations", "Conversations with unread messages.", json!({}), &[], Read),
        tool("send_message", "Send a message as the signed-in user. Nothing marks it as sent by an assistant.", json!({"channel": channel(), "text": text("The message."), "thread_ts": text("To reply in a thread.")}), &["channel", "text"], Destroy),
        tool("schedule_message", "Send a message later.", json!({"channel": channel(), "text": text("The message."), "post_at": text("RFC 3339, e.g. 2026-01-31T09:00:00+01:00.")}), &["channel", "text", "post_at"], Destroy),
        tool("edit_message", "Change one of your messages.", json!({"channel": channel(), "ts": ts(), "text": text("The new message.")}), &["channel", "ts", "text"], Destroy),
        tool("delete_message", "Delete one of your messages.", json!({"channel": channel(), "ts": ts()}), &["channel", "ts"], Destroy),
        tool("react", "Add or remove a reaction.", json!({"channel": channel(), "ts": ts(), "emoji": text("Name without colons."), "remove": {"type": "boolean"}}), &["channel", "ts", "emoji"], Write),
        tool("mark_read", "Mark a conversation read up to a message.", json!({"channel": channel(), "ts": ts()}), &["channel", "ts"], Write),
        tool("set_status", "Set your status. Empty text and emoji clear it.", json!({"text": text("Status text."), "emoji": text("Name without colons."), "minutes": {"type": "integer"}}), &["text"], Write),
        tool("pause_notifications", "Pause notifications; 0 resumes them.", json!({"minutes": {"type": "integer"}}), &["minutes"], Write),
        tool("my_presence", "Whether Slack currently shows you as active.", json!({}), &[], Read),
        tool("open_conversation", "Show a conversation in the Fast Slack window.", json!({"channel": channel()}), &["channel"], Write),
    ]
}

/// The answer to one MCP message; `None` for a notification.
fn handle(line: &str, call: &mut dyn FnMut(&str, &Value) -> Result<String, String>) -> Option<Value> {
    let message: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(_) => {
            return Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "parse error"}}));
        }
    };
    let id = message.get("id")?.clone();
    let method = message["method"].as_str()?;
    let params = &message["params"];
    let info = json!({"name": "fast-slack", "version": env!("CARGO_PKG_VERSION")});
    let result = match method {
        // Clients up to 2025-11-25.
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or("2025-06-18");
            let version = if ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"].contains(&asked) {
                asked
            } else {
                "2025-11-25"
            };
            json!({"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": info})
        }
        // Clients from 2026-07-28.
        "server/discover" => json!({
            "resultType": "complete",
            "supportedVersions": ["2026-07-28"],
            "capabilities": {"tools": {}},
            "ttlMs": 0,
            "cacheScope": "private",
            "_meta": {"io.modelcontextprotocol/serverInfo": info},
        }),
        "ping" => json!({}),
        "tools/list" => json!({"resultType": "complete", "ttlMs": 0, "cacheScope": "private", "tools": tools()}),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            if !tools().iter().any(|t| t["name"] == name) {
                return Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32602, "message": "unknown tool"}}));
            }
            let (text, failed) = match call(name, &params["arguments"]) {
                Ok(text) => (text, false),
                Err(text) => (text, true),
            };
            json!({"resultType": "complete", "content": [{"type": "text", "text": text}], "isError": failed})
        }
        _ => {
            return Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "method not found"}}));
        }
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// One connection per call, so that the app can restart in between.
fn ask_app(socket: &std::path::Path, name: &str, arguments: &Value) -> Result<String, String> {
    let closed = "Ouvre Fast Slack et active « Serveur MCP » dans le menu de ton profil.";
    let mut stream = UnixStream::connect(socket).map_err(|_| closed.to_string())?;
    let request = json!({"name": name, "arguments": arguments});
    writeln!(stream, "{request}").map_err(|e| e.to_string())?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).map_err(|e| e.to_string())?;
    let reply: Value = serde_json::from_str(&reply).map_err(|_| closed.to_string())?;
    match reply["ok"].as_str() {
        Some(text) => Ok(text.to_string()),
        None => Err(reply["error"].as_str().unwrap_or("erreur").to_string()),
    }
}

/// `--mcp`: until stdin closes. Only protocol messages go to stdout.
pub fn run_bridge() {
    let Some(socket) = default_dir().map(|d| socket_path(&d)) else { return };
    let mut out = std::io::stdout();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = handle(&line, &mut |name, args| ask_app(&socket, name, args))
            && (writeln!(out, "{reply}").is_err() || out.flush().is_err())
        {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaks_both_handshakes_and_reports_tool_errors() {
        let mut call = |name: &str, _: &Value| Err(format!("{name} failed"));
        let mut ask = |line: &str| handle(line, &mut call);
        let init = ask(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#).unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert!(ask(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        let found = ask(r#"{"jsonrpc":"2.0","id":"a","method":"server/discover"}"#).unwrap();
        assert_eq!(found["result"]["supportedVersions"][0], "2026-07-28");
        let failed = ask(r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"send_message"}}"#).unwrap();
        assert_eq!(failed["result"]["isError"], true);
        let unknown = ask(r#"{"jsonrpc":"2.0","id":3,"method":"nope"}"#).unwrap();
        assert_eq!(unknown["error"]["code"], -32601);
    }
}
