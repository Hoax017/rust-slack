//! "Fils de discussion", opened from the top of the sidebar: one block per
//! thread, with its latest replies and a reply box.
use crate::app::{RightPane, SlackApp};
use crate::components::{mono_icon, user_avatar};
use crate::markdown::render_markdown_body;
use crate::text_input::{SlackTextInput, TextInputEvent};
use chrono::{Datelike, NaiveDateTime, Timelike};
use fast_slack_core::{
    Action, BackendCommand, ChannelKind, MessageReaction, ThreadReply, ThreadSummary, ThreadsAction,
    ThreadsUpdate, reaction_emoji,
};
use gpui::{
    AnyElement, Context, Entity, FontWeight, ScrollHandle, SharedString, Window, div, prelude::*, px,
};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

const REFRESH_EVERY: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct ThreadsState {
    /// The view takes the place of the conversation.
    pub open: bool,
    loading: bool,
    loaded: bool,
    /// The next first page replaces the order shown.
    reorder: bool,
    error: Option<String>,
    list: Vec<ThreadSummary>,
    next: Option<String>,
    /// All the following are keyed by [`key`].
    inputs: HashMap<String, Entity<SlackTextInput>>,
    broadcast: HashSet<String>,
    expanded: HashSet<String>,
    expanding: HashSet<String>,
    errors: HashMap<String, String>,
    /// Last reply marked as read.
    marked: HashMap<String, String>,
    scroll: ScrollHandle,
    /// Stops the refresh timer of an earlier opening.
    generation: u64,
}

fn key(channel_id: &str, thread_ts: &str) -> String {
    format!("{channel_id}/{thread_ts}")
}

fn thread_key(t: &ThreadSummary) -> String {
    key(&t.channel_id, &t.root.message.id)
}

fn ts(id: &str) -> f64 {
    id.parse().unwrap_or(f64::MAX)
}

/// Adds `more` to `into`: in time order, the newest copy of each reply.
fn merge_replies(into: &mut Vec<ThreadReply>, more: Vec<ThreadReply>) {
    into.retain(|old| !more.iter().any(|new| new.message.id == old.message.id));
    into.extend(more);
    // Optimistic copies have no time yet: they stay last.
    into.sort_by(|a, b| ts(&a.message.id).total_cmp(&ts(&b.message.id)));
}

/// The list after a page arrives. Without `reorder`, known threads keep their
/// place, so nothing moves under the pointer, and new ones come first.
fn merge_page(
    old: Vec<ThreadSummary>,
    page: Vec<ThreadSummary>,
    older: bool,
    reorder: bool,
    expanded: &HashSet<String>,
) -> Vec<ThreadSummary> {
    let keep = |new: &mut ThreadSummary, was: &ThreadSummary| {
        let pending = was.replies.iter().filter(|r| r.message.pending).cloned();
        if expanded.contains(&thread_key(new)) {
            let mut all = was.replies.clone();
            merge_replies(&mut all, std::mem::take(&mut new.replies));
            new.replies = all;
        } else {
            merge_replies(&mut new.replies, pending.collect());
        }
    };
    let mut fresh = Vec::new();
    let mut shown = old;
    for mut new in page {
        match shown.iter_mut().find(|t| thread_key(t) == thread_key(&new)) {
            Some(was) => {
                keep(&mut new, was);
                if reorder && !older {
                    shown.retain(|t| thread_key(t) != thread_key(&new));
                    fresh.push(new);
                } else {
                    *was = new;
                }
            }
            None => fresh.push(new),
        }
    }
    if older {
        shown.extend(fresh);
        shown
    } else if reorder {
        fresh
    } else {
        fresh.extend(shown);
        fresh
    }
}

/// "Le lundi à 15 h 33", as Slack writes it in French.
fn when(at: NaiveDateTime, now: NaiveDateTime) -> String {
    const DAYS: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
    const MONTHS: [&str; 12] = [
        "janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre",
        "octobre", "novembre", "décembre",
    ];
    let time = format!("{} h {:02}", at.hour(), at.minute());
    let day = match (now.date() - at.date()).num_days() {
        0 => "Aujourd’hui".to_string(),
        1 => "Hier".to_string(),
        2..=6 => format!("Le {}", DAYS[at.weekday().num_days_from_monday() as usize]),
        _ => {
            let date = if at.day() == 1 { "1er".to_string() } else { at.day().to_string() };
            let year = if at.year() == now.year() { String::new() } else { format!(" {}", at.year()) };
            format!("Le {date} {}{year}", MONTHS[at.month0() as usize])
        }
    };
    format!("{day} à {time}")
}

