//! "Listes de tâches": the messages saved for later, and the jump from one of
//! them to its conversation.
use crate::app::{NavTab, SlackApp};
use crate::components::{mono_icon, user_avatar};
use crate::markdown::render_markdown_body;
use chrono::{Datelike, TimeZone};
use fast_slack_core::saved::{SavedAction, SavedEntry, SavedKey, SavedList, SavedUpdate};
use fast_slack_core::{
    Action, AudioClip, ChannelKind, FileAttachment, SlackChannel, SlackMessage, plain_text,
};
use gpui::{
    AnyElement, Context, FontWeight, SharedString, Stateful, deferred, div, prelude::*, px, rgb,
};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Direct,
    Channels,
}

impl Filter {
    const ALL: [(Filter, &'static str); 3] = [
        (Filter::All, "Tous les éléments"),
        (Filter::Direct, "Messages directs"),
        (Filter::Channels, "Canaux"),
    ];
}

#[derive(Default)]
pub struct ListsState {
    /// `None` until Slack has answered once.
    entries: Option<Vec<SavedEntry>>,
    error: Option<String>,
    /// A change Slack refused.
    failed: Option<String>,
    /// Why the completed items are missing.
    completed_error: Option<String>,
    /// The messages themselves: `Ok(None)` is gone, `Err` could not be asked.
    bodies: HashMap<SavedKey, Result<Option<SlackMessage>, String>>,
    requested: HashSet<SavedKey>,
    seq: u64,
    active_closed: bool,
    /// Folded at first, so its messages are not all fetched.
    done_open: bool,
    filter: Filter,
    filter_open: bool,
    oldest_first: bool,
    /// The conversation shows the messages around this time, not the latest.
    pub anchor: Option<SavedKey>,
    /// Message to scroll to once it is in the history.
    scroll_to: Option<SavedKey>,
    /// Anchor the next `select_channel` must open at.
    next: Option<SavedKey>,
}

impl ListsState {
    /// Leaves any jump behind, and returns where `channel_id` must open if a
    /// jump to it is starting.
    pub fn take_jump(&mut self, channel_id: &str) -> Option<String> {
        self.clear_jump();
        let (channel, ts) = self.next.take().filter(|(c, _)| c == channel_id)?;
        self.anchor = Some((channel, ts.clone()));
        self.scroll_to = self.anchor.clone();
        Some(ts)
    }

    pub fn is_anchored(&self, channel_id: &str) -> bool {
        self.anchor.as_ref().is_some_and(|(c, _)| c == channel_id)
    }

    pub fn clear_jump(&mut self) {
        self.anchor = None;
        self.scroll_to = None;
    }
}

const MONTHS: [&str; 12] = [
    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
    "déc.",
];

/// "9 avr. 2026".
fn french_date(date: impl Datelike) -> String {
    let month = MONTHS[date.month0() as usize];
    format!("{} {month} {}", date.day(), date.year())
}

fn date_of(ts: &str) -> String {
    ts.split('.')
        .next()
        .and_then(|s| s.parse().ok())
        .and_then(|secs| chrono::Local.timestamp_opt(secs, 0).single())
        .map_or_else(String::new, french_date)
}

/// What a row shows of a message: its words, or the files' names without any.
fn preview(text: &str) -> String {
    let words: Vec<&str> = text
        .lines()
        .filter(|l| {
            !l.trim().is_empty()
                && FileAttachment::from_line(l).is_none()
                && AudioClip::from_line(l).is_none()
        })
        .collect();
    if words.is_empty() {
        plain_text(text)
    } else {
        words.join("\n")
    }
}

/// The message itself, or the last one before it if it is not there.
fn nearest<'a>(messages: &'a [SlackMessage], ts: &str) -> Option<&'a str> {
    let time = |t: &str| t.parse::<f64>().unwrap_or(0.0);
    messages
        .iter()
        .rev()
        .find(|m| time(&m.id) <= time(ts))
        .or_else(|| messages.first())
        .map(|m| m.id.as_str())
}

/// Position of a message among the children of the feed: the introduction,
/// then each message, preceded by a divider when the day changes.
fn feed_index(messages: &[SlackMessage], ts: &str) -> Option<usize> {
    let mut index = 0;
    let mut day = "";
    for message in messages {
        if message.date_label != day {
            day = &message.date_label;
            index += 1;
        }
        index += 1;
        if message.id == ts {
            return Some(index);
        }
    }
    None
}

