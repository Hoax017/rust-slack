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

fn parse_args() -> (String, bool, Option<(f32, f32)>) {
    let mut profile = "alice".to_string();
    let mut bench_scroll = false;
    let mut offset: Option<(f32, f32)> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--profile" | "-p" => {
                if let Some(p) = args.next() {
                    profile = p;
                }
            }
            "--bench-scroll" => bench_scroll = true,
            "--left" => offset = Some((40.0, 60.0)),
            "--right" => offset = Some((740.0, 60.0)),
            _ => {}
        }
    }
    (profile, bench_scroll, offset)
}

fn main() {
    let (profile, bench_scroll, pos_override) = parse_args();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "fast_slack=info,stream_chat_rs=info,fast_slack_huddle=info".into()),
        )
        .init();

    let title = format!("Slack — Stream HQ ({profile})");

    Application::new().with_assets(SlackAssets).run(move |cx: &mut App| {
        let win_size = if pos_override.is_some() {
            size(px(700.0), px(840.0))
        } else {
            size(px(1380.0), px(880.0))
        };
        let bounds = match pos_override {
            Some((x, y)) => Bounds::new(point(px(x), px(y)), win_size),
            None => Bounds::centered(None, win_size, cx),
        };

        let profile_clone = profile.clone();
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
                let app = cx.new(|cx| SlackApp::new(profile_clone, bench_scroll, cx));
                let fh = app.read(cx).focus_handle.clone();
                window.focus(&fh);
                app
            },
        )
        .ok();
        cx.activate(true);
    });
}
