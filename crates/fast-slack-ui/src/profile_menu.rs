//! The menu opened by your own avatar at the bottom of the rail.
use crate::app::SlackApp;
use crate::components::{mono_icon, user_avatar};
use crate::text_input::{SlackTextInput, TextInputEvent};
use crate::theme::ThemePreset;
use chrono::TimeZone;
use fast_slack_core::own::{Dnd, OwnAction, OwnProfile, OwnUpdate, Presence};
use fast_slack_core::{Action, BackendCommand};
use gpui::{
    AnyElement, Context, Entity, FontWeight, Focusable, Pixels, SharedString, Stateful, Window,
    div, img, prelude::*, px, rgb,
};
use std::path::PathBuf;

/// The emoji picker's target when it picks your status emoji.
pub const STATUS_PICK: &str = "profile-status";

/// The panel shown beside the menu.
#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Notifications,
    Profile,
    Preferences,
    Downloads,
}

struct Editor {
    input: Entity<SlackTextInput>,
    /// Emoji name without colons, possibly empty.
    emoji: String,
    saving: bool,
    error: Option<String>,
}

#[derive(Default)]
pub struct ProfileMenu {
    side: Option<Side>,
    editor: Option<Editor>,
    confirm_logout: bool,
    downloads: Vec<PathBuf>,
    /// The status field went away without a window at hand: give the focus
    /// back at the next frame, or the shortcuts stop working.
    pub refocus: bool,
    /// The last three are what Slack said, kept between openings.
    me: Option<OwnProfile>,
    pub presence: Option<Presence>,
    dnd: Dnd,
}

/// The name of a status emoji as shown: a glyph or `:name:`.
fn emoji_name(shown: &str) -> String {
    match emojis::get(shown).and_then(|e| e.shortcode()) {
        Some(name) => name.to_string(),
        None => shown
            .strip_prefix(':')
            .and_then(|s| s.strip_suffix(':'))
            .unwrap_or("")
            .to_string(),
    }
}

fn until_label(until: i64) -> String {
    let Some(at) = chrono::Local.timestamp_opt(until, 0).single() else {
        return String::new();
    };
    let format = if at.date_naive() == chrono::Local::now().date_naive() {
        "jusqu'à %H:%M"
    } else {
        "jusqu'au %d/%m à %H:%M"
    };
    at.format(format).to_string()
}

fn notifications_label(dnd: Dnd) -> String {
    match dnd {
        Dnd::Off => "Activées".into(),
        // Slack gave no end.
        Dnd::Snoozed(0) | Dnd::Quiet(0) => "En pause".into(),
        Dnd::Snoozed(t) | Dnd::Quiet(t) => format!("En pause {}", until_label(t)),
    }
}

/// Minutes from `now` to 9:00 the next day.
fn until_tomorrow(now: chrono::NaiveDateTime) -> u32 {
    let morning = (now.date() + chrono::Days::new(1))
        .and_hms_opt(9, 0, 0)
        .unwrap_or(now);
    (morning - now).num_minutes().max(1) as u32
}

/// Starts this program again without the session kept in its environment, so
/// that it asks to sign in.
fn relaunch_command(exe: PathBuf) -> std::process::Command {
    let mut command = std::process::Command::new(exe);
    command.args(std::env::args_os().skip(1));
    for name in ["SLACK_XOXC", "SLACK_XOXD", "SLACK_USER_TOKEN"] {
        command.env_remove(name);
    }
    command
}

impl ProfileMenu {
    pub fn dnd(&self) -> Dnd {
        self.dnd
    }
}

impl SlackApp {
    /// Against the demo backend there is no status, presence or session.
    fn on_slack(&self) -> bool {
        self.connection_id.as_deref() == Some("polling")
    }

    fn own(&mut self, action: OwnAction) {
        self.act(Action::Own(action));
    }

    pub fn toggle_profile_menu(&mut self, cx: &mut Context<Self>) {
        let open = !self.profile_menu_open;
        // Other code closes the menu by clearing the flag: start over here.
        self.profile.side = None;
        self.profile.editor = None;
        self.profile.confirm_logout = false;
        self.profile_menu_open = open;
        self.workspace_menu_open = false;
        if open {
            self.create = Default::default();
            if self.on_slack() {
                self.own(OwnAction::Load);
            }
        }
        cx.notify();
    }

