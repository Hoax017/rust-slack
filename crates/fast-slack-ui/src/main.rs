mod activity_view;
mod app;
mod assets;
mod calls_view;
mod components;
mod composer;
mod conversation_menu;
mod create_menu;
mod dm_header;
mod directory;
mod dm_list;
mod emoji_picker;
mod extras;
mod files;
mod files_view;
mod clip_window;
mod conv_files;
mod date_menu;
mod inline_player;
mod mcp_help;
mod focus_mode;
mod huddle_window;
mod links;
mod lists_view;
mod video_window;
mod voice;
mod login;
mod main_view;
mod markdown;
mod message_feed;
mod outbox;
mod quick_switcher;
mod profile_menu;
mod rail;
mod schedule_modal;
mod selectable;
mod search_pane;
mod rail_icons;
mod right_pane;
mod section_menu;
mod sidebar;
mod sidebar_drag;
mod text_input;
mod theme;
mod threads_view;
mod top_bar;
mod viewer;

use app::SlackApp;
use assets::SlackAssets;
use gpui::{
    App, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, point, prelude::*, px,
    size,
};

struct CliArgs {
    profile: String,
    bench_scroll: bool,
    bounds: Option<(f32, f32, f32, f32)>,
    demo_send: Option<(u64, String)>,
    demo_tour: bool,
}

fn parse_args() -> CliArgs {
    // The demo seed profiles (with their photos) are opt-in through `--profile`.
    let mut profile = "me".to_string();
    let mut bench_scroll = false;
    let mut bounds: Option<(f32, f32, f32, f32)> = None;
    let mut demo_send: Option<(u64, String)> = None;
    let mut demo_tour = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--profile" | "-p" => {
                if let Some(p) = args.next() {
                    profile = p;
                }
            }
            "--bench-scroll" => bench_scroll = true,
            "--left" => bounds = Some((24.0, 56.0, 710.0, 840.0)),
            "--right" => bounds = Some((746.0, 56.0, 710.0, 840.0)),
            "--bounds" => {
                if let Some(raw) = args.next() {
                    let parts: Vec<f32> = raw
                        .split(',')
                        .filter_map(|s| s.trim().parse::<f32>().ok())
                        .collect();
                    if parts.len() == 4 {
                        bounds = Some((parts[0], parts[1], parts[2], parts[3]));
                    }
                }
            }
            "--demo-send" => {
                if let Some(raw) = args.next()
                    && let Some((ms_str, msg)) = raw.split_once(':')
                    && let Ok(ms) = ms_str.trim().parse::<u64>()
                {
                    demo_send = Some((ms, msg.to_string()));
                }
            }
            "--demo-tour" => demo_tour = true,
            _ => {}
        }
    }
    CliArgs {
        profile,
        bench_scroll,
        bounds,
        demo_send,
        demo_tour,
    }
}

fn main() {
    // First: stdout belongs to the MCP client, and no window or Keychain here.
    if std::env::args().nth(1).as_deref() == Some("--mcp") {
        fast_slack_core::mcp::run_bridge();
        return;
    }
    if std::env::args().any(|a| a == "--logout") {
        let session = fast_slack_core::slack_session::delete();
        let oauth = fast_slack_core::slack_oauth::logout();
        login::forget_browser_data();
        match session.or(oauth) {
            Ok(()) => println!("Déconnecté."),
            Err(e) => eprintln!("{e:#}"),
        }
        return;
    }
    if std::env::args().any(|a| a == "--login") {
        login::run();
    }
    // Likewise for the huddle window, started by the backend.
    if std::env::args().any(|a| a == "--huddle") {
        huddle_window::run(false);
    }
    if std::env::args().any(|a| a == "--huddle-probe") {
        huddle_window::run(true);
    }
    // The clip recorder, given the file to write.
    if std::env::args().nth(1).as_deref() == Some("--clip")
        && let Some(file) = std::env::args_os().nth(2)
    {
        clip_window::run(std::path::Path::new(&file));
    }
    if std::env::args().nth(1).as_deref() == Some("--play")
        && let Some(file) = std::env::args_os().nth(2)
    {
        clip_window::play(std::path::Path::new(&file));
    }
    // The sign-in window has its own event loop, so it runs as a child process
    // of the same binary (which also keeps Keychain access to one program).
    if login::needed() && !login::sign_in() {
        eprintln!("Connexion annulée.");
        return;
    }
    let CliArgs {
        profile,
        bench_scroll,
        bounds: bounds_override,
        demo_send,
        demo_tour,
    } = parse_args();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "fast_slack=info,stream_chat_rs=info,fast_slack_huddle=info".into()),
        )
        .init();

    let title = "Rust Slack".to_string();

    Application::new().with_assets(SlackAssets).run(move |cx: &mut App| {
        let bounds = match bounds_override {
            Some((x, y, w, h)) => Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
            None => Bounds::centered(None, size(px(1380.0), px(880.0)), cx),
        };

        let profile_clone = profile.clone();
        let demo_send_clone = demo_send.clone();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(title.into()),
                    appears_transparent: true,
                    // Exact Slack Desktop 4.53 macOS traffic light offset
                    traffic_light_position: Some(point(px(14.0), px(11.0))),
                }),
                ..Default::default()
            },
            move |window, cx| {
                let app = cx.new(|cx| SlackApp::new(profile_clone, bench_scroll, demo_send_clone, demo_tour, cx));
                app.update(cx, |app, cx| app.watch_window(window, cx));
                let fh = app.read(cx).focus_handle.clone();
                window.focus(&fh);
                app
            },
        )
        .ok();
        cx.activate(true);
    });
}
