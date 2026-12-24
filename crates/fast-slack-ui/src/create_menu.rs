//! The "Créer" menu opened by the rail's "+".
use crate::app::{NavTab, RightPane, SlackApp};
use crate::components::mono_icon;
use crate::text_input::{SlackTextInput, TextInputEvent};
use fast_slack_core::Action;
use gpui::{
    Context, Entity, FontWeight, Focusable, Window, div, prelude::*, px, relative, rgb,
};

type Run = fn(&mut SlackApp, &mut Window, &mut Context<SlackApp>);

#[derive(Default)]
pub struct CreateState {
    pub open: bool,
    /// Name field of the new channel, present while its form is shown.
    name: Option<Entity<SlackTextInput>>,
    private: bool,
}

/// Slack's channel names: lower case, no spaces or punctuation, 80 characters.
pub fn channel_name(typed: &str) -> String {
    let mut name = String::new();
    for c in typed.trim().to_lowercase().chars() {
        let c = if c.is_whitespace() { '-' } else { c };
        let repeated = c == '-' && name.ends_with('-');
        if (c.is_alphanumeric() || c == '-' || c == '_') && !repeated {
            name.push(c);
        }
    }
    name.trim_matches('-').chars().take(80).collect()
}

impl SlackApp {
    pub fn toggle_create_menu(&mut self, cx: &mut Context<Self>) {
        self.create = CreateState {
            open: !self.create.open,
            ..Default::default()
        };
        self.workspace_menu_open = false;
        self.profile_menu_open = false;
        cx.notify();
    }