    fn close_profile_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.profile_menu_open = false;
        self.profile.editor = None;
        // Shortcuts need the focus back once the status field is gone.
        window.focus(&self.focus_handle);
        cx.notify();
    }

    /// ⌘, and ⌘⇧J: the menu with one of its panels already out.
    pub fn open_profile_side(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        if !self.profile_menu_open {
            self.toggle_profile_menu(cx);
        }
        self.profile.editor = None;
        window.focus(&self.focus_handle);
        self.show_side(side, cx);
    }

    fn show_side(&mut self, side: Side, cx: &mut Context<Self>) {
        if side == Side::Downloads {
            self.profile.downloads = fast_slack_core::own::downloads();
        }
        // Its field would keep the old colors after a theme change.
        if self.profile.editor.take().is_some() {
            self.profile.refocus = true;
        }
        self.profile.side = Some(side);
        self.profile.confirm_logout = false;
        cx.notify();
    }

    pub fn apply_own_update(&mut self, update: OwnUpdate, cx: &mut Context<Self>) {
        match update {
            OwnUpdate::Profile(profile) => {
                if !profile.status_emoji.is_empty() {
                    self.backend.send(BackendCommand::LoadEmojis {
                        names: vec![profile.status_emoji.clone()],
                    });
                }
                self.profile.me = Some(profile);
            }
            OwnUpdate::Presence(presence) => self.profile.presence = Some(presence),
            OwnUpdate::Dnd(dnd) => self.profile.dnd = dnd,
            OwnUpdate::StatusSaved {
                user_id,
                emoji,
                name,
                text,
            } => {
                if let Some(user) = self.users.get_mut(&user_id) {
                    (user.status_emoji, user.status_text) = (emoji, text.clone());
                }
                if let Some(me) = &mut self.profile.me {
                    (me.status_emoji, me.status_text) = (name, text);
                }
                // A late answer must not take the focus from the composer.
                if self.profile.editor.take().is_some() && self.profile_menu_open {
                    self.profile.refocus = true;
                }
            }
            OwnUpdate::StatusFailed(error) => match &mut self.profile.editor {
                Some(editor) => {
                    editor.saving = false;
                    editor.error = Some(error);
                }
                None => self.status_error = Some(error),
            },
        }
        cx.notify();
    }

    /// Your status as (emoji name, text).
    fn own_status(&self) -> (String, String) {
        match &self.profile.me {
            Some(me) => (me.status_emoji.clone(), me.status_text.clone()),
            None => {
                let me = self.current_user_profile();
                (emoji_name(&me.status_emoji), me.status_text.clone())
            }
        }
    }

    fn open_status_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (emoji, text) = self.own_status();
        let t = self.theme;
        let input = cx.new(|cx| SlackTextInput::new("Quel est votre statut ?", false, cx));
        input.update(cx, |input, cx| {
            input.submit_empty = true;
            input.set_colors(t.text_primary, t.text_muted, t.link_blue, cx);
            input.insert_str(&text, cx);
        });
        cx.subscribe(&input, |this: &mut Self, input, event: &TextInputEvent, cx| {
            match event {
                TextInputEvent::Submitted(text) => {
                    // The field empties itself on Enter.
                    let text = text.clone();
                    input.update(cx, |input, cx| input.insert_str(&text, cx));
                    this.save_status(cx);
                }
                TextInputEvent::Escape => {
                    this.profile_menu_open = false;
                    this.profile.editor = None;
                    this.profile.refocus = true;
                    cx.notify();
                }
                TextInputEvent::Changed(_) => {}
            }
        })
        .detach();
        window.focus(&input.read(cx).focus_handle(cx));
        self.profile.editor = Some(Editor {
            input,
            emoji,
            saving: false,
            error: None,
        });
        self.profile.side = None;
        cx.notify();
    }

    pub fn status_emoji_picked(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = &mut self.profile.editor {
            editor.emoji = name;
            window.focus(&editor.input.read(cx).focus_handle(cx));
        }
        cx.notify();
    }

    fn save_status(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.profile.editor else {
            return;
        };
        if editor.saving {
            return;
        }
        editor.saving = true;
        editor.error = None;
        let text = editor.input.read(cx).value().trim().to_string();
        let emoji = editor.emoji.clone();
        self.own(OwnAction::SetStatus { emoji, text });
        cx.notify();
    }

    fn log_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Only what this app saved: the token is not revoked.
        if let Err(e) = fast_slack_core::own::forget_session() {
            self.status_error = Some(format!("Déconnexion impossible : {e:#}"));
            self.close_profile_menu(window, cx);
            return;
        }
        crate::login::forget_browser_data();
        if self.active_huddle.is_some() {
            self.backend.send(BackendCommand::LeaveHuddle);
        }
        let started = std::env::current_exe().and_then(|exe| relaunch_command(exe).spawn());
        match started {
            Ok(_) => cx.quit(),
            Err(e) => {
                self.status_error =
                    Some(format!("Déconnecté. Relance l'application ({e})"));
                self.close_profile_menu(window, cx);
            }
        }
    }

    fn emoji_mark(&self, name: &str) -> AnyElement {
        // A skin tone follows the name: "wave::skin-tone-2".
        let name = name.split("::").next().unwrap_or(name);
        if let Some(e) = emojis::get_by_shortcode(name) {
            div().text_size(px(18.0)).child(e.as_str()).into_any_element()
        } else if let Some(path) = fast_slack_core::avatars::photo(&format!(":{name}:")) {
            img(path).size(px(18.0)).into_any_element()
        } else if name.is_empty() {
            mono_icon("icons/smile.svg", 18.0, self.theme.text_muted).into_any_element()
        } else {
            div()
                .text_size(px(12.0))
                .child(format!(":{name}:"))
                .into_any_element()
        }
    }

    /// Our own entry says what the menu says: the list of people is polled far
    /// more slowly.
    pub(crate) fn follow_own_presence(&mut self) {
        if let Some(presence) = self.profile.presence
            && let Some(me) = self.users.get_mut(&self.current_user_id)
        {
            me.online = !presence.away;
        }
    }

    fn profile_row(&self, id: impl Into<SharedString>) -> Stateful<gpui::Div> {
        let t = self.theme;
        div()
            .id(id.into())
            .flex_none()
            .mx_1()
            .px_3()
            .py_1p5()
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .text_size(px(14.0))
            .text_color(t.text_primary)
    }

    fn separator(&self) -> gpui::Div {
        div().flex_none().h(px(1.0)).my_1().bg(self.theme.border_subtle)
    }

    fn hint(&self, text: impl Into<SharedString>) -> gpui::Div {
        div()
            .flex_none()
            .text_size(px(12.0))
            .text_color(self.theme.text_muted)
            .child(text.into())
    }

    fn button(&self, id: &'static str, label: &'static str, primary: bool) -> Stateful<gpui::Div> {
        let t = self.theme;
        div()
            .id(id)
            .px_3()
            .py_1()
            .rounded(px(6.0))
            .border_1()
            .border_color(if primary { t.send_green } else { t.border })
            .when(primary, |d| d.bg(t.send_green).text_color(rgb(0xFFFFFF)))
            .cursor_pointer()
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child(label)
    }

    fn profile_header(&self) -> gpui::Div {
        let t = self.theme;
        let me = self.current_user_profile();
        let snoozed = self.snoozed;
        let presence = self.profile.presence.map(|p| {
            let mark = div()
                .size(px(if snoozed { 14.0 } else { 9.0 }))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .map(|d| {
                    if p.away {
                        d.border_1().border_color(t.text_muted)
                    } else {
                        d.bg(t.presence_green)
                    }
                })
                .when(snoozed, |d| {
                    d.text_size(px(10.0))
                        .line_height(px(10.0))
                        .font_weight(FontWeight::BOLD)
                        .child(crate::components::mono_icon("icons/z.svg", 9.0, t.text_primary))
                });
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .child(mark)
                .child(self.hint(if p.away { "Absent(e)" } else { "Disponible" }))
        });
        div()
            .flex_none()
            .px_4()
            .py_2()
            .flex()
            .items_center()
            .gap_2p5()
            .child(user_avatar(
                &me.id,
                me.initials.clone(),
                me.avatar_color,
                36.0,
                7.0,
                13.0,
            ))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child(me.name.clone()),
                    )
                    .children(presence),
            )
    }

    fn status_box(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let frame = div()
            .flex_none()
            .mx_3()
            .my_1()
            .px_2()
            .py_1p5()
            .rounded(px(8.0))
            .border_1()
            .border_color(t.border);
        let Some(editor) = &self.profile.editor else {
            let (emoji, text) = self.own_status();
            let empty = emoji.is_empty() && text.is_empty();
            return frame
                .id("profile-status")
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .hover(|s| s.bg(t.surface_hover))
                .text_size(px(14.0))
                .text_color(if empty { t.text_muted } else { t.text_primary })
                .child(self.emoji_mark(&emoji))
                .child(if empty {
                    "Mettez à jour votre statut".to_string()
                } else {
                    text
                })
                .on_click(cx.listener(|this, _, window, cx| this.open_status_editor(window, cx)))
                .into_any_element();
        };
        let emoji = editor.emoji.clone();
        frame
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("status-emoji")
                            .flex_none()
                            .cursor_pointer()
                            .child(self.emoji_mark(&emoji))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_emoji_picker(Some(STATUS_PICK.into()), window, cx);
                            })),
                    )
                    .child(div().flex_1().min_w_0().child(editor.input.clone()))
                    .child(
                        div()
                            .id("status-clear")
                            .flex_none()
                            .cursor_pointer()
                            .child(mono_icon("icons/close.svg", 14.0, t.text_muted))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(editor) = &mut this.profile.editor {
                                    editor.emoji.clear();
                                    editor.input.update(cx, |input, cx| input.clear(cx));
                                }
                                cx.notify();
                            })),
                    ),
            )
            .children(editor.error.clone().map(|e| {
                div()
                    .text_size(px(12.0))
                    .text_color(t.mention_red)
                    .child(e)
            }))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .text_color(t.text_primary)
                    .child(self.button("status-cancel", "Annuler", false).on_click(
                        cx.listener(|this, _, window, cx| {
                            this.profile.editor = None;
                            window.focus(&this.focus_handle);
                            cx.notify();
                        }),
                    ))
                    .child(
                        self.button(
                            "status-save",
                            if editor.saving {
                                "Envoi…"
                            } else {
                                "Enregistrer"
                            },
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.save_status(cx))),
                    ),
            )
            .into_any_element()
    }

    fn logout_entry(&self, cx: &mut Context<Self>) -> AnyElement {
        let name = self.active_workspace().name.clone();
        if !self.profile.confirm_logout {
            return self
                .profile_row("profile-logout")
                .child(format!("Se déconnecter de {name}"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.profile.confirm_logout = true;
                    this.profile.side = None;
                    cx.notify();
                }))
                .into_any_element();
        }
        div()
            .flex_none()
            .px_4()
            .py_1p5()
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(14.0))
            .text_color(self.theme.text_primary)
            .child(format!("Se déconnecter de {name} sur cet appareil ?"))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(self.button("logout-cancel", "Annuler", false).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.profile.confirm_logout = false;
                            cx.notify();
                        }),
                    ))
                    .child(
                        self.button("logout-confirm", "Se déconnecter", true)
                            .on_click(cx.listener(|this, _, window, cx| this.log_out(window, cx))),
                    ),
            )
            .into_any_element()
    }

    /// A row that opens a panel beside the menu.
    fn side_row(
        &self,
        side: Side,
        id: &'static str,
        label: &'static str,
        hint: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let t = self.theme;
        self.profile_row(id)
            .when(self.profile.side == Some(side), |d| d.bg(t.surface_hover))
            .child(label)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(self.hint(hint))
                    .when(side != Side::Profile, |d| {
                        d.child(mono_icon("icons/chevron-right.svg", 12.0, t.text_muted))
                    }),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.show_side(side, cx)))
    }

    fn side_panel(&self, side: Side, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.theme;
        match side {
            Side::Notifications => {
                let now = chrono::Local::now().naive_local();
                let mut rows: Vec<AnyElement> = vec![
                    self.hint("Mettre les notifications en pause")
                        .px_4()
                        .py_1()
                        .into_any_element(),
                ];
                for (label, minutes) in [
                    ("Pendant 30 minutes", 30),
                    ("Pendant 1 heure", 60),
                    ("Pendant 2 heures", 120),
                    ("Jusqu'à demain 9:00", until_tomorrow(now)),
                ] {
                    rows.push(
                        self.profile_row(label)
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.own(OwnAction::Snooze(minutes));
                                this.profile.side = None;
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                if self.profile.dnd != Dnd::Off {
                    rows.push(self.separator().into_any_element());
                    rows.push(
                        self.profile_row("dnd-resume")
                            .child("Reprendre les notifications")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.own(OwnAction::Resume);
                                this.profile.side = None;
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                rows
            }
            Side::Preferences => {
                let mut rows = vec![self.hint("Thème").px_4().py_1().into_any_element()];
                for (preset, name) in [
                    (ThemePreset::MidnightDark, "Minuit"),
                    (ThemePreset::AubergineDark, "Aubergine sombre"),
                    (ThemePreset::AubergineLight, "Aubergine clair"),
                ] {
                    rows.push(
                        self.profile_row(name)
                            .child(name)
                            .when(t.preset == preset, |d| {
                                d.child(mono_icon("icons/check.svg", 14.0, t.presence_green))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_theme(preset, cx);
                            }))
                            .into_any_element(),
                    );
                }
                rows
            }
            Side::Profile => {
                let me = self.current_user_profile();
                let card = self.profile.me.clone().unwrap_or_default();
                let (emoji, status) = self.own_status();
                let mut rows = vec![
                    div()
                        .flex_none()
                        .flex()
                        .justify_center()
                        .py_2()
                        .child(user_avatar(
                            &me.id,
                            me.initials.clone(),
                            me.avatar_color,
                            128.0,
                            12.0,
                            40.0,
                        ))
                        .into_any_element(),
                ];
                let status = (!emoji.is_empty() || !status.is_empty()).then(|| {
                    let emoji = emoji.split("::").next().unwrap_or("");
                    let shown = match emojis::get_by_shortcode(emoji) {
                        Some(e) => e.as_str().to_string(),
                        None if emoji.is_empty() => String::new(),
                        None => format!(":{emoji}:"),
                    };
                    format!("{shown} {status}")
                });
                let real = if card.real_name.is_empty() {
                    me.name.clone()
                } else {
                    card.real_name
                };
                let title = if card.title.is_empty() {
                    me.title.clone()
                } else {
                    card.title
                };
                for (label, value) in [
                    ("Nom complet", real),
                    ("Nom d'affichage", card.display_name),
                    ("Fonction", title),
                    ("Statut", status.unwrap_or_default()),
                    ("E-mail", card.email),
                    ("Téléphone", card.phone),
                ] {
                    if value.is_empty() {
                        continue;
                    }
                    rows.push(
                        div()
                            .flex_none()
                            .px_4()
                            .py_1()
                            .flex()
                            .flex_col()
                            .child(self.hint(label))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(t.text_primary)
                                    .child(value),
                            )
                            .into_any_element(),
                    );
                }
                rows
            }
            Side::Downloads => {
                let mut rows = vec![
                    self.hint("Enregistrés par cette application")
                        .px_4()
                        .py_1()
                        .into_any_element(),
                ];
                if self.profile.downloads.is_empty() {
                    rows.push(
                        div()
                            .px_4()
                            .py_2()
                            .text_size(px(14.0))
                            .text_color(t.text_primary)
                            .child("Aucun téléchargement")
                            .into_any_element(),
                    );
                }
                for (i, path) in self.profile.downloads.iter().enumerate() {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let path = path.clone();
                    rows.push(
                        self.profile_row(format!("download-{i}"))
                            .child(div().min_w_0().truncate().child(name))
                            .on_click(cx.listener(move |_, _, _, cx| cx.reveal_path(&path)))
                            .into_any_element(),
                    );
                }
                rows
            }
        }
    }

    pub fn render_profile_menu(
        &self,
        max_height: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let slack = self.on_slack();
        let panel = move |id: &'static str, left: f32, width: f32| {
            div()
                .id(id)
                .occlude()
                .absolute()
                .left(px(left))
                .bottom(px(8.0))
                .w(px(width))
                .max_h(max_height)
                .overflow_y_scroll()
                .py_2()
                .flex()
                .flex_col()
                .bg(t.surface_bg)
                .border_1()
                .border_color(t.border)
                .rounded(px(10.0))
                .shadow_lg()
                .on_click(|_, _, cx| cx.stop_propagation())
        };

        let mut menu = panel("profile-popover", 74.0, 300.0).child(self.profile_header());
        if slack {
            menu = menu.child(self.status_box(cx));
            // Offered once Slack said which way round it is.
            if let Some(presence) = self.profile.presence {
                let away = presence.manual_away;
                menu = menu.child(
                    self.profile_row("profile-presence")
                        .child(if away {
                            "Me signaler actif"
                        } else {
                            "Me signaler absent(e)"
                        })
                        .on_click(cx.listener(move |this, _, _, _| {
                            this.own(OwnAction::SetAway(!away));
                        })),
                );
            }
            menu = menu.child(self.side_row(
                Side::Notifications,
                "profile-notifications",
                "Notifications",
                notifications_label(self.profile.dnd),
                cx,
            ));
        }
        menu = menu
            .child(self.separator())
            .child(self.side_row(Side::Profile, "profile-profile", "Profil", "", cx))
            .child(self.side_row(
                Side::Preferences,
                "profile-preferences",
                "Préférences",
                "⌘,",
                cx,
            ));
        if slack {
            let active = fast_slack_core::active::enabled();
            menu = menu.child(
                self.profile_row("profile-stay-active")
                    .child("Rester actif tant que l'app tourne")
                    .child(self.hint(if active { "Activé" } else { "Désactivé" }))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        if let Err(e) = fast_slack_core::active::set_enabled(!active) {
                            eprintln!("stay-active switch: {e}");
                        }
                        cx.notify();
                    })),
            );
            let on = fast_slack_core::mcp::enabled();
            menu = menu.child(
                self.profile_row("profile-mcp")
                    .child("Serveur MCP (Claude)")
                    .child(self.hint(if on { "Activé" } else { "Désactivé" }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        match fast_slack_core::mcp::set_enabled(!on) {
                            // Just switched on: show how to use it.
                            Ok(()) if !on => this.open_mcp_help(cx),
                            Ok(()) => {}
                            Err(e) => eprintln!("MCP server switch: {e}"),
                        }
                        cx.notify();
                    })),
            );
            if on {
                menu = menu.child(
                    self.profile_row("profile-mcp-help")
                        .child("Commande d'installation pour Claude")
                        .on_click(cx.listener(|this, _, _, cx| this.open_mcp_help(cx))),
                );
            }
        }
        if slack {
            menu = menu.child(
                self.profile_row("profile-account")
                    .child("Paramètres du compte")
                    .child(self.hint("↗"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        cx.open_url(&format!("{}account/settings", this.workspace_url()));
                        this.close_profile_menu(window, cx);
                    })),
            );
        }
        menu = menu.child(self.separator()).child(self.side_row(
            Side::Downloads,
            "profile-downloads",
            "Téléchargements",
            "⌘⇧J",
            cx,
        ));
        if slack {
            menu = menu.child(self.separator()).child(self.logout_entry(cx));
        }

        let side = self.profile.side.map(|side| {
            panel("profile-side", 378.0, 260.0).children(self.side_panel(side, cx))
        });
        div()
            .id("profile-popover-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _, window, cx| this.close_profile_menu(window, cx)))
            .child(menu)
            .children(side)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shown_status_emoji_gets_its_name_back() {
        assert_eq!(emoji_name("🌴"), "palm_tree");
        assert_eq!(emoji_name(":party-parrot:"), "party-parrot");
        assert_eq!(emoji_name(""), "");
    }

    #[test]
    fn a_pause_without_an_end_shows_no_date() {
        assert_eq!(notifications_label(Dnd::Snoozed(0)), "En pause");
        assert_eq!(notifications_label(Dnd::Off), "Activées");
    }

    #[test]
    fn until_tomorrow_ends_at_nine() {
        let at = |h, m| {
            chrono::NaiveDate::from_ymd_opt(2026, 3, 31)
                .unwrap()
                .and_hms_opt(h, m, 0)
                .unwrap()
        };
        assert_eq!(until_tomorrow(at(23, 0)), 600);
        assert_eq!(until_tomorrow(at(9, 0)), 24 * 60);
    }

    #[test]
    fn the_relaunch_forgets_the_session_in_the_environment() {
        let command = relaunch_command("app".into());
        let removed: Vec<_> = command
            .get_envs()
            .filter(|(_, v)| v.is_none())
            .filter_map(|(k, _)| k.to_str())
            .collect();
        for name in ["SLACK_XOXC", "SLACK_XOXD", "SLACK_USER_TOKEN"] {
            assert!(removed.contains(&name), "{name}");
        }
    }
}
