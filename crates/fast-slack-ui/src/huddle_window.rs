//! `--huddle`: a window running the Amazon Chime SDK, as a child of the app.
//! It gets no Slack token or cookie, only the meeting to join, on stdin:
//! `{"join": …}` then `{"cmd": "mic"}` lines. State goes back on stdout.

use serde_json::{Value, json};
use std::borrow::Cow;
use std::io::{BufRead, Write};
use std::time::{Duration, Instant};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::WebViewBuilder;
use wry::http::{Response, header};

const PAGE: &str = include_str!("../huddle-web/index.html");
const BUNDLE: &str = include_str!("../huddle-web/huddle.bundle.js");
const URL: &str = "fastslack://localhost/index.html";
/// Reports script and CSP failures, which would otherwise leave a blank window.
const ERRORS: &str = r#"
const report = (m) => window.ipc.postMessage(JSON.stringify({ type: "error", message: m }));
addEventListener("error", (e) => report(`page: ${e.message}`));
addEventListener("unhandledrejection", (e) => report(`page: ${e.reason?.message ?? e.reason}`));
addEventListener("securitypolicyviolation", (e) => {
  // Host only: paths and queries can hold credentials.
  let host = e.blockedURI;
  try { host = new URL(e.blockedURI).host; } catch {}
  report(`csp: ${e.violatedDirective} ${host}`);
});
"#;

enum Msg {
    /// From the parent process.
    Parent(Value),
    /// The parent is gone: leave.
    Closed,
    /// From the page.
    Page(Value),
}

fn emit(message: &Value) {
    // A closed pipe only means the parent is gone, which `Closed` handles.
    let _ = writeln!(std::io::stdout(), "{message}");
}

fn serve(path: &str) -> Response<Cow<'static, [u8]>> {
    let (status, kind, body) = match path {
        "/index.html" => (200, "text/html; charset=utf-8", PAGE),
        "/huddle.bundle.js" => (200, "text/javascript; charset=utf-8", BUNDLE),
        _ => (404, "text/plain", ""),
    };
    let mut response = Response::new(Cow::Borrowed(body.as_bytes()));
    *response.status_mut() = wry::http::StatusCode::from_u16(status).unwrap_or_default();
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, header::HeaderValue::from_static(kind));
    response
}

/// Shows the huddle until it ends. `probe` only reports what the web view
/// supports: no meeting, no device access.
pub fn run(probe: bool) -> ! {
    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let parent = event_loop.create_proxy();
    let page = event_loop.create_proxy();

    if !probe {
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if let Ok(value) = serde_json::from_str(&line)
                    && parent.send_event(Msg::Parent(value)).is_err()
                {
                    return;
                }
            }
            let _ = parent.send_event(Msg::Closed);
        });
    }

    let window = WindowBuilder::new()
        .with_title("Huddle")
        .with_inner_size(LogicalSize::new(640.0, 420.0))
        .with_visible(!probe)
        .build(&event_loop)
        .expect("huddle window");
    let webview = WebViewBuilder::new()
        .with_custom_protocol("fastslack".into(), |_, request| serve(request.uri().path()))
        .with_initialization_script(ERRORS)
        .with_url(URL)
        .with_user_agent(crate::login::user_agent())
        .with_autoplay(true)
        .with_incognito(true)
        .with_navigation_handler(|url| url.starts_with("fastslack://"))
        .with_ipc_handler(move |request| {
            if let Ok(value) = serde_json::from_str(request.body()) {
                let _ = page.send_event(Msg::Page(value));
            }
        })
        .build(&window)
        .expect("huddle web view");

    let mut ready = false;
    let mut joining = false;
    let mut join: Option<Value> = None;
    // Set once leaving: the longest we wait for the page to confirm.
    let mut deadline: Option<Instant> = None;
    let started = Instant::now();

    event_loop.run(move |event, _, control_flow| {
        let script = |js: String| {
            if let Err(e) = webview.evaluate_script(&js) {
                eprintln!("huddle: {e}");
            }
        };
        let mut leave = false;
        match event {
            Event::UserEvent(Msg::Parent(mut value)) => {
                if let Some(data) = value.get_mut("join") {
                    join = Some(data.take());
                } else if let Some(cmd @ ("mic" | "deafen" | "camera")) = value["cmd"].as_str() {
                    script(format!("fastSlack.command({})", json!(cmd)));
                } else if value["cmd"] == "leave" {
                    leave = true;
                }
            }
            Event::UserEvent(Msg::Closed) => leave = true,
            Event::UserEvent(Msg::Page(value)) => match value["type"].as_str() {
                Some("ready") => {
                    ready = true;
                    if probe {
                        script("fastSlack.probe()".into());
                    }
                }
                Some("ended") => {
                    emit(&value);
                    *control_flow = ControlFlow::Exit;
                    return;
                }
                kind => {
                    emit(&value);
                    if probe && kind == Some("probe") {
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                }
            },
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => leave = true,
            _ => {}
        }

        if ready && !leave && let Some(data) = join.take() {
            joining = true;
            script(format!("fastSlack.start({data})"));
        }
        // Nothing joined yet (the page may not even be loaded): just go.
        if leave && !joining {
            *control_flow = ControlFlow::Exit;
            return;
        }
        if leave && deadline.is_none() {
            window.set_visible(false);
            script("fastSlack.leave()".into());
            deadline = Some(Instant::now() + Duration::from_secs(3));
        }
        let limit = deadline.or(probe.then(|| started + Duration::from_secs(10)));
        *control_flow = match limit {
            Some(at) if Instant::now() >= at => ControlFlow::Exit,
            Some(at) => ControlFlow::WaitUntil(at),
            None => ControlFlow::Wait,
        };
    })
}