    fn close_create_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.create = CreateState::default();
        // Shortcuts need the focus back once the name field is gone.
        window.focus(&self.focus_handle);
        cx.notify();
    }

    /// ⌘N and ⌘⇧N.
    pub fn create_shortcut(&mut self, canvas: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Without the menu open, the focus stays where you were typing.
        if self.create.open {
            self.close_create_menu(window, cx);
        }
        if canvas {
            self.toggle_canvas_pane(cx);
        } else {
            self.open_quick_switcher(window, cx);
        }
    }

    /// Starts a huddle here; never leaves the one already joined.
    fn start_team_call(&mut self, cx: &mut Context<Self>) {
        let here = self
            .active_huddle
            .as_ref()
            .is_some_and(|h| h.channel_id == self.active_channel_id);
        if here {
            self.calls.open = false;
            self.right_pane = RightPane::Huddle;
        } else {
            self.toggle_huddle_for_active_channel(cx);
        }
    }

    fn show_channel_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let t = self.theme;
        let input = cx.new(|cx| SlackTextInput::new("nom-du-canal", false, cx));
        input.update(cx, |i, cx| {
            i.set_colors(t.text_primary, t.text_muted, t.link_blue, cx)
        });
        cx.subscribe_in(&input, window, |this, input, event: &TextInputEvent, window, cx| {
            match event {
                TextInputEvent::Changed(_) => cx.notify(),
                TextInputEvent::Escape => this.close_create_menu(window, cx),
                // Enter creates nothing: only the button does. Put the text back.
                TextInputEvent::Submitted(text) => {
                    let text = text.clone();
                    input.update(cx, |i, cx| i.insert_str(&text, cx));
                }
            }
        })
        .detach();
        window.focus(&input.read(cx).focus_handle(cx));
        self.create.name = Some(input);
        cx.notify();
    }

    fn confirm_new_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = &self.create.name else {
            return;
        };
        let name = channel_name(input.read(cx).value());
        if name.is_empty() {
            return;
        }
        let private = self.create.private;
        // Closed first: a second click cannot create a second channel.
        self.close_create_menu(window, cx);
        self.open_view(NavTab::Home, cx);
        self.act(Action::CreateChannel { name, private });
    }

    pub fn render_create_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let body = match &self.create.name {
            Some(input) => self.render_channel_form(input, cx).into_any_element(),
            None => self.render_create_rows(cx).into_any_element(),
        };
        div()
            .id("create-menu-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _, window, cx| this.close_create_menu(window, cx)))
            .child(
                div()
                    .id("create-menu")
                    .absolute()
                    .left(px(74.0))
                    .bottom(px(12.0))
                    .w(px(372.0))
                    .max_h(relative(0.94))
                    .overflow_y_scroll()
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .rounded(px(12.0))
                    .shadow_lg()
                    .py_2()
                    .flex()
                    .flex_col()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex_none()
                            .px_4()
                            .py_2()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child(if self.create.name.is_some() {
                                "Créer un canal"
                            } else {
                                "Créer"
                            }),
                    )
                    .child(body),
            )
    }

    fn render_create_rows(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme;
        let callable = self.active_channel().is_some() && !self.is_self_dm(&self.active_channel_id);
        let message: Run = |this, window, cx| this.create_shortcut(false, window, cx);
        let channel: Run = |this, window, cx| this.show_channel_form(window, cx);
        let call: Run = |this, window, cx| {
            this.close_create_menu(window, cx);
            this.start_team_call(cx);
        };
        let canvas: Run = |this, window, cx| this.create_shortcut(true, window, cx);
        let web: Run = |this, window, cx| {
            this.close_create_menu(window, cx);
            this.open_workspace_page(cx);
        };
        div()
            .flex_none()
            .flex()
            .flex_col()
            .child(self.create_row(
                "create-message",
                "icons/compose.svg",
                0x7C3085,
                "Message",
                "Lancer une conversation dans un canal ou un message direct",
                "⌘N",
                message,
                cx,
            ))
            .child(self.create_row(
                "create-channel",
                "icons/hash.svg",
                0x5B5F66,
                "Canal",
                "Lancer une conversation de groupe sur un sujet",
                "",
                channel,
                cx,
            ))
            .when(callable, |d| {
                d.child(self.create_row(
                    "create-call",
                    "icons/headphones.svg",
                    0x007A5A,
                    "Appel d'équipe",
                    "Lancer une discussion audio ou vidéo",
                    "",
                    call,
                    cx,
                ))
            })
            .child(self.create_row(
                "create-canvas",
                "icons/canvas.svg",
                0x1264A3,
                "Canevas",
                "Créer et partager du contenu",
                "⌘⇧N",
                canvas,
                cx,
            ))
            .child(self.create_row(
                "create-list",
                "icons/list.svg",
                0xC9820E,
                "Liste",
                "Suivre et gérer les projets",
                "",
                web,
                cx,
            ))
            .child(self.create_row(
                "create-workflow",
                "icons/workflow.svg",
                0xC2410C,
                "Flux de travail",
                "Automatiser les tâches quotidiennes",
                "",
                web,
                cx,
            ))
            .child(div().my_1().h(px(1.0)).w_full().bg(t.border_subtle))
            .child(
                div()
                    .id("create-invite")
                    .px_4()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .hover(|s| s.bg(t.surface_hover))
                    .on_click(cx.listener(move |this, _, window, cx| web(this, window, cx)))
                    .child(
                        div()
                            .w(px(48.0))
                            .flex()
                            .justify_center()
                            .child(mono_icon("icons/invite.svg", 20.0, t.text_secondary)),
                    )
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(t.text_primary)
                            .child("Inviter des personnes"),
                    ),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn create_row(
        &self,
        id: &'static str,
        icon: &'static str,
        color: u32,
        title: &'static str,
        detail: &'static str,
        shortcut: &'static str,
        run: Run,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .px_4()
            .py_2()
            .flex()
            .items_center()
            .gap_3()
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .on_click(cx.listener(move |this, _, window, cx| run(this, window, cx)))
            .child(
                div()
                    .flex_none()
                    .size(px(48.0))
                    .rounded_full()
                    .bg(rgb(color))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(mono_icon(icon, 22.0, rgb(0xFFFFFF))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .child(detail),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.0))
                    .text_color(t.text_muted)
                    .child(shortcut),
            )
    }

    fn render_channel_form(
        &self,
        input: &Entity<SlackTextInput>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let t = self.theme;
        let private = self.create.private;
        let name = channel_name(input.read(cx).value());
        let ready = !name.is_empty();
        div()
            .flex_none()
            .px_4()
            .pb_2()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .px_2()
                    .py_1p5()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(t.composer_border)
                    .text_size(px(14.0))
                    .child(input.clone()),
            )
            .when(ready, |d| {
                d.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .child(format!("Le canal s'appellera #{name}")),
                )
            })
            .child(
                div()
                    .id("create-channel-private")
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.create.private = !this.create.private;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(t.text_primary)
                            .child("Canal privé"),
                    )
                    .child(
                        div()
                            .w(px(36.0))
                            .h(px(20.0))
                            .rounded_full()
                            .px(px(2.0))
                            .flex()
                            .items_center()
                            .when(private, |d| d.justify_end().bg(t.send_green))
                            .when(!private, |d| d.bg(t.composer_border))
                            .child(div().size(px(16.0)).rounded_full().bg(rgb(0xFFFFFF))),
                    ),
            )
            .child(
                div().flex().justify_end().child(
                    div()
                        .id("create-channel-confirm")
                        .px_4()
                        .py_1p5()
                        .rounded(px(6.0))
                        .text_size(px(14.0))
                        .font_weight(FontWeight::BOLD)
                        .when(ready, |d| {
                            d.bg(t.send_green)
                                .text_color(rgb(0xFFFFFF))
                                .cursor_pointer()
                                .hover(|s| s.bg(t.send_green_hover))
                        })
                        .when(!ready, |d| d.bg(t.border_subtle).text_color(t.text_muted))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.confirm_new_channel(window, cx)
                        }))
                        .child("Créer"),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::channel_name;

    #[test]
    fn channel_names_follow_slack_rules() {
        assert_eq!(channel_name("  Projet Été 2026 !  "), "projet-été-2026");
        assert_eq!(channel_name("a  -  b_c"), "a-b_c");
        assert_eq!(channel_name("#!?"), "");
        assert_eq!(channel_name(&"x".repeat(100)).len(), 80);
    }
}
