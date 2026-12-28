//! "Brouillons et envoyés": the main-stage view, and the band above the
//! composer of a conversation with scheduled messages.
use crate::app::SlackApp;
use crate::components::{avatar_badge, icon_btn, mono_icon, user_avatar};
use crate::composer::schedule_times;
use crate::text_input::{SlackTextInput, TextInputEvent};
use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone, Timelike};
use fast_slack_core::{
    Action, ChannelKind, OutboxAction, OutboxDraft, OutboxUpdate, SentMessage, SlackChannel,
};
use gpui::{
    AnyElement, Context, Entity, Focusable, FontWeight, SharedString, Window, div, img, prelude::*,
    px, rgb, rgba,
};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutboxTab {
    Drafts,
    Scheduled,
    Sent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowMenu {
    Reschedule,
    More,
    ConfirmDelete,
}

pub struct Outbox {
    pub open: bool,
    tab: OutboxTab,
    pub(crate) drafts: Vec<OutboxDraft>,
    loaded: bool,
    load_failed: bool,
    sent: Vec<SentMessage>,
    sent_page: u32,
    sent_more: bool,
    sent_loading: bool,
    /// The scheduled message whose text is being edited.
    editing: Option<String>,
    pub(crate) menu: Option<(String, RowMenu)>,
    /// Actions on their way, to avoid doing one twice.
    busy: HashSet<String>,
    /// Sent (or possibly sent) but still scheduled: never send by hand again.
    maybe_sent: HashSet<String>,
    pub input: Entity<SlackTextInput>,
}

impl Outbox {
    pub fn new(cx: &mut Context<SlackApp>) -> Self {
        let input = cx.new(|cx| SlackTextInput::new("Message", true, cx));
        cx.subscribe(&input, |this: &mut SlackApp, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Submitted(text) => this.save_scheduled_edit(text.clone(), cx),
                TextInputEvent::Escape => this.outbox.editing = None,
                TextInputEvent::Changed(_) => {}
            }
            cx.notify();
        })
        .detach();
        Self {
            open: false,
            tab: OutboxTab::Drafts,
            drafts: Vec::new(),
            loaded: false,
            load_failed: false,
            sent: Vec::new(),
            sent_page: 0,
            sent_more: false,
            sent_loading: false,
            editing: None,
            menu: None,
            busy: HashSet::new(),
            maybe_sent: HashSet::new(),
            input,
        }
    }

    pub fn apply(&mut self, update: OutboxUpdate) {
        match update {
            OutboxUpdate::Drafts(drafts) => {
                self.drafts = drafts;
                self.loaded = true;
                self.load_failed = false;
                let drafts = &self.drafts;
                let listed = |id: &String| drafts.iter().any(|d| &d.id == id);
                self.editing = self.editing.take().filter(listed);
                self.menu = self.menu.take().filter(|(id, _)| listed(id));
            }
            OutboxUpdate::LoadFailed => self.load_failed = true,
            OutboxUpdate::Done { id, ok, maybe_sent } => {
                self.busy.remove(&id);
                // After a failure the editor stays, with what was typed.
                if ok && self.editing.as_ref() == Some(&id) {
                    self.editing = None;
                }
                if maybe_sent {
                    self.maybe_sent.insert(id);
                }
            }
            OutboxUpdate::Sent { page, messages, more } => {
                if page == 1 {
                    self.sent.clear();
                }
                // A new message shifts the pages: skip what is already there.
                for m in messages {
                    if !self.sent.iter().any(|s| s.channel_id == m.channel_id && s.ts == m.ts) {
                        self.sent.push(m);
                    }
                }
                self.sent_page = page;
                self.sent_more = more;
                self.sent_loading = false;
            }
            OutboxUpdate::SentFailed => self.sent_loading = false,
        }
    }

    /// Scheduled messages, soonest first.
    fn scheduled(&self) -> Vec<&OutboxDraft> {
        let mut out: Vec<_> = self.drafts.iter().filter(|d| d.scheduled.is_some()).collect();
        out.sort_by_key(|d| d.scheduled);
        out
    }
}

const DAYS: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
const MONTHS: [&str; 12] = [
    "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre",
    "octobre", "novembre", "décembre",
];

/// "16 h 13"
fn clock(t: &impl Timelike) -> String {
    format!("{} h {:02}", t.hour(), t.minute())
}

