//! How to plug Claude into the MCP server: the command to run, to copy.

use crate::app::SlackApp;
use gpui::{
    AnyElement, ClipboardItem, Context, FontWeight, div, prelude::*, px, rgb, rgba,
};

/// For Claude Code, wherever the app is installed.
fn command() -> String {
    let app = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "/Applications/Fast Slack.app/Contents/MacOS/fast_slack".into());
    format!("claude mcp add --scope user fast-slack -- \"{app}\" --mcp")
}

impl SlackApp {
    pub fn open_mcp_help(&mut self, cx: &mut Context<Self>) {
        self.profile_menu_open = false;
        self.mcp_help = Some(false);
        cx.notify();
    }

    pub fn render_mcp_help(&self, copied: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .px_3()
                .py_1p5()
                .rounded(px(6.0))
                .border_1()
                .border_color(t.border)
                .font_weight(FontWeight::BOLD)
                .cursor_pointer()
                .child(label)
        };
        let dialog = div()
            .id("mcp-help")
            .occlude()
            .w(px(560.0))
            .p_5()
            .flex()
            .flex_col()
            .gap_3()
            .rounded(px(12.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .text_color(t.text_primary)
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(div().text_size(px(18.0)).font_weight(FontWeight::BOLD).child("Brancher Claude"))
            .child("Lancez cette commande dans un terminal, puis ouvrez une nouvelle session Claude.")
            .child(
                div()
                    .p_3()
                    .rounded(px(8.0))
                    .bg(t.surface_hover)
                    .font_family("Menlo")
                    .text_size(px(12.0))
                    .child(command()),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(t.text_muted)
                    .child("Claude agit alors sous votre nom : envoyer, modifier, supprimer."),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(button("mcp-help-close", "Fermer").on_click(cx.listener(|this, _, _, cx| {
                        this.mcp_help = None;
                        cx.notify();
                    })))
                    .child(
                        button("mcp-help-copy", if copied { "Copié ✓" } else { "Copier" })
                            .bg(rgb(0x007A5A))
                            .text_color(rgb(0xFFFFFF))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(command()));
                                this.mcp_help = Some(true);
                                cx.notify();
                            })),
                    ),
            );
        div()
            .id("mcp-help-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000080))
            .on_click(cx.listener(|this, _, _, cx| {
                this.mcp_help = None;
                cx.notify();
            }))
            .child(dialog)
            .into_any_element()
    }
}