fn when_iso(iso: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(iso).map_or_else(
        |_| String::new(),
        |at| {
            when(
                at.with_timezone(&chrono::Local).naive_local(),
                chrono::Local::now().naive_local(),
            )
        },
    )
}

/// "Ana, Bob et vous", from the names of the others.
fn people(mut names: Vec<String>, unnamed: u32, me: bool) -> String {
    match unnamed {
        0 => {}
        1 => names.push("1 autre".into()),
        n => names.push(format!("{n} autres")),
    }
    if me {
        names.push("vous".into());
    }
    match names.pop() {
        None => String::new(),
        Some(last) if names.is_empty() && last == "vous" => "Vous".into(),
        Some(last) if names.is_empty() => last,
        Some(last) => format!("{} et {last}", names.join(", ")),
    }
}

/// Whether the end of a block, where its latest reply is, can be seen.
fn end_is_visible(bottom: f32, view_top: f32, view_bottom: f32) -> bool {
    // Scrolled to the very end, rounding can put it a hair below.
    bottom > view_top && bottom <= view_bottom + 1.0
}

fn toggle_chip(reactions: &mut Vec<MessageReaction>, kind: &str) {
    if let Some(r) = reactions.iter_mut().find(|r| r.kind == kind) {
        r.count = if r.reacted_by_me { r.count.saturating_sub(1) } else { r.count + 1 };
        r.reacted_by_me = !r.reacted_by_me;
    }
    reactions.retain(|r| r.count > 0);
}