/// "lundi 21 décembre", with the year when it is not this one.
fn long_date(day: NaiveDate, today: NaiveDate) -> String {
    let number = match day.day() {
        1 => "1er".to_string(),
        n => n.to_string(),
    };
    let mut out = format!(
        "{} {number} {}",
        DAYS[day.weekday().num_days_from_monday() as usize],
        MONTHS[day.month0() as usize]
    );
    if day.year() != today.year() {
        out.push_str(&format!(" {}", day.year()));
    }
    out
}

/// "aujourd'hui à 1 h 35", "demain à 9 h 00", "lundi 28 décembre à 9 h 00".
fn when<Tz: TimeZone>(at: &DateTime<Tz>, today: NaiveDate) -> String {
    let at = at.naive_local();
    let day = match (at.date() - today).num_days() {
        0 => "aujourd'hui".to_string(),
        1 => "demain".to_string(),
        _ => long_date(at.date(), today),
    };
    format!("{day} à {}", clock(&at))
}

/// The bold header of a day of sent messages.
fn day_header(day: NaiveDate, today: NaiveDate) -> String {
    match (today - day).num_days() {
        0 => "Aujourd'hui".into(),
        1 => "Hier".into(),
        _ => {
            let date = long_date(day, today);
            let mut chars = date.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    }
}

fn band_text(count: usize, first: &DateTime<Local>, today: NaiveDate) -> String {
    if count > 1 {
        return format!("{count} messages programmés.");
    }
    let at = when(first, today);
    // "aujourd'hui" and "demain" take no article.
    let article = if (first.date_naive() - today).num_days() > 1 { "le " } else { "" };
    format!("Votre message sera envoyé {article}{at}.")
}

fn local(secs: i64) -> Option<DateTime<Local>> {
    Local.timestamp_opt(secs, 0).single()
}

fn ts_time(ts: &str) -> Option<DateTime<Local>> {
    local(ts.split('.').next()?.parse().ok()?)
}

impl SlackApp {
    pub fn open_outbox(&mut self, tab: OutboxTab, cx: &mut Context<Self>) {
        self.close_stages();
        self.leave_full_views();
        self.outbox.open = true;
        self.outbox.menu = None;
        // An edit on its way keeps its text, in case it fails.
        if !self.outbox.editing.as_ref().is_some_and(|id| self.outbox.busy.contains(id)) {
            self.outbox.editing = None;
        }
        self.outbox.load_failed = false;
        self.schedule_menu_open = false;
        self.act(Action::Outbox(OutboxAction::Load));
        self.show_outbox_tab(tab, cx);
    }

    fn show_outbox_tab(&mut self, tab: OutboxTab, cx: &mut Context<Self>) {
        self.outbox.tab = tab;
        if tab == OutboxTab::Sent {
            self.load_sent(1);
        }
        cx.notify();
    }

    fn load_sent(&mut self, page: u32) {
        self.outbox.sent_loading = true;
        self.act(Action::Outbox(OutboxAction::Sent { page }));
    }

    /// Sends an action on one draft, unless one is already on its way.
    pub fn reschedule(&mut self, id: &str, post_at: i64, cx: &mut Context<Self>) {
        let action = OutboxAction::Reschedule { id: id.to_string(), post_at };
        self.outbox_act(id, action, cx);
    }

    fn outbox_act(&mut self, id: &str, action: OutboxAction, cx: &mut Context<Self>) {
        self.draft_changed(id, "", cx);
        self.outbox.menu = None;
        if self.outbox.busy.insert(id.to_string()) {
            self.act(Action::Outbox(action));
        }
        cx.notify();
    }

    fn save_scheduled_edit(&mut self, text: String, cx: &mut Context<Self>) {
        let text = text.trim().to_string();
        if !text.is_empty()
            && let Some(id) = self.outbox.editing.clone()
            && self.outbox.busy.insert(id.clone())
        {
            self.draft_changed(&id, text.trim(), cx);
            self.act(Action::Outbox(OutboxAction::Edit { id, text }));
        }
    }

    fn start_scheduled_edit(
        &mut self,
        id: String,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.outbox.menu = None;
        // The one input is still holding an edit on its way.
        if self.outbox.editing.as_ref().is_some_and(|id| self.outbox.busy.contains(id)) {
            return;
        }
        self.outbox.editing = Some(id);
        self.outbox.input.update(cx, |input, cx| {
            input.clear(cx);
            input.insert_str(text, cx);
        });
        let focus = self.outbox.input.read(cx).focus_handle(cx);
        window.focus(&focus);
        cx.notify();
    }

    /// The band above the composer of a conversation with scheduled messages.
    pub fn scheduled_band(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.theme;
        let now = Local::now();
        let here: Vec<i64> = self
            .outbox
            .scheduled()
            .into_iter()
            .filter(|d| d.channel_id.as_deref() == Some(self.active_channel_id.as_str()))
            .filter_map(|d| d.scheduled)
            .filter(|at| *at > now.timestamp())
            .collect();
        let first = local(*here.first()?)?;
        Some(
            div()
                .mx_5()
                .mb_1()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1p5()
                .text_size(px(13.0))
                .text_color(t.text_muted)
                .child(mono_icon("icons/clock.svg", 14.0, t.text_muted))
                .child(band_text(here.len(), &first, now.date_naive()))
                .child(
                    div()
                        .id("scheduled-band-link")
                        .cursor_pointer()
                        .text_color(t.link_blue)
                        .hover(|s| s.underline())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_outbox(OutboxTab::Scheduled, cx)
                        }))
                        .child("Consulter tous les messages programmés"),
                )
                .into_any_element(),
        )
    }

    pub fn render_outbox(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let scheduled = self.outbox.scheduled().len();
        let tabs = [
            (OutboxTab::Drafts, "Brouillons".to_string()),
            (
                OutboxTab::Scheduled,
                if scheduled > 0 {
                    format!("Programmé {scheduled}")
                } else {
                    "Programmé".into()
                },
            ),
            (OutboxTab::Sent, "Envoyé".to_string()),
        ];
        let body = match self.outbox.tab {
            OutboxTab::Drafts => self.draft_rows(cx),
            OutboxTab::Scheduled => self.scheduled_rows(cx),
            OutboxTab::Sent => self.sent_rows(cx),
        };

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(t.canvas_bg)
            .flex()
            .flex_col()
            .child(
                div()
                    .px_5()
                    .pt_3()
                    .pb_2()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text_primary)
                    .child("Brouillons et envoyés"),
            )
            .child(
                div()
                    .px_5()
                    .flex()
                    .gap_4()
                    .border_b_1()
                    .border_color(t.border)
                    .children(tabs.into_iter().enumerate().map(|(i, (tab, label))| {
                        let active = self.outbox.tab == tab;
                        div()
                            .id(("outbox-tab", i))
                            .pb_1p5()
                            .border_b_2()
                            .border_color(if active {
                                t.text_primary
                            } else {
                                rgba(0x00000000).into()
                            })
                            .cursor_pointer()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if active { t.text_primary } else { t.text_muted })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.show_outbox_tab(tab, cx)
                            }))
                            .child(label)
                    })),
            )
            // The message stage, which shows errors otherwise, is hidden.
            .when_some(self.status_error.clone(), |d, err| {
                d.child(
                    div()
                        .id("outbox-error")
                        .px_5()
                        .py_1p5()
                        .bg(rgba(0xCD255333))
                        .text_size(px(12.0))
                        .text_color(t.text_primary)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.status_error = None;
                            cx.notify();
                        }))
                        .child(format!("{err}  ✕")),
                )
            })
            .child(
                div()
                    .id("outbox-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_5()
                    .py_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(body),
            )
    }

    fn outbox_note(&self, text: &'static str) -> AnyElement {
        div()
            .text_size(px(13.0))
            .text_color(self.theme.text_muted)
            .child(text)
            .into_any_element()
    }

    /// What an empty list says.
    fn empty_list(&self, none: &'static str) -> &'static str {
        if self.outbox.load_failed {
            "Liste indisponible"
        } else if self.outbox.loaded {
            none
        } else {
            "Chargement…"
        }
    }

    /// Puts names on the `<#C…>` of a preview.
    fn name_channels(&self, preview: &str) -> String {
        self.channels
            .iter()
            .fold(preview.to_string(), |text, c| {
                text.replace(&format!("<#{}>", c.id), &format!("#{}", c.name))
            })
    }

    fn channel_of(&self, id: &str) -> Option<&SlackChannel> {
        self.channels.iter().find(|c| c.id == id)
    }

    /// (user id of a one-to-one peer, conversation name).
    fn conversation_name(
        &self,
        id: &str,
        search_name: &str,
        is_im: bool,
    ) -> (Option<String>, String) {
        let user_name = |id: &str| self.users.get(id).map(|u| u.name.clone());
        match self.channel_of(id) {
            Some(c) if c.kind == ChannelKind::Dm => {
                let peer = (c.member_ids.len() <= 2).then(|| {
                    c.dm_peer_id(&self.current_user_id)
                        .unwrap_or(&self.current_user_id)
                        .to_string()
                });
                (peer, c.name.clone())
            }
            Some(c) => (None, format!("#{}", c.name)),
            None if is_im => (
                Some(search_name.to_string()),
                user_name(search_name).unwrap_or_else(|| "Message direct".into()),
            ),
            None if !search_name.is_empty() => (None, format!("#{search_name}")),
            None => (None, "Nouveau message".into()),
        }
    }

    /// The peer's photo, else a grey square: # or lock for channels.
    fn conversation_avatar(&self, id: &str, peer: Option<&str>, private: bool) -> AnyElement {
        let t = self.theme;
        if let Some(peer) = peer {
            let (initials, color) = self.users.get(peer).map_or_else(
                || ("?".to_string(), 0x1264A3),
                |u| (u.initials.clone(), u.avatar_color),
            );
            return user_avatar(peer, initials, color, 36.0, 8.0, 13.0)
                .flex_none()
                .into_any_element();
        }
        let kind = self.channel_of(id).map(|c| c.kind);
        // A group conversation.
        if kind == Some(ChannelKind::Dm) {
            return avatar_badge("…", 0x616061, 36.0, 8.0, 15.0)
                .flex_none()
                .into_any_element();
        }
        let icon = if kind.map_or(private, |k| k == ChannelKind::Private) {
            "icons/lock.svg"
        } else {
            "icons/hash.svg"
        };
        div()
            .flex_none()
            .size(px(36.0))
            .rounded(px(8.0))
            .bg(t.surface_hover)
            .flex()
            .items_center()
            .justify_center()
            .child(mono_icon(icon, 18.0, t.text_muted))
            .into_any_element()
    }

    /// Title over a one-line preview, truncated.
    fn outbox_text(&self, title: String, preview: &str) -> gpui::Div {
        let t = self.theme;
        let parts = crate::markdown::split_custom_emojis(preview);
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .truncate()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text_primary)
                    .child(title),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_size(px(13.0))
                    .text_color(t.text_muted)
                    .children(parts.into_iter().map(|part| match part {
                        Ok(path) => img(path).size(px(16.0)).flex_none().into_any_element(),
                        Err(text) => div()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(text))
                            .into_any_element(),
                    })),
            )
    }

    fn outbox_avatar_and_text(&self, d: &OutboxDraft) -> (AnyElement, gpui::Div) {
        let channel = d.channel_id.as_deref().unwrap_or("");
        let (peer, name) = self.conversation_name(channel, "", false);
        let title = if d.thread_ts.is_some() {
            format!("Fil de discussion dans {name}")
        } else {
            name
        };
        (
            self.conversation_avatar(channel, peer.as_deref(), false),
            self.outbox_text(title, &self.name_channels(&d.preview)),
        )
    }

    fn draft_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.theme;
        let drafts: Vec<_> = self
            .outbox
            .drafts
            .iter()
            .filter(|d| d.scheduled.is_none())
            .collect();
        if drafts.is_empty() {
            return vec![self.outbox_note(self.empty_list("Aucun brouillon"))];
        }
        drafts
            .into_iter()
            .enumerate()
            .map(|(i, d)| {
                let (avatar, text) = self.outbox_avatar_and_text(d);
                let channel = d.channel_id.clone();
                div()
                    .id(("draft-row", i))
                    .flex_none()
                    .p_3()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .hover(|s| s.bg(t.row_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(id) = &channel {
                            this.open_from_outbox(id, "", false, cx);
                        }
                    }))
                    .child(avatar)
                    .child(text)
                    .into_any_element()
            })
            .collect()
    }

    fn scheduled_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let scheduled = self.outbox.scheduled();
        if scheduled.is_empty() {
            return vec![self.outbox_note(self.empty_list("Aucun message programmé"))];
        }
        scheduled
            .into_iter()
            .enumerate()
            .map(|(i, d)| self.scheduled_row(i, d, cx))
            .collect()
    }

    fn scheduled_row(&self, i: usize, d: &OutboxDraft, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let id = d.id.clone();
        let busy = self.outbox.busy.contains(&id);
        let menu = self
            .outbox
            .menu
            .as_ref()
            .filter(|(open, _)| *open == id)
            .map(|(_, m)| *m);
        let editing = self.outbox.editing.as_deref() == Some(id.as_str());
        let today = Local::now().date_naive();
        let time = d
            .scheduled
            .and_then(local)
            .map(|at| when(&at, today))
            .unwrap_or_default();
        let (avatar, text) = self.outbox_avatar_and_text(d);
        let button = |name: &'static str, icon: &'static str| {
            icon_btn((name, i), icon, 28.0, 15.0, 4.0, t.text_secondary, t.surface_hover)
        };
        // A button that opens a row menu, or closes it on a second click.
        let toggle =
            |element: gpui::Stateful<gpui::Div>, wanted: RowMenu, cx: &mut Context<Self>| {
                let id = id.clone();
                element.on_click(cx.listener(move |this, _, _, cx| {
                    let next = (id.clone(), wanted);
                    this.outbox.menu = (this.outbox.menu.as_ref() != Some(&next)).then_some(next);
                    cx.notify();
                }))
            };

        let edit = d.editable.clone().map(|current| {
            let id = id.clone();
            button("sched-edit", "icons/pencil.svg").on_click(cx.listener(
                move |this, _, window, cx| {
                    this.start_scheduled_edit(id.clone(), &current, window, cx)
                },
            ))
        });
        let can_send =
            !d.has_files && d.channel_id.is_some() && !self.outbox.maybe_sent.contains(&id);
        let send = can_send.then(|| {
            let id = id.clone();
            button("sched-send", "icons/send-draft.svg").on_click(cx.listener(
                move |this, _, _, cx| {
                    let action = OutboxAction::SendNow { id: id.clone() };
                    this.outbox_act(&id, action, cx)
                },
            ))
        });
        let reschedule = toggle(button("sched-clock", "icons/clock.svg"), RowMenu::Reschedule, cx);
        let more = toggle(button("sched-more", "icons/more-vert.svg"), RowMenu::More, cx);

        let actions = div()
            .flex_none()
            .flex()
            .items_center()
            // Kept visible while its menu is open.
            .when(menu.is_none(), |d| {
                d.invisible().group_hover("sched-row", |s| s.visible())
            })
            .children(edit)
            .child(reschedule)
            .children(send)
            .child(more);

        let choice = |name: &'static str, n: usize, label: &'static str| {
            div()
                .id((name, i * 8 + n))
                .px_2()
                .py_1()
                .rounded(px(4.0))
                .border_1()
                .border_color(t.border)
                .cursor_pointer()
                .text_size(px(13.0))
                .text_color(t.text_primary)
                .child(label)
        };
        let line = || {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap_2()
                .text_size(px(13.0))
                .text_color(t.text_muted)
        };
        let below = menu.map(|menu| match menu {
            RowMenu::Reschedule => line()
                .children(
                schedule_times(Local::now())
                    .into_iter()
                    .enumerate()
                    .map(|(n, (label, post_at))| {
                        let id = id.clone();
                        choice("sched-at", n, label)
                            .hover(|s| s.bg(t.surface_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                            let action = OutboxAction::Reschedule { id: id.clone(), post_at };
                            this.outbox_act(&id, action, cx)
                        }))
                    }),
                )
                .child({
                    let id = id.clone();
                    choice("sched-custom", 0, "Heure personnalisée")
                        .hover(|s| s.bg(t.surface_hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_schedule_modal(Some(id.clone()), cx)
                        }))
                }),
            RowMenu::More => line().child(toggle(
                choice("sched-delete", 0, "Supprimer")
                    .text_color(t.mention_red)
                    .hover(|s| s.bg(t.surface_hover)),
                RowMenu::ConfirmDelete,
                cx,
            )),
            RowMenu::ConfirmDelete => {
                let id = id.clone();
                line()
                    .child("Supprimer ce message programmé ?")
                    .child(
                        choice("sched-cancel", 0, "Annuler")
                            .hover(|s| s.bg(t.surface_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.outbox.menu = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        choice("sched-confirm", 0, "Supprimer")
                            .bg(rgb(0xCD2553))
                            .text_color(rgb(0xFFFFFF))
                            .hover(|s| s.bg(rgb(0xB01F47)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let action = OutboxAction::Delete { id: id.clone() };
                                this.outbox_act(&id, action, cx)
                            })),
                    )
            }
        });

        div()
            .group("sched-row")
            .flex_none()
            .p_3()
            .rounded(px(8.0))
            .border_1()
            .border_color(t.border)
            .hover(|s| s.bg(t.row_hover))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(avatar)
                    .child(text)
                    .when(!busy, |d| d.child(actions))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .child(if busy { "En cours…".to_string() } else { time }),
                    ),
            )
            .when(editing, |d| {
                d.child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(t.composer_border_focused)
                        .text_size(px(14.0))
                        .child(self.outbox.input.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .child("Entrée enregistre, Échap annule"),
                )
            })
            .children(below)
            .into_any_element()
    }

    fn sent_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.theme;
        let today = Local::now().date_naive();
        let mut days: Vec<(NaiveDate, Vec<AnyElement>)> = Vec::new();
        for (i, m) in self.outbox.sent.iter().enumerate() {
            let Some(at) = ts_time(&m.ts) else { continue };
            if days.last().is_none_or(|(day, _)| *day != at.date_naive()) {
                days.push((at.date_naive(), Vec::new()));
            }
            let Some((_, rows)) = days.last_mut() else {
                continue;
            };
            let (peer, name) = self.conversation_name(&m.channel_id, &m.channel_name, m.is_im);
            let avatar = self.conversation_avatar(&m.channel_id, peer.as_deref(), m.private);
            let title = if m.in_thread {
                format!("Fil de discussion dans {name}")
            } else {
                name
            };
            let (channel, search_name, is_im) =
                (m.channel_id.clone(), m.channel_name.clone(), m.is_im);
            let separated = !rows.is_empty();
            rows.push(
                div()
                    .id(("sent-row", i))
                    .p_3()
                    .when(separated, |d| d.border_t_1().border_color(t.border))
                    .flex()
                    .items_center()
                    .gap_3()
                    .cursor_pointer()
                    .hover(|s| s.bg(t.row_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_from_outbox(&channel, &search_name, is_im, cx)
                    }))
                    .child(avatar)
                    .child(self.outbox_text(title, &m.preview))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .child(clock(&at)),
                    )
                    .into_any_element(),
            );
        }
        let mut out: Vec<AnyElement> = Vec::new();
        for (day, rows) in days {
            out.push(
                div()
                    .flex_none()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text_primary)
                    .child(day_header(day, today))
                    .into_any_element(),
            );
            out.push(
                div()
                    .flex_none()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(t.border)
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .children(rows)
                    .into_any_element(),
            );
        }
        if self.outbox.sent_loading {
            out.push(self.outbox_note("Chargement…"));
        } else if self.outbox.sent_more {
            out.push(
                div()
                    .id("sent-more")
                    .flex_none()
                    .py_2()
                    .flex()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(px(13.0))
                    .text_color(t.link_blue)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.load_sent(this.outbox.sent_page + 1);
                        cx.notify();
                    }))
                    .child("Afficher plus")
                    .into_any_element(),
            );
        } else if out.is_empty() {
            out.push(self.outbox_note("Aucun message envoyé"));
        }
        out
    }

    fn open_from_outbox(
        &mut self,
        channel_id: &str,
        search_name: &str,
        is_im: bool,
        cx: &mut Context<Self>,
    ) {
        if self.channel_of(channel_id).is_some() {
            self.select_channel(channel_id.to_string(), cx);
        } else if is_im && !search_name.is_empty() {
            // A closed DM: reopening it selects it.
            self.outbox.open = false;
            self.act(Action::OpenDm {
                user_id: search_name.to_string(),
            });
        } else {
            self.status_error = Some("Conversation absente de ta liste".into());
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDateTime, Utc};

    fn at(s: &str) -> DateTime<Utc> {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap().and_utc()
    }

    #[test]
    fn times_and_days_are_written_in_french() {
        let today = at("2026-12-24 00:00").date_naive();
        assert_eq!(when(&at("2026-12-24 01:35"), today), "aujourd'hui à 1 h 35");
        assert_eq!(when(&at("2026-12-25 09:00"), today), "demain à 9 h 00");
        assert_eq!(when(&at("2026-12-28 09:00"), today), "lundi 28 décembre à 9 h 00");
        assert_eq!(when(&at("2027-01-01 16:13"), today), "vendredi 1er janvier 2027 à 16 h 13");
        assert_eq!(day_header(today, today), "Aujourd'hui");
        assert_eq!(day_header(at("2026-12-21 00:00").date_naive(), today), "Lundi 21 décembre");
    }
}
