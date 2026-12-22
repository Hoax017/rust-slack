mod app;
mod assets;
mod components;
mod composer;
mod markdown;
mod message_feed;
mod quick_switcher;
mod rail;
mod right_pane;
mod sidebar;
mod text_input;
mod theme;
mod top_bar;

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
    let mut profile = "neevash".to_string();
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

    let title = format!("Rust Slack — Stream HQ ({profile})");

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
                let fh = app.read(cx).focus_handle.clone();
                window.focus(&fh);
                app
            },
        )
        .ok();
        cx.activate(true);
    });
}
