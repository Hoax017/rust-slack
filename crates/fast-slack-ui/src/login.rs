//! Sign-in window: the user logs into Slack's own web page, then the session is
//! stored in the Keychain. Unofficial; meant for the user's own account.

use fast_slack_core::slack_session::{self, Session};
use muda::{Menu, PredefinedMenuItem, Submenu};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::window::{Window, WindowBuilder};
use wry::{NewWindowResponse, WebView, WebViewBuilder};

enum Msg {
    Token(String),
    Load(String),
    Save(bool),
}

/// Scheme and host only: sign-in URLs carry secrets in their path and query.
fn redacted(url: &str) -> String {
    url.split(['?', '#']).next().unwrap_or("").split('/').take(3).collect::<Vec<_>>().join("/")
}

const SIGNIN_URL: &str = "https://slack.com/signin";
const CLIENT_URL: &str = "https://app.slack.com/client";
/// Slack refuses the bare web view user agent as an unsupported browser. The
/// web view is the system WebKit, so announce the installed Safari's version.
pub(crate) fn user_agent() -> String {
    let version = std::process::Command::new("defaults")
        .args(["read", "/Applications/Safari.app/Contents/Info", "CFBundleShortVersionString"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "26.0".into());
    format!(
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 \
         (KHTML, like Gecko) Version/{version} Safari/605.1.15"
    )
}

/// Runs on Slack pages only. Skips the "open the desktop app" page, then hands
/// the web client's token to the app.
const SCRIPT: &str = r#"
(() => {
  if (!location.hostname.endsWith(".slack.com")) return;
  if (location.pathname.startsWith("/ssb/redirect")) { location.href = "https://app.slack.com/client"; return; }
  if (location.origin !== "https://app.slack.com") return;
  const timer = setInterval(() => {
    try {
      const config = JSON.parse(localStorage.getItem("localConfig_v2"));
      const team = config.teams[config.lastActiveTeamId] || Object.values(config.teams)[0];
      if (team && team.token) { clearInterval(timer); window.ipc.postMessage(team.token); }
    } catch (_) {}
  }, 500);
})();
"#;

/// A token is only accepted from the Slack web client itself.
fn accepted_token(page: &str, body: &str) -> Option<String> {
    (page.starts_with("https://app.slack.com/") && body.starts_with("xoxc-"))
        .then(|| body.to_string())
}

fn is_slack_domain(domain: &str) -> bool {
    let domain = domain.trim_start_matches('.');
    domain == "slack.com" || domain.ends_with(".slack.com")
}

/// Whether nothing else can sign the app in, so the window is needed.
pub fn needed() -> bool {
    let set = |name: &str| std::env::var(name).is_ok_and(|v| !v.is_empty());
    !["SLACK_XOXC", "SLACK_USER_TOKEN", "SLACK_CLIENT_ID", "STREAM_API_KEY"]
        .iter()
        .any(|n| set(n))
        && option_env!("SLACK_CLIENT_ID").is_none()
        && match slack_session::try_load() {
            Ok(session) => session.is_none(),
            Err(e) => {
                eprintln!("{e:#}");
                alert_and_exit()
            }
        }
}

/// Without the Keychain there is no session to use: say so and stop.
fn alert_and_exit() -> ! {
    let script = r#"display alert "Fast Slack" message "Accès au Trousseau refusé. Relance l'application et choisis « Toujours autoriser » pour retrouver ta session Slack." as warning"#;
    let _ = std::process::Command::new("osascript")
        .args(["-e", script])
        .status();
    std::process::exit(1)
}

/// Deletes the sign-in window's cookies, Google's included.
pub fn forget_browser_data() {
    let Some(home) = std::env::var_os("HOME") else {
        return;
    };
    let library = std::path::PathBuf::from(home).join("Library");
    for dir in [
        "WebKit/fast_slack",
        "HTTPStorages/fast_slack",
        // Same data when running from the .app bundle.
        "WebKit/com.fastslack.poc",
        "HTTPStorages/com.fastslack.poc",
    ] {
        let _ = std::fs::remove_dir_all(library.join(dir));
    }
}

/// macOS only routes Cmd+C / Cmd+V to a web view through an Edit menu.
fn edit_menu() -> muda::Result<Menu> {
    let app = Submenu::with_items("Slack", true, &[&PredefinedMenuItem::quit(None)])?;
    let edit = Submenu::with_items(
        "Édition",
        true,
        &[
            &PredefinedMenuItem::undo(None),
            &PredefinedMenuItem::redo(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::cut(None),
            &PredefinedMenuItem::copy(None),
            &PredefinedMenuItem::paste(None),
            &PredefinedMenuItem::select_all(None),
        ],
    )?;
    Menu::with_items(&[&app, &edit])
}

/// Set by the parent process, which reads an unsaved session from our stdout.
const PARENT_ENV: &str = "FAST_SLACK_PARENT";

const SAVE_MODAL: &str = include_str!("save_modal.html");

/// The "keep me signed in?" window, shown once the browser window is gone.
fn save_modal(
    target: &EventLoopWindowTarget<Msg>,
    proxy: EventLoopProxy<Msg>,
) -> anyhow::Result<(Window, WebView)> {
    let size = LogicalSize::new(380.0, 470.0);
    let mut builder = WindowBuilder::new()
        .with_title("Fast Slack")
        .with_inner_size(size)
        .with_resizable(false);
    if let Some(monitor) = target.primary_monitor() {
        let screen: LogicalSize<f64> = monitor.size().to_logical(monitor.scale_factor());
        builder = builder.with_position(LogicalPosition::new(
            (screen.width - size.width) / 2.0,
            (screen.height - size.height) / 3.0,
        ));
    }
    let window = builder.build(target)?;
    let webview = WebViewBuilder::new()
        .with_html(SAVE_MODAL)
        .with_ipc_handler(move |request| {
            let _ = proxy.send_event(Msg::Save(request.body() == "yes"));
        })
        .build(&window)?;
    window.set_focus();
    Ok((window, webview))
}

/// Saves the session if the user agrees, otherwise hands it to the parent.
fn keep(session: Session, save: bool) -> ControlFlow {
    if save {
        match slack_session::save(&session) {
            Ok(()) => return ControlFlow::Exit,
            Err(e) => eprintln!("{e:#}"),
        }
    }
    // Only into the parent's pipe: never print credentials to a terminal.
    if std::env::var_os(PARENT_ENV).is_none() {
        return ControlFlow::ExitWithCode(1);
    }
    match serde_json::to_string(&session) {
        Ok(json) => {
            println!("{json}");
            ControlFlow::Exit
        }
        Err(_) => ControlFlow::ExitWithCode(1),
    }
}

/// Runs the window in a child process. An unsaved session ends up in this
/// process's environment, for this launch only. Returns false if cancelled.
pub fn sign_in() -> bool {
    let child = std::env::current_exe().and_then(|exe| {
        std::process::Command::new(exe)
            .arg("--login")
            .env(PARENT_ENV, "1")
            .stdout(std::process::Stdio::piped())
            .spawn()?
            .wait_with_output()
    });
    let Ok(out) = child else {
        return false;
    };
    let unsaved = String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|line| serde_json::from_str::<Session>(line).ok());
    if let Some(session) = unsaved {
        // SAFETY: called from `main` before any thread is started.
        unsafe {
            std::env::set_var("SLACK_XOXC", session.token);
            std::env::set_var("SLACK_XOXD", session.cookie);
        }
    }
    out.status.success()
}

/// Shows the window and exits the process: 0 once the session is saved.
pub fn run() -> ! {
    let event_loop = EventLoopBuilder::<Msg>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let modal_proxy = event_loop.create_proxy();
    let (nav_proxy, popup_proxy) = (event_loop.create_proxy(), event_loop.create_proxy());
    let window = WindowBuilder::new()
        .with_title("Connexion à Slack")
        .with_position(LogicalPosition::new(40.0, 60.0))
        .with_inner_size(LogicalSize::new(980.0, 760.0))
        .build(&event_loop)
        .expect("login window");
    let webview = WebViewBuilder::new()
        .with_url(SIGNIN_URL)
        .with_user_agent(user_agent())
        .with_initialization_script(SCRIPT)
        // Keep `slack://` links from handing the sign-in to the official app,
        // and carry on in the web client instead.
        .with_navigation_handler(move |url| {
            eprintln!("navigation: {}", redacted(&url));
            if url.starts_with("slack://") {
                let _ = nav_proxy.send_event(Msg::Load(CLIENT_URL.to_string()));
            }
            url.starts_with("https://") || url.starts_with("about:")
        })
        // There is only one window: links that want a new one open here.
        .with_new_window_req_handler(move |url, _| {
            eprintln!("nouvelle fenêtre: {}", redacted(&url));
            let target = if url.starts_with("https://") { url } else { CLIENT_URL.to_string() };
            let _ = popup_proxy.send_event(Msg::Load(target));
            NewWindowResponse::Deny
        })
        .with_ipc_handler(move |request| {
            if let Some(token) = accepted_token(&request.uri().to_string(), request.body()) {
                let _ = proxy.send_event(Msg::Token(token));
            }
        })
        .build(&window)
        .expect("login web view");

    // Kept alive for as long as the event loop runs.
    let menu = edit_menu();
    match &menu {
        Ok(menu) => menu.init_for_nsapp(),
        Err(e) => eprintln!("menu: {e}"),
    }

    // Exactly one of the two is open: the browser, then the question.
    let mut browser = Some((window, webview));
    let mut modal = None;
    let mut pending: Option<Session> = None;

    event_loop.run(move |event, target, control_flow| {
        let _ = &menu;
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Msg::Load(url)) => {
                if let Some((_, webview)) = &browser
                    && let Err(e) = webview.load_url(&url)
                {
                    eprintln!("{e}");
                }
            }
            Event::UserEvent(Msg::Token(token)) => {
                let Some((_, webview)) = &browser else {
                    return;
                };
                // `d` is set for `.slack.com`, which a lookup by page URL misses.
                let cookie = webview.cookies().ok().and_then(|all| {
                    all.into_iter()
                        .find(|c| c.name() == "d" && c.domain().is_some_and(is_slack_domain))
                        .map(|c| c.value().to_string())
                });
                let Some(cookie) = cookie else {
                    eprintln!("Cookie de session introuvable.");
                    return;
                };
                let session = Session { token, cookie };
                browser = None;
                match save_modal(target, modal_proxy.clone()) {
                    Ok(open) => {
                        modal = Some(open);
                        pending = Some(session);
                    }
                    // No window to ask in: keep it for this launch only.
                    Err(e) => {
                        eprintln!("{e:#}");
                        *control_flow = keep(session, false);
                    }
                }
            }
            Event::UserEvent(Msg::Save(save)) => {
                if let Some(session) = pending.take() {
                    modal = None;
                    *control_flow = keep(session, save);
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                // Closing the question means "not now", closing the browser cancels.
                *control_flow = match pending.take() {
                    Some(session) => keep(session, false),
                    None => ControlFlow::ExitWithCode(1),
                };
                modal = None;
            }
            _ => {}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::{accepted_token, is_slack_domain};

    #[test]
    fn the_session_cookie_must_belong_to_slack() {
        assert!(is_slack_domain(".slack.com"));
        assert!(is_slack_domain("app.slack.com"));
        assert!(!is_slack_domain("evilslack.com"));
    }

    #[test]
    fn only_the_slack_web_client_can_hand_over_a_token() {
        assert!(accepted_token("https://app.slack.com/client/T1", "xoxc-1").is_some());
        assert!(accepted_token("https://app.slack.com.evil.test/", "xoxc-1").is_none());
        assert!(accepted_token("https://evil.test/", "xoxc-1").is_none());
        assert!(accepted_token("https://app.slack.com/client", "hello").is_none());
    }
}