/// Entries of one group, filtered and sorted.
fn group<'a>(
    entries: &'a [SavedEntry],
    done: bool,
    filter: Filter,
    oldest_first: bool,
    is_direct: impl Fn(&str) -> bool,
) -> Vec<&'a SavedEntry> {
    let mut found: Vec<&SavedEntry> = entries
        .iter()
        .filter(|e| e.done == done)
        .filter(|e| match filter {
            Filter::All => true,
            Filter::Direct => is_direct(&e.key.0),
            Filter::Channels => !is_direct(&e.key.0),
        })
        .collect();
    found.sort_by(|a, b| (a.saved_at, &a.key.1).cmp(&(b.saved_at, &b.key.1)));
    if !oldest_first {
        found.reverse();
    }
    found
}

impl SlackApp {
    /// The view was opened: ask again, keeping what is known on screen.
    pub fn load_saved(&mut self) {
        self.lists.seq += 1;
        self.lists.error = None;
        self.lists.failed = None;
        self.lists.filter_open = false;
        // Only what failed or never arrived is asked again.
        self.lists.bodies.retain(|_, body| body.is_ok());
        let loaded = &self.lists.bodies;
        self.lists.requested.retain(|key| loaded.contains_key(key));
        let seq = self.lists.seq;
        self.act(Action::Saved(SavedAction::List { seq }));
    }

    pub fn saved_update(&mut self, update: SavedUpdate, cx: &mut Context<Self>) {
        match update {
            SavedUpdate::List { seq, result } if seq == self.lists.seq => match result {
                Ok(SavedList {
                    entries,
                    completed_error,
                }) => {
                    self.lists.entries = Some(entries);
                    self.lists.completed_error = completed_error;
                    self.lists.error = None;
                    self.load_saved_bodies();
                }
                Err(e) => self.lists.error = Some(e),
            },
            SavedUpdate::List { .. } => {}
            SavedUpdate::Bodies(found) => self.lists.bodies.extend(found),
            SavedUpdate::Failed(e) => self.lists.failed = Some(e),
            SavedUpdate::Around { key, messages } => self.show_around(key, messages, cx),
        }
    }

    /// Asks for the messages of the open groups not yet asked for.
    fn load_saved_bodies(&mut self) {
        let state = &self.lists;
        let keys: Vec<SavedKey> = state
            .entries
            .iter()
            .flatten()
            .filter(|e| if e.done { state.done_open } else { !state.active_closed })
            .filter(|e| !state.requested.contains(&e.key))
            .map(|e| e.key.clone())
            .collect();
        if keys.is_empty() {
            return;
        }
        self.lists.requested.extend(keys.iter().cloned());
        self.act(Action::Saved(SavedAction::Bodies { keys }));
    }

    fn change_saved(&mut self, key: SavedKey, done: Option<bool>) {
        self.lists.seq += 1;
        self.lists.failed = None;
        let seq = self.lists.seq;
        self.act(Action::Saved(match done {
            Some(done) => SavedAction::Mark { key, done, seq },
            None => SavedAction::Remove { key, seq },
        }));
    }

    pub(crate) fn channel(&self, id: &str) -> Option<&SlackChannel> {
        self.channels.iter().find(|c| c.id == id)
    }

    /// Opens a conversation at one of its messages, or at the thread it is in.
    pub fn jump_to(
        &mut self,
        channel_id: String,
        ts: String,
        parent: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let at = parent.clone().unwrap_or(ts);
        self.lists.next = Some((channel_id.clone(), at));
        self.active_nav = NavTab::Home;
        self.select_channel(channel_id, cx);
        if let Some(parent) = parent {
            self.open_thread(parent, cx);
        }
    }

    /// Opens the conversation at a saved message.
    fn open_saved(&mut self, key: SavedKey, cx: &mut Context<Self>) {
        let (channel_id, ts) = key.clone();
        // A conversation left or closed cannot be shown here.
        if self.channel(&channel_id).is_none() {
            let domain = &self.active_workspace().domain;
            let host = if domain.contains('.') {
                domain.clone()
            } else {
                format!("{domain}.slack.com")
            };
            let ts = ts.replace('.', "");
            cx.open_url(&format!("https://{host}/archives/{channel_id}/p{ts}"));
            return;
        }
        let parent = self.body_of(&key).and_then(|m| m.parent_id.clone());
        let at = parent.clone().unwrap_or(ts);
        self.lists.next = Some((channel_id.clone(), at.clone()));
        self.active_nav = NavTab::Home;
        self.select_channel(channel_id, cx);
        if let Some(parent) = parent {
            self.open_thread(parent, cx);
        }
    }

    fn body_of(&self, key: &SavedKey) -> Option<&SlackMessage> {
        self.lists.bodies.get(key)?.as_ref().ok()?.as_ref()
    }

