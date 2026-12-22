mod theme;
mod text_input;

use gpui::{
    App, Application, Bounds, Context, TitlebarOptions, Window, WindowBounds, WindowOptions, div,
    point, prelude::*, px, size,
};
use theme::SlackTheme;

struct BootShell {
    theme: SlackTheme,
}

impl Render for BootShell {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(self.theme.canvas_bg)
            .text_color(self.theme.text_primary)
            .child("fast_slack — Pure Native Rust (GPUI Metal 120Hz)")
    }
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "fast_slack=info".into()),
        )
        .init();

    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.0), px(820.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("fast_slack".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(14.0), px(12.0))),
                }),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|_| BootShell {
                    theme: SlackTheme::aubergine_dark(),
                })
            },
        )
        .ok();
        cx.activate(true);
    });
}