impl SlackApp {
    pub fn open_threads(&mut self, cx: &mut Context<Self>) {
        self.close_stages();
        self.leave_full_views();
        self.threads.open = true;
        self.right_pane = RightPane::None;
        self.threads.reorder = true;
        self.threads.scroll.set_offset(Default::default());
        self.load_threads(None);
        self.threads.generation += 1;
        let generation = self.threads.generation;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(REFRESH_EVERY).await;
                let go_on = this.update(cx, |app, _| {
                    let same = app.threads.open && app.threads.generation == generation;
                    if same {
                        app.load_threads(None);
                    }
                    same
                });
                if !matches!(go_on, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn load_threads(&mut self, before: Option<String>) {
        if self.threads.loading {
            return;
        }
        self.threads.loading = true;
        let known = self.channels.iter().map(|c| c.id.clone()).collect();
        self.backend.send(BackendCommand::Action(Action::Threads(ThreadsAction::Load {
            before,
            known,
        })));
    }

    pub fn recolor_thread_inputs(&self, cx: &mut Context<Self>) {
        let t = self.theme;
        for input in self.threads.inputs.values() {
            input.update(cx, |i, cx| {
                i.set_colors(t.text_primary, t.text_muted, t.link_blue, cx)
            });
        }
    }

    fn thread_mut(&mut self, k: &str) -> Option<&mut ThreadSummary> {
        self.threads.list.iter_mut().find(|t| thread_key(t) == k)
    }

    pub fn apply_threads(&mut self, update: ThreadsUpdate, cx: &mut Context<Self>) {
        match update {
            ThreadsUpdate::Loaded { threads, next, older } => {
                let state = &mut self.threads;
                state.loading = false;
                state.loaded = true;
                state.error = None;
                let reorder = !older && std::mem::take(&mut state.reorder);
                // A refresh of the first page does not rewind the pages.
                if older || reorder || state.list.is_empty() {
                    state.next = next;
                }
                let old = std::mem::take(&mut state.list);
                let count = old.len();
                state.list = merge_page(old, threads, older, reorder, &state.expanded);
                // A page that brings nothing would leave a button that does nothing.
                if older && state.list.len() == count {
                    state.next = None;
                }
                for t in &mut state.list {
                    let seen = state.marked.get(&thread_key(t)).map(|m| ts(m));
                    if t.replies.last().is_some_and(|r| seen.is_some_and(|s| ts(&r.message.id) <= s)) {
                        t.unread = false;
                    }
                }
                let keys: Vec<String> = self.threads.list.iter().map(thread_key).collect();
                for k in keys {
                    self.ensure_thread_input(k, cx);
                }
            }
            ThreadsUpdate::LoadFailed(e) => {
                self.threads.loading = false;
                self.threads.error = Some(e);
            }
            ThreadsUpdate::Expanded { channel_id, thread_ts, replies } => {
                let k = key(&channel_id, &thread_ts);
                self.threads.expanding.remove(&k);
                match replies {
                    Ok(all) => {
                        self.threads.errors.remove(&k);
                        self.threads.expanded.insert(k.clone());
                        if let Some(t) = self.thread_mut(&k) {
                            t.reply_count = all.len() as u32;
                            t.replies.retain(|r| r.message.pending);
                            merge_replies(&mut t.replies, all);
                        }
                    }
                    Err(e) => {
                        self.threads.errors.insert(k, format!("Réponses indisponibles : {e}"));
                    }
                }
            }
            ThreadsUpdate::Replied { channel_id, thread_ts, pending_id, text, result } => {
                let k = key(&channel_id, &thread_ts);
                let mut broadcast = false;
                if let Some(t) = self.thread_mut(&k) {
                    broadcast = t
                        .replies
                        .iter()
                        .any(|r| r.message.id == pending_id && r.broadcast);
                    t.replies.retain(|r| r.message.id != pending_id);
                }
                match result {
                    Ok(reply) => {
                        if let Some(t) = self.thread_mut(&k) {
                            merge_replies(&mut t.replies, vec![*reply]);
                        }
                    }
                    Err(e) => {
                        if let Some(t) = self.thread_mut(&k) {
                            t.reply_count = t.reply_count.saturating_sub(1);
                        }
                        // Give the reply back as it was, unless something else
                        // is being typed: then the message keeps it.
                        let mut lost = format!(" Texte : {text}");
                        if let Some(input) = self.threads.inputs.get(&k)
                            && input.read(cx).value().is_empty()
                        {
                            input.update(cx, |input, cx| input.insert_str(&text, cx));
                            if broadcast {
                                self.threads.broadcast.insert(k.clone());
                            }
                            lost.clear();
                        }
                        self.threads
                            .errors
                            .insert(k, format!("Réponse non envoyée : {e}{lost}"));
                    }
                }
            }
            ThreadsUpdate::MarkFailed { channel_id, thread_ts } => {
                // The next refresh says it is unread, and it is tried again.
                self.threads.marked.remove(&key(&channel_id, &thread_ts));
            }
        }
        cx.notify();
    }

    fn ensure_thread_input(&mut self, k: String, cx: &mut Context<Self>) {
        if self.threads.inputs.contains_key(&k) {
            return;
        }
        let t = self.theme;
        let input =
            cx.new(|cx| SlackTextInput::new("Répondre au fil de discussion…", true, cx));
        input.update(cx, |i, cx| i.set_colors(t.text_primary, t.text_muted, t.link_blue, cx));
        let thread = k.clone();
        cx.subscribe(&input, move |this: &mut Self, _, ev: &TextInputEvent, cx| {
            if let TextInputEvent::Submitted(text) = ev {
                this.reply_in_thread(&thread, text.clone(), cx);
            }
        })
        .detach();
        self.threads.inputs.insert(k, input);
    }

    fn reply_in_thread(&mut self, k: &str, text: String, cx: &mut Context<Self>) {
        let Some(thread) = self.threads.list.iter().find(|t| thread_key(t) == k) else {
            return;
        };
        let channel_id = thread.channel_id.clone();
        let thread_ts = thread.root.message.id.clone();
        let broadcast = self.threads.broadcast.remove(k);
        let message =
            self.make_optimistic_message(&channel_id, &text, Some(thread_ts.clone()));
        let pending_id = message.id.clone();
        if let Some(t) = self.thread_mut(k) {
            t.reply_count += 1;
            t.replies.push(ThreadReply { message, broadcast });
        }
        self.threads.errors.remove(k);
        self.backend.send(BackendCommand::Action(Action::Threads(ThreadsAction::Reply {
            channel_id,
            thread_ts,
            text,
            broadcast,
            pending_id,
        })));
        cx.notify();
    }

    fn react_in_thread(&mut self, k: &str, message_id: &str, kind: &str, cx: &mut Context<Self>) {
        let Some(t) = self.thread_mut(k) else { return };
        let channel_id = t.channel_id.clone();
        let Some(reply) = std::iter::once(&mut t.root)
            .chain(t.replies.iter_mut())
            .find(|r| r.message.id == message_id)
        else {
            return;
        };
        let reacted = reply
            .message
            .reactions
            .iter()
            .any(|r| r.kind == kind && r.reacted_by_me);
        toggle_chip(&mut reply.message.reactions, kind);
        self.backend.send(BackendCommand::ToggleReaction {
            channel_id,
            message_id: message_id.to_string(),
            reaction_type: kind.to_string(),
            currently_reacted: reacted,
        });
        cx.notify();
    }

    /// Marks, as the web client does, the unread threads whose latest reply is
    /// on screen in the focused window. `painted` is what the last frame drew:
    /// each block's thread and latest reply.
    fn mark_visible_threads(
        &mut self,
        painted: &[(String, Option<String>)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.threads.open || !window.is_window_active() || self.quick_switcher_open {
            return;
        }
        let view = self.threads.scroll.bounds();
        let offset: f32 = self.threads.scroll.offset().y.into();
        let (top, bottom): (f32, f32) = (view.top().into(), view.bottom().into());
        let mut marked_any = false;
        for (ix, (k, last)) in painted.iter().enumerate() {
            let Some(t) = self.threads.list.get_mut(ix).filter(|t| thread_key(t) == *k) else {
                continue;
            };
            if !t.unread {
                continue;
            }
            let Some(block) = self.threads.scroll.bounds_for_item(ix) else {
                continue;
            };
            if !end_is_visible(f32::from(block.bottom()) + offset, top, bottom) {
                continue;
            }
            let Some(last) = last.clone() else { continue };
            t.unread = false;
            marked_any = true;
            self.threads.marked.insert(thread_key(t), last.clone());
            self.backend.send(BackendCommand::Action(Action::Threads(ThreadsAction::Mark {
                channel_id: t.channel_id.clone(),
                thread_ts: t.root.message.id.clone(),
                ts: last,
            })));
        }
        if marked_any {
            cx.notify();
        }
    }

    fn thread_channel(&self, t: &ThreadSummary) -> Option<(String, ChannelKind)> {
        self.channels
            .iter()
            .find(|c| c.id == t.channel_id)
            .map(|c| (c.name.clone(), c.kind))
            .or_else(|| t.channel.clone())
    }

    pub fn render_threads_stage(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let state = &self.threads;
        // Positions are only known once this frame is painted.
        let painted: Vec<(String, Option<String>)> = state
            .list
            .iter()
            .map(|t| {
                let last = t.replies.iter().rev().find(|r| !r.message.pending);
                (thread_key(t), last.map(|r| r.message.id.clone()))
            })
            .collect();
        cx.on_next_frame(window, move |this, window, cx| {
            this.mark_visible_threads(&painted, window, cx)
        });
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .flex_none()
                .px_3()
                .py_1()
                .rounded(px(6.0))
                .border_1()
                .border_color(t.border)
                .text_size(px(13.0))
                .text_color(t.text_primary)
                .cursor_pointer()
                .hover(|s| s.bg(t.surface_hover))
                .child(label)
        };
        let note = |text: &str| {
            div()
                .px_5()
                .py_4()
                .text_size(px(14.0))
                .text_color(t.text_muted)
                .child(text.to_string())
        };
        let mut blocks: Vec<AnyElement> = state
            .list
            .iter()
            .map(|thread| self.thread_block(thread, cx))
            .collect();
        if let Some(next) = state.next.clone() {
            blocks.push(
                div()
                    .flex_none()
                    .flex()
                    .justify_center()
                    .py_3()
                    .child(
                        button("threads-more", if state.loading { "Chargement…" } else { "Afficher plus" })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.load_threads(Some(next.clone()));
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            );
        }
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(t.canvas_bg)
            .child(
                div()
                    .flex_none()
                    .px_5()
                    .pt_3()
                    .border_b_1()
                    .border_color(t.border_subtle)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child("Fils de discussion"),
                            )
                            .child(button("threads-refresh", "Actualiser").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.threads.reorder = true;
                                    this.threads.scroll.set_offset(Default::default());
                                    this.load_threads(None);
                                    cx.notify();
                                },
                            ))),
                    )
                    .child(
                        div().flex().child(
                            div()
                                .pb_1p5()
                                .border_b_2()
                                .border_color(t.text_primary)
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text_primary)
                                .child("Tous"),
                        ),
                    ),
            )
            .when_some(state.error.clone(), |d, error| {
                d.child(
                    div()
                        .flex_none()
                        .px_5()
                        .py_2()
                        .flex()
                        .items_center()
                        .gap_3()
                        .text_size(px(13.0))
                        .text_color(t.mention_red)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(format!("Impossible de charger les fils de discussion : {error}")),
                        )
                        .child(button("threads-retry", "Réessayer").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.threads.error = None;
                                this.load_threads(None);
                                cx.notify();
                            },
                        ))),
                )
            })
            .when(state.list.is_empty() && state.error.is_none(), |d| {
                d.child(note(if state.loaded {
                    "Aucun fil de discussion pour le moment."
                } else {
                    "Chargement…"
                }))
            })
            .child(
                div()
                    .id("threads-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&state.scroll)
                    .flex()
                    .flex_col()
                    .children(blocks),
            )
    }

    fn thread_block(&self, thread: &ThreadSummary, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let k = thread_key(thread);
        let channel = self.thread_channel(thread);
        let (name, kind) = channel
            .clone()
            .unwrap_or_else(|| ("Conversation".into(), ChannelKind::Public));
        let direct = kind == ChannelKind::Dm;
        let title = match channel {
            Some((_, ChannelKind::Public)) => format!("#{name}"),
            _ => name.clone(),
        };
        let place = if direct {
            "un message direct".to_string()
        } else {
            title.clone()
        };
        let me = thread.participants.contains(&self.current_user_id);
        let mut unnamed = thread.others;
        let names = thread
            .participants
            .iter()
            .filter(|id| **id != self.current_user_id)
            .filter_map(|id| {
                let user = self.users.get(id);
                unnamed += u32::from(user.is_none());
                user.map(|u| u.name.clone())
            })
            .collect();
        let subtitle = people(names, unnamed, me);
        let open_id = self
            .channels
            .iter()
            .any(|c| c.id == thread.channel_id)
            .then(|| thread.channel_id.clone());
        let hidden = thread.reply_count.saturating_sub(thread.replies.len() as u32);

        let mut card = div()
            .rounded(px(8.0))
            .border_1()
            .border_color(t.border)
            .py_1()
            .flex()
            .flex_col()
            .child(self.thread_row(&k, &thread.root, &place, cx));
        if hidden > 0 {
            let waiting = self.threads.expanding.contains(&k);
            let (channel_id, thread_ts) = (thread.channel_id.clone(), thread.root.message.id.clone());
            let expand_key = k.clone();
            card = card.child(
                div()
                    .id(SharedString::from(format!("thread-expand-{k}")))
                    .px_4()
                    .py_1()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.link_blue)
                    .cursor_pointer()
                    .hover(|s| s.bg(t.row_hover))
                    .child(if waiting {
                        "Chargement…".to_string()
                    } else if hidden == 1 {
                        "1 autre réponse".to_string()
                    } else {
                        format!("{hidden} autres réponses")
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.threads.expanding.insert(expand_key.clone()) {
                            return;
                        }
                        this.backend.send(BackendCommand::Action(Action::Threads(
                            ThreadsAction::Expand {
                                channel_id: channel_id.clone(),
                                thread_ts: thread_ts.clone(),
                            },
                        )));
                        cx.notify();
                    })),
            );
        }
        card = card.children(
            thread
                .replies
                .iter()
                .map(|reply| self.thread_row(&k, reply, &place, cx)),
        );

        let checked = self.threads.broadcast.contains(&k);
        let check_key = k.clone();
        let also = if direct {
            "Envoyer aussi dans ce message direct".to_string()
        } else {
            format!("Envoyer aussi dans {title}")
        };
        card = card.child(
            div()
                .mx_4()
                .my_2()
                .px_3()
                .py_2()
                .rounded(px(8.0))
                .border_1()
                .border_color(t.composer_border)
                .flex()
                .flex_col()
                .gap_2()
                .text_size(px(14.0))
                .children(self.threads.inputs.get(&k).cloned())
                .child(
                    div()
                        .id(SharedString::from(format!("thread-broadcast-{k}")))
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .child(
                            div()
                                .size(px(14.0))
                                .flex_none()
                                .rounded(px(3.0))
                                .border_1()
                                .border_color(t.composer_border_focused)
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(checked, |d| {
                                    d.child(mono_icon("icons/check.svg", 11.0, t.text_primary))
                                }),
                        )
                        .child(also)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.threads.broadcast.remove(&check_key) {
                                this.threads.broadcast.insert(check_key.clone());
                            }
                            cx.notify();
                        })),
                ),
        );

        div()
            .flex_none()
            .px_5()
            .py_3()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .id(SharedString::from(format!("thread-head-{k}")))
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text_primary)
                    .when(kind == ChannelKind::Private, |d| {
                        d.child(mono_icon("icons/lock.svg", 13.0, t.text_primary))
                    })
                    .child(title)
                    .when_some(open_id, |d, id| {
                        d.cursor_pointer().on_click(
                            cx.listener(move |this, _, _, cx| this.select_channel(id.clone(), cx)),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(t.text_muted)
                    .child(subtitle),
            )
            .child(card)
            .when_some(self.threads.errors.get(&k).cloned(), |d, error| {
                d.child(div().text_size(px(12.0)).text_color(t.mention_red).child(error))
            })
            .into_any_element()
    }

    fn thread_row(
        &self,
        k: &str,
        reply: &ThreadReply,
        place: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let t = self.theme;
        let msg = &reply.message;
        let id = format!("{k}-{}", msg.id);
        let (clips, text): (Vec<&str>, Vec<&str>) = msg
            .text
            .lines()
            .partition(|l| l.starts_with(fast_slack_core::AUDIO_MARK));
        let (files, text): (Vec<&str>, Vec<&str>) = text
            .into_iter()
            .partition(|l| l.starts_with(fast_slack_core::FILE_MARK));
        let files: Vec<_> = files
            .into_iter()
            .filter_map(fast_slack_core::FileAttachment::from_line)
            .collect();
        let text = text.join("\n");
        let chips = msg.reactions.iter().map(|r| {
            let (thread, message_id, kind) = (k.to_string(), msg.id.clone(), r.kind.clone());
            let chip = div()
                .id(SharedString::from(format!("thread-react-{id}-{}", r.kind)))
                .h(px(24.0))
                .px_2()
                .rounded_full()
                .bg(if r.reacted_by_me { t.reaction_active_bg } else { t.reaction_bg })
                .border_1()
                .border_color(if r.reacted_by_me {
                    t.reaction_active_border
                } else {
                    t.border_subtle
                })
                .flex()
                .items_center()
                .gap_1()
                .text_size(px(12.0))
                .text_color(t.text_primary)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.react_in_thread(&thread, &message_id, &kind, cx);
                }));
            match fast_slack_core::avatars::photo(&format!(":{}:", r.kind)) {
                Some(path) => chip
                    .child(gpui::img(path).size(px(16.0)))
                    .child(r.count.to_string()),
                None => chip.child(format!("{} {}", reaction_emoji(&r.kind), r.count)),
            }
        });
        let chips: Vec<_> = chips.collect();
        let body = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_0p5()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child(msg.author_name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .child(when_iso(&msg.timestamp_iso)),
                    ),
            )
            .when(!text.is_empty(), |d| d.child(render_markdown_body(&format!("thread:{}", msg.id), &text, t, cx)))
            .children(
                clips
                    .into_iter()
                    .filter_map(fast_slack_core::AudioClip::from_line)
                    .map(|clip| self.clip_card(clip, cx)),
            )
            .when(!files.is_empty(), |d| d.child(self.file_list(&id, files, cx)))
            .when(msg.edited, |d| {
                d.child(div().text_size(px(12.0)).text_color(t.text_muted).child("(modifié)"))
            })
            .children(self.link_cards(&id, &msg.previews, cx))
            .when(!chips.is_empty(), |d| {
                d.child(div().mt_1().flex().flex_wrap().gap_1().children(chips))
            });
        div()
            .px_4()
            .py_1p5()
            .flex()
            .flex_col()
            .gap_1()
            .when(msg.pending, |d| d.opacity(0.65))
            .when(reply.broadcast, |d| {
                d.child(
                    div()
                        .pl(px(46.0))
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .child(format!("Également envoyé dans {place}")),
                )
            })
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2p5()
                    .child(user_avatar(
                        &msg.user_id,
                        msg.author_initials.clone(),
                        msg.author_color,
                        36.0,
                        8.0,
                        13.0,
                    ))
                    .child(body),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fast_slack_core::SlackMessage;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    fn reply(id: &str, pending: bool) -> ThreadReply {
        ThreadReply {
            broadcast: false,
            message: SlackMessage {
                id: id.into(),
                channel_id: "C1".into(),
                user_id: "U1".into(),
                author_name: String::new(),
                author_initials: String::new(),
                author_color: 0,
                text: String::new(),
                timestamp_iso: String::new(),
                display_time: String::new(),
                date_label: String::new(),
                parent_id: None,
                reply_count: 0,
                reactions: Vec::new(),
                pending,
                previews: Vec::new(),
                edited: false,
            },
        }
    }

    fn thread(root: &str, replies: Vec<ThreadReply>) -> ThreadSummary {
        ThreadSummary {
            channel_id: "C1".into(),
            channel: None,
            root: reply(root, false),
            replies,
            reply_count: 0,
            participants: Vec::new(),
            others: 0,
            unread: false,
        }
    }

    fn roots(list: &[ThreadSummary]) -> Vec<&str> {
        list.iter().map(|t| t.root.message.id.as_str()).collect()
    }

    #[test]
    fn french_dates() {
        let now = at("2026-12-24 10:00");
        assert_eq!(when(at("2026-12-24 09:05"), now), "Aujourd’hui à 9 h 05");
        assert_eq!(when(at("2026-12-23 15:33"), now), "Hier à 15 h 33");
        assert_eq!(when(at("2026-12-21 15:33"), now), "Le lundi à 15 h 33");
        assert_eq!(when(at("2026-12-01 08:00"), now), "Le 1er décembre à 8 h 00");
        assert_eq!(when(at("2025-03-12 08:00"), now), "Le 12 mars 2025 à 8 h 00");
    }

    #[test]
    fn participants_line() {
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(people(names(&["Ana", "Bob"]), 0, true), "Ana, Bob et vous");
        assert_eq!(people(names(&["Ana", "Bob"]), 0, false), "Ana et Bob");
        assert_eq!(people(names(&["Ana"]), 3, true), "Ana, 3 autres et vous");
        assert_eq!(people(Vec::new(), 0, true), "Vous");
    }

    #[test]
    fn refresh_keeps_places_and_pending_replies() {
        let none = HashSet::new();
        let old = vec![thread("1", vec![reply("pending-reply-9", true)]), thread("2", vec![])];
        let page = vec![thread("3", vec![]), thread("2", vec![]), thread("1", vec![reply("5", false)])];
        let kept = merge_page(old.clone(), page.clone(), false, false, &none);
        assert_eq!(roots(&kept), ["3", "1", "2"]);
        let ids: Vec<&str> = kept[1].replies.iter().map(|r| r.message.id.as_str()).collect();
        assert_eq!(ids, ["5", "pending-reply-9"]);
        assert_eq!(roots(&merge_page(old.clone(), page, false, true, &none)), ["3", "2", "1"]);
        assert_eq!(roots(&merge_page(old, vec![thread("0", vec![])], true, false, &none)), ["1", "2", "0"]);
    }

    #[test]
    fn expanded_threads_stay_expanded() {
        let expanded = HashSet::from([key("C1", "1")]);
        let old = vec![thread("1", vec![reply("2", false), reply("3", false)])];
        let page = vec![thread("1", vec![reply("3", false), reply("4", false)])];
        let list = merge_page(old, page, false, true, &expanded);
        assert_eq!(list[0].replies.len(), 3);
    }

    #[test]
    fn only_a_visible_end_counts_as_seen() {
        assert!(end_is_visible(500.0, 100.0, 800.0));
        assert!(end_is_visible(800.5, 100.0, 800.0));
        assert!(!end_is_visible(900.0, 100.0, 800.0));
        assert!(!end_is_visible(50.0, 100.0, 800.0));
    }
}