    /// Shows the window of a jump, and scrolls to its message the first time.
    fn show_around(&mut self, key: SavedKey, messages: Vec<SlackMessage>, cx: &mut Context<Self>) {
        // Left since: the answer is for nothing.
        if self.lists.anchor.as_ref() != Some(&key) {
            return;
        }
        let Some(channel) = self.channels.iter_mut().find(|c| c.id == key.0) else {
            return;
        };
        channel.messages = messages;
        if self.lists.scroll_to.as_ref() != Some(&key) {
            return;
        }
        let Some(index) = nearest(&channel.messages, &key.1)
            .and_then(|id| feed_index(&channel.messages, id))
        else {
            return;
        };
        self.lists.scroll_to = None;
        // The new rows must be laid out before one can be scrolled to.
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(80))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.feed_scroll.scroll_to_top_of_item(index);
                cx.notify();
            });
        })
        .detach();
    }

    /// Forgets a window back in time, so it is never taken for the latest
    /// messages (and marked as read up to there).
    pub fn drop_window(&mut self) {
        let Some((channel_id, _)) = &self.lists.anchor else {
            return;
        };
        if let Some(channel) = self.channels.iter_mut().find(|c| c.id == *channel_id) {
            channel.messages.clear();
        }
    }

    /// Back to the latest messages, before writing or on request.
    pub fn leave_anchor(&mut self, cx: &mut Context<Self>) {
        if self.lists.anchor.is_some() {
            self.select_channel(self.active_channel_id.clone(), cx);
        }
    }

    pub fn anchor_bar(&self, cx: &mut Context<Self>) -> Option<Stateful<gpui::Div>> {
        self.lists.anchor.as_ref()?;
        let t = self.theme;
        Some(
            div()
                .id("anchor-bar")
                .px_5()
                .py_1p5()
                .flex()
                .justify_between()
                .bg(t.surface_bg)
                .border_b_1()
                .border_color(t.border_subtle)
                .text_size(px(12.0))
                .text_color(t.text_secondary)
                .cursor_pointer()
                .child("Vous consultez des messages plus anciens")
                .child(
                    div()
                        .text_color(t.link_blue)
                        .child("Revenir aux messages récents ↓"),
                )
                .on_click(cx.listener(|this, _, _, cx| this.leave_anchor(cx))),
        )
    }

    pub fn render_lists_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let state = &self.lists;
        let filter_label = match state.filter {
            Filter::All => "Filtrer",
            Filter::Direct => "Messages directs",
            Filter::Channels => "Canaux",
        };
        let toolbar = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .relative()
                    .child(
                        self.lists_button("saved-filter")
                            .child(filter_label)
                            .child(mono_icon("icons/chevron-down.svg", 12.0, t.text_muted))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.lists.filter_open = !this.lists.filter_open;
                                cx.notify();
                            })),
                    )
                    .when(state.filter_open, |d| d.child(deferred(self.filter_menu(cx)))),
            )
            .child(
                self.lists_button("saved-sort")
                    .child(mono_icon("icons/filter.svg", 14.0, t.text_muted))
                    .child(if state.oldest_first {
                        "Plus anciens d'abord"
                    } else {
                        "Plus récents d'abord"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.lists.oldest_first = !this.lists.oldest_first;
                        cx.notify();
                    })),
            );
        let header = div()
            .px_5()
            .pt_4()
            .pb_3()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(20.0))
                            .font_weight(FontWeight::BOLD)
                            .child("Listes de tâches"),
                    )
                    .child(
                        self.lists_button("saved-add-list")
                            .child("Ajouter une liste de tâches ↗")
                            .on_click(
                                cx.listener(|this, _, _, cx| this.open_workspace_page(cx)),
                            ),
                    ),
            )
            .child(toolbar);
        let notice = |text: String| {
            div()
                .px_5()
                .py_1p5()
                .text_size(px(13.0))
                .text_color(rgb(0xE01E5A))
                .child(text)
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        match &state.entries {
            Some(entries) => {
                for (done, label, closed) in [
                    (false, "En cours", state.active_closed),
                    (true, "Terminé", !state.done_open),
                ] {
                    let found = group(entries, done, state.filter, state.oldest_first, |id| {
                        self.channel(id).map_or(id.starts_with('D'), |c| c.kind == ChannelKind::Dm)
                    });
                    // No count rather than a false one.
                    let count = (!done || state.completed_error.is_none()).then_some(found.len());
                    rows.push(self.group_header(done, label, count, closed, cx));
                    if !closed {
                        rows.extend(found.into_iter().map(|e| self.saved_row(e, cx)));
                    }
                }
            }
            None if state.error.is_none() => rows.push(
                div()
                    .px_5()
                    .py_3()
                    .text_color(t.text_muted)
                    .child("Chargement…")
                    .into_any_element(),
            ),
            None => {}
        }
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(t.canvas_bg)
            .text_color(t.text_primary)
            .child(header)
            .children(state.error.clone().map(&notice))
            .children(state.failed.clone().map(&notice))
            .children(
                state
                    .completed_error
                    .as_ref()
                    .map(|e| notice(format!("Éléments terminés indisponibles : {e}"))),
            )
            .child(
                div()
                    .id("saved-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            )
    }

    fn lists_button(&self, id: &'static str) -> Stateful<gpui::Div> {
        let t = self.theme;
        div()
            .id(id)
            .h(px(30.0))
            .px_3()
            .flex()
            .items_center()
            .gap_1p5()
            .rounded(px(6.0))
            .border_1()
            .border_color(t.border)
            .text_size(px(13.0))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .hover(move |s| s.bg(t.surface_hover))
    }

    fn filter_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        div()
            .absolute()
            .top(px(34.0))
            .left_0()
            .w(px(200.0))
            .py_1()
            .rounded(px(8.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .shadow_lg()
            .occlude()
            .children(Filter::ALL.into_iter().enumerate().map(|(i, (filter, label))| {
                div()
                    .id(("saved-filter-item", i))
                    .px_3()
                    .py_1()
                    .flex()
                    .justify_between()
                    .text_size(px(13.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.surface_hover))
                    .child(label)
                    .when(self.lists.filter == filter, |d| d.child("✓"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.lists.filter = filter;
                        this.lists.filter_open = false;
                        cx.notify();
                    }))
            }))
    }

    fn group_header(
        &self,
        done: bool,
        label: &str,
        count: Option<usize>,
        closed: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let chevron = if closed {
            "icons/chevron-right.svg"
        } else {
            "icons/chevron-down.svg"
        };
        div()
            .id(("saved-group", usize::from(done)))
            .px_5()
            .py_2()
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(t.border_subtle)
            .text_size(px(13.0))
            .font_weight(FontWeight::BOLD)
            .cursor_pointer()
            .child(mono_icon(chevron, 12.0, t.text_muted))
            .child(match count {
                Some(count) => format!("{label} {count}"),
                None => label.to_string(),
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if done {
                    this.lists.done_open = !this.lists.done_open;
                } else {
                    this.lists.active_closed = !this.lists.active_closed;
                }
                this.load_saved_bodies();
                cx.notify();
            }))
            .into_any_element()
    }

    /// "Message direct avec X", or who wrote where.
    fn saved_context(&self, channel_id: &str, message: Option<&SlackMessage>) -> gpui::Div {
        let author = message.map(|m| m.author_name.as_str());
        let line = div().flex().items_center().gap_1();
        let Some(channel) = self.channel(channel_id) else {
            return line.child(match author {
                Some(author) => format!("{author} dans une conversation fermée ou quittée"),
                None => "Conversation fermée ou quittée".into(),
            });
        };
        if channel.kind == ChannelKind::Dm {
            // A group conversation names several people.
            let kind = if channel.member_ids.len() > 2 {
                "Message de groupe"
            } else {
                "Message direct"
            };
            return line.child(format!("{kind} avec {}", channel.name));
        }
        let icon = if channel.kind == ChannelKind::Private {
            "icons/lock.svg"
        } else {
            "icons/hash.svg"
        };
        line.children(author.map(|a| format!("{a} dans")))
            .child(mono_icon(icon, 11.0, self.theme.text_muted))
            .child(channel.name.clone())
    }

    fn saved_row(&self, entry: &SavedEntry, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let key = entry.key.clone();
        let id = format!("saved-{}-{}", key.0, key.1);
        let body = self.lists.bodies.get(&key);
        let message = self.body_of(&key);
        let avatar = match message {
            Some(m) => user_avatar(
                &m.user_id,
                m.author_initials.clone(),
                m.author_color,
                36.0,
                8.0,
                13.0,
            ),
            None => div().size(px(36.0)).rounded(px(8.0)).bg(t.surface_hover),
        };
        let text = match (message, body) {
            (Some(m), _) => preview(&m.text),
            (None, Some(Ok(_))) => "Message introuvable (supprimé ou inaccessible)".into(),
            (None, Some(Err(_))) => "Message non chargé : rouvrez la vue pour réessayer".into(),
            (None, None) => "Chargement…".into(),
        };
        let done = entry.done;
        let action = |suffix: &str, icon: &'static str, label: &'static str| {
            div()
                .id(SharedString::from(format!("{id}-{suffix}")))
                .h(px(28.0))
                .px_2()
                .flex()
                .items_center()
                .gap_1()
                .rounded(px(6.0))
                .text_size(px(12.0))
                .cursor_pointer()
                .hover(move |s| s.bg(t.surface_hover))
                .child(mono_icon(icon, 14.0, t.text_secondary))
                .child(label)
        };
        let mark_key = key.clone();
        let remove_key = key.clone();
        let actions = div()
            .absolute()
            .top(px(8.0))
            .right(px(16.0))
            .p_0p5()
            .flex()
            .rounded(px(8.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .invisible()
            .group_hover("saved-row", |s| s.visible())
            .child(
                action(
                    "mark",
                    if done { "icons/clock.svg" } else { "icons/check.svg" },
                    if done { "Remettre en cours" } else { "Terminer" },
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.change_saved(mark_key.clone(), Some(!done));
                    cx.notify();
                })),
            )
            .child(
                action("remove", "icons/trash.svg", "Retirer").on_click(cx.listener(
                    move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.change_saved(remove_key.clone(), None);
                        cx.notify();
                    },
                )),
            );
        div()
            .id(SharedString::from(id.clone()))
            .group("saved-row")
            .relative()
            .px_5()
            .py_2p5()
            .flex()
            .gap_3()
            .border_b_1()
            .border_color(t.border_subtle)
            .cursor_pointer()
            .hover(move |s| s.bg(t.surface_hover))
            .child(div().flex_none().child(avatar))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    // Two lines at most.
                    .child(
                        div()
                            .max_h(px(44.0))
                            .overflow_hidden()
                            .child(render_markdown_body(&format!("saved:{text}"), &text, t, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_1p5()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .child(self.saved_context(&key.0, message))
                            .child("|")
                            .child(date_of(&key.1)),
                    ),
            )
            .child(actions)
            .on_click(cx.listener(move |this, _, _, cx| this.open_saved(key.clone(), cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: &str, day: &str) -> SlackMessage {
        SlackMessage {
            id: id.into(),
            channel_id: "C1".into(),
            user_id: "U1".into(),
            author_name: "A".into(),
            author_initials: "A".into(),
            author_color: 0,
            text: String::new(),
            timestamp_iso: String::new(),
            display_time: String::new(),
            date_label: day.into(),
            parent_id: None,
            reply_count: 0,
            reactions: Vec::new(),
            pending: false,
            previews: Vec::new(),
            edited: false,
        }
    }

    #[test]
    fn a_message_is_found_among_the_day_dividers() {
        // intro, divider, a, b, divider, c
        let all = [message("a", "lundi"), message("b", "lundi"), message("c", "mardi")];
        assert_eq!(feed_index(&all, "a"), Some(2));
        assert_eq!(feed_index(&all, "c"), Some(5));
        assert_eq!(feed_index(&all, "z"), None);
        // A deleted message: the one before it, or the first.
        let times = [message("2.0", "lundi"), message("4.0", "lundi")];
        assert_eq!(nearest(&times, "4.0"), Some("4.0"));
        assert_eq!(nearest(&times, "3.0"), Some("2.0"));
        assert_eq!(nearest(&times, "1.0"), Some("2.0"));
        assert_eq!(nearest(&[], "1.0"), None);
    }

    #[test]
    fn dates_are_french_and_a_lone_file_shows_its_name() {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 4, 9).unwrap();
        assert_eq!(french_date(day), "9 avr. 2026");
        let file = FileAttachment {
            name: "plan.pdf".into(),
            ..Default::default()
        }
        .to_line();
        assert_eq!(preview(&file), "📎 plan.pdf");
        assert_eq!(preview(&format!("voici\n\n{file}")), "voici");
    }

    #[test]
    fn groups_are_filtered_and_sorted() {
        let entry = |channel: &str, done, saved_at| SavedEntry {
            key: (channel.into(), "1".into()),
            done,
            saved_at,
        };
        let all = [entry("D1", false, 1), entry("C1", false, 2), entry("C2", true, 3)];
        let ids = |filter, oldest| -> Vec<String> {
            group(&all, false, filter, oldest, |id| id.starts_with('D'))
                .iter()
                .map(|e| e.key.0.clone())
                .collect()
        };
        assert_eq!(ids(Filter::All, false), ["C1", "D1"]);
        assert_eq!(ids(Filter::All, true), ["D1", "C1"]);
        assert_eq!(ids(Filter::Direct, false), ["D1"]);
        assert_eq!(ids(Filter::Channels, false), ["C1"]);
    }
}
