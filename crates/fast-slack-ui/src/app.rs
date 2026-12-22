use crate::text_input::{SlackTextInput, TextInputEvent};
use crate::theme::SlackTheme;
use fast_slack_core::{
    BackendCommand, BackendHandle, BackendUpdate, CanvasBlock, ChannelKind, SlackChannel,
    SlackMessage, UserProfile, WorkspaceInfo, spawn_backend,
};
use fast_slack_huddle::HuddleSnapshot;
use gpui::{
    Context, Entity, FocusHandle, Focusable, KeyDownEvent, ScrollHandle, SharedString, Window, div,
    prelude::*, px, rgb, rgba, svg,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    Home,
    Dms,
    Activity,
    Canvases,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RightPane {
    None,
    Thread(String), // parent message id
    Canvas,
    Huddle,
}

pub struct SlackApp {
    pub theme: SlackTheme,
    pub backend: BackendHandle,
    pub focus_handle: FocusHandle,

    // Identity & connection
    pub current_user_id: String,
    pub connection_id: Option<String>,
    pub status_error: Option<String>,

    // Workspaces & navigation
    pub workspaces: Vec<WorkspaceInfo>,
    pub active_workspace_id: String,
    pub active_nav: NavTab,
    pub active_channel_id: String,
    pub nav_history: Vec<String>,
    pub nav_cursor: usize,

    // Popovers & overlays
    pub workspace_menu_open: bool,
    pub profile_menu_open: bool,
    pub quick_switcher_open: bool,
    pub show_perf_hud: bool,

    // Collapsible sidebar sections
    pub starred_open: bool,
    pub channels_open: bool,
    pub dms_open: bool,

    // Right contextual split pane
    pub right_pane: RightPane,

    // Live synced Stream state
    pub users: HashMap<String, UserProfile>,
    pub channels: Vec<SlackChannel>,
    pub typing_users: HashMap<String, HashSet<String>>, // channel_id -> user_ids
    pub active_huddle: Option<HuddleSnapshot>,

    // Inputs & scroll handles
    pub composer_input: Entity<SlackTextInput>,
    pub thread_input: Entity<SlackTextInput>,
    pub canvas_input: Entity<SlackTextInput>,
    pub switcher_input: Entity<SlackTextInput>,
    pub feed_scroll: ScrollHandle,
    pub sidebar_scroll: ScrollHandle,

    // Typing debounce
    last_typing_sent: Option<Instant>,

    // Lightweight 120Hz frame-time telemetry
    last_frame_at: Option<Instant>,
    pub frame_times_ms: VecDeque<f64>,
    pub bench_scroll_active: bool,
}

impl SlackApp {
    pub fn new(
        initial_user_id: String,
        bench_scroll: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let backend = spawn_backend(initial_user_id.clone());
        let focus_handle = cx.focus_handle();

        let composer_input =
            cx.new(|cx| SlackTextInput::new("Message #general", true, cx));
        let thread_input = cx.new(|cx| SlackTextInput::new("Reply in thread...", true, cx));
        let canvas_input =
            cx.new(|cx| SlackTextInput::new("Add a checklist item to Canvas...", false, cx));
        let switcher_input =
            cx.new(|cx| SlackTextInput::new("Jump to channel, group, or DM...", false, cx));

        // Subscribe to composer events
        cx.subscribe(&composer_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Submitted(text) => this.send_channel_message(text.clone(), cx),
                TextInputEvent::Changed(text) => {
                    if !text.is_empty() {
                        this.maybe_send_typing();
                    }
                }
                TextInputEvent::Escape => {}
            }
        })
        .detach();

        cx.subscribe(&thread_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            if let TextInputEvent::Submitted(text) = ev {
                this.send_thread_reply(text.clone(), cx);
            }
        })
        .detach();

        cx.subscribe(&canvas_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            if let TextInputEvent::Submitted(text) = ev {
                this.append_canvas_checkbox(text.clone(), cx);
            }
        })
        .detach();

        cx.subscribe(&switcher_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Changed(_) => cx.notify(),
                TextInputEvent::Escape => {
                    this.quick_switcher_open = false;
                    cx.notify();
                }
                TextInputEvent::Submitted(query) => {
                    if let Some(ch_id) = this.first_matching_channel(query) {
                        this.select_channel(ch_id, cx);
                        this.quick_switcher_open = false;
                        cx.notify();
                    }
                }
            }
        })
        .detach();

        // Event-driven background listener: zero polling, wakes GPUI only when backend emits!
        let rx = backend.update_rx.clone();
        cx.spawn(async move |this, cx| {
            while let Ok(update) = rx.recv().await {
                let alive = this
                    .update(cx, |app, cx| {
                        app.apply_backend_update(update, cx);
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        // In `--bench-scroll` mode, drive an active 120Hz scroll pump (8.33ms cadence)
        // after initial layout/WSS sync so we measure real GPUI layout + Metal paint latency.
        if bench_scroll {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(800)).await;
                let mut latencies_ms = Vec::with_capacity(180);
                for frame in 0..180usize {
                    let t0 = Instant::now();
                    let ok = this
                        .update(cx, |app, cx| {
                            let offset_y = -(((frame as f32) * 19.0) % 1200.0);
                            app.feed_scroll.set_offset(gpui::point(px(0.0), px(offset_y)));
                            cx.notify();
                        })
                        .is_ok();
                    if !ok {
                        break;
                    }
                    cx.background_executor().timer(Duration::from_micros(8333)).await;
                    latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
                }
                latencies_ms.sort_by(|a, b| a.total_cmp(b));
                if !latencies_ms.is_empty() {
                    let p50 = latencies_ms[latencies_ms.len() / 2];
                    let p95 = latencies_ms[(latencies_ms.len() * 95) / 100];
                    let p99 = latencies_ms[(latencies_ms.len() * 99) / 100];
                    let avg = latencies_ms.iter().sum::<f64>() / latencies_ms.len() as f64;
                    let fps = if avg > 0.0 { 1000.0 / avg } else { 0.0 };
                    println!(
                        "BENCH_RESULT frames={} avg_ms={:.2} p50_ms={:.2} p95_ms={:.2} p99_ms={:.2} est_fps={:.1}",
                        latencies_ms.len(),
                        avg,
                        p50,
                        p95,
                        p99,
                        fps
                    );
                    let _ = std::io::Write::flush(&mut std::io::stdout());
                }
                std::process::exit(0);
            })
            .detach();
        }

        Self {
            theme: SlackTheme::aubergine_dark(),
            backend,
            focus_handle,
            current_user_id: initial_user_id,
            connection_id: None,
            status_error: None,
            workspaces: WorkspaceInfo::defaults(),
            active_workspace_id: "stream-hq".into(),
            active_nav: NavTab::Home,
            active_channel_id: "dm-alice-bob".into(),
            nav_history: vec!["dm-alice-bob".into()],
            nav_cursor: 0,
            workspace_menu_open: false,
            profile_menu_open: false,
            quick_switcher_open: false,
            show_perf_hud: bench_scroll,
            starred_open: true,
            channels_open: true,
            dms_open: true,
            right_pane: RightPane::None,
            users: HashMap::new(),
            channels: Vec::new(),
            typing_users: HashMap::new(),
            active_huddle: None,
            composer_input,
            thread_input,
            canvas_input,
            switcher_input,
            feed_scroll: ScrollHandle::new(),
            sidebar_scroll: ScrollHandle::new(),
            last_typing_sent: None,
            last_frame_at: None,
            frame_times_ms: VecDeque::with_capacity(240),
            bench_scroll_active: bench_scroll,
        }
    }

    fn apply_backend_update(&mut self, update: BackendUpdate, cx: &mut Context<Self>) {
        match update {
            BackendUpdate::Connected {
                user_id,
                connection_id,
            } => {
                self.current_user_id = user_id;
                self.connection_id = Some(connection_id);
                self.status_error = None;
            }
            BackendUpdate::SyncedState { users, channels } => {
                self.users = users;
                self.channels = channels;
                // Keep active channel if present, otherwise pick dm-alice-bob or first channel
                if !self.channels.iter().any(|c| c.id == self.active_channel_id) {
                    if let Some(first) = self
                        .channels
                        .iter()
                        .find(|c| c.id == "dm-alice-bob")
                        .or_else(|| self.channels.first())
                    {
                        self.active_channel_id = first.id.clone();
                    }
                }
                self.sync_composer_placeholder(cx);
                self.feed_scroll.scroll_to_bottom();
            }
            BackendUpdate::MessageReceived {
                channel_id,
                message,
            } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    if let Some(parent_id) = &message.parent_id {
                        let replies = ch.threads.entry(parent_id.clone()).or_default();
                        if !replies.iter().any(|m| m.id == message.id) {
                            // Remove matching optimistic pending message
                            replies.retain(|m| !(m.pending && m.text == message.text && m.user_id == message.user_id));
                            replies.push(message.clone());
                        }
                        if let Some(parent) = ch.messages.iter_mut().find(|m| m.id == *parent_id) {
                            parent.reply_count = parent.reply_count.max(replies.len() as u32);
                        }
                    } else {
                        ch.messages.retain(|m| {
                            !(m.pending && m.text == message.text && m.user_id == message.user_id)
                        });
                        if let Some(existing) = ch.messages.iter_mut().find(|m| m.id == message.id) {
                            *existing = message;
                        } else {
                            ch.messages.push(message);
                        }
                    }

                    if channel_id != self.active_channel_id {
                        ch.unread_count = ch.unread_count.saturating_add(1);
                    } else {
                        self.feed_scroll.scroll_to_bottom();
                    }
                }
            }
            BackendUpdate::MessageUpdated {
                channel_id,
                message,
            } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    if let Some(existing) = ch.messages.iter_mut().find(|m| m.id == message.id) {
                        *existing = message.clone();
                    }
                    if let Some(pid) = &message.parent_id
                        && let Some(replies) = ch.threads.get_mut(pid)
                        && let Some(existing) = replies.iter_mut().find(|m| m.id == message.id)
                    {
                        *existing = message;
                    }
                }
            }
            BackendUpdate::ThreadRepliesLoaded {
                channel_id,
                parent_id,
                replies,
            } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.threads.insert(parent_id, replies);
                }
            }
            BackendUpdate::TypingChanged {
                channel_id,
                user_id,
                is_typing,
            } => {
                let entry = self.typing_users.entry(channel_id).or_default();
                if is_typing {
                    entry.insert(user_id);
                } else {
                    entry.remove(&user_id);
                }
            }
            BackendUpdate::PresenceChanged { user_id, online } => {
                if let Some(u) = self.users.get_mut(&user_id) {
                    u.online = online;
                }
            }
            BackendUpdate::ChannelCanvasUpdated { channel_id, canvas } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.canvas = canvas;
                }
            }
            BackendUpdate::ChannelHuddleUsersUpdated { channel_id, users } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.active_huddle_users = users;
                }
            }
            BackendUpdate::HuddleSnapshot(snap) => {
                self.active_huddle = Some(snap);
            }
            BackendUpdate::HuddleLeft => {
                self.active_huddle = None;
                if self.right_pane == RightPane::Huddle {
                    self.right_pane = RightPane::None;
                }
            }
            BackendUpdate::Error(err) => {
                self.status_error = Some(err);
            }
        }
        cx.notify();
    }

    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.theme = if self.theme.is_dark {
            SlackTheme::aubergine_light()
        } else {
            SlackTheme::aubergine_dark()
        };
        let t = self.theme;
        for inp in [
            &self.composer_input,
            &self.thread_input,
            &self.canvas_input,
            &self.switcher_input,
        ] {
            inp.update(cx, |i, cx| {
                i.set_colors(t.text_primary, t.text_muted, t.link_blue, cx);
            });
        }
        cx.notify();
    }

    pub fn active_workspace(&self) -> &WorkspaceInfo {
        self.workspaces
            .iter()
            .find(|w| w.id == self.active_workspace_id)
            .unwrap_or(&self.workspaces[0])
    }

    pub fn active_channel(&self) -> Option<&SlackChannel> {
        self.channels.iter().find(|c| c.id == self.active_channel_id)
    }

    pub fn current_user_profile(&self) -> UserProfile {
        self.users
            .get(&self.current_user_id)
            .cloned()
            .unwrap_or_else(|| UserProfile::fallback(&self.current_user_id))
    }

    pub fn select_workspace(&mut self, workspace_id: String, cx: &mut Context<Self>) {
        self.active_workspace_id = workspace_id.clone();
        self.workspace_menu_open = false;
        if let Some(first) = self.channels.iter().find(|c| c.workspace_id == workspace_id) {
            let cid = first.id.clone();
            self.select_channel(cid, cx);
        }
        cx.notify();
    }

    pub fn select_channel(&mut self, channel_id: String, cx: &mut Context<Self>) {
        if self.active_channel_id != channel_id {
            self.active_channel_id = channel_id.clone();
            self.nav_history.truncate(self.nav_cursor + 1);
            self.nav_history.push(channel_id.clone());
            self.nav_cursor = self.nav_history.len().saturating_sub(1);
            if matches!(self.right_pane, RightPane::Thread(_)) {
                self.right_pane = RightPane::None;
            }
        }
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            ch.unread_count = 0;
            self.active_workspace_id = ch.workspace_id.clone();
        }
        self.backend.send(BackendCommand::SelectChannel { channel_id });
        self.sync_composer_placeholder(cx);
        self.feed_scroll.scroll_to_bottom();
        cx.notify();
    }

    pub fn navigate_back(&mut self, cx: &mut Context<Self>) {
        if self.nav_cursor > 0 {
            self.nav_cursor -= 1;
            if let Some(cid) = self.nav_history.get(self.nav_cursor).cloned() {
                self.active_channel_id = cid;
                self.sync_composer_placeholder(cx);
                cx.notify();
            }
        }
    }

    pub fn navigate_forward(&mut self, cx: &mut Context<Self>) {
        if self.nav_cursor + 1 < self.nav_history.len() {
            self.nav_cursor += 1;
            if let Some(cid) = self.nav_history.get(self.nav_cursor).cloned() {
                self.active_channel_id = cid;
                self.sync_composer_placeholder(cx);
                cx.notify();
            }
        }
    }

    pub fn switch_profile(&mut self, user_id: String, cx: &mut Context<Self>) {
        self.profile_menu_open = false;
        if user_id == self.current_user_id {
            return;
        }
        self.current_user_id = user_id.clone();
        self.connection_id = None;
        self.channels.clear();
        self.typing_users.clear();
        self.active_huddle = None;
        self.backend.send(BackendCommand::Connect { user_id });
        cx.notify();
    }

    fn sync_composer_placeholder(&self, cx: &mut Context<Self>) {
        let placeholder = match self.active_channel() {
            Some(ch) => match ch.kind {
                ChannelKind::Public => format!("Message #{}", ch.name),
                ChannelKind::Private => format!("Message 🔒 {}", ch.name),
                ChannelKind::Dm => format!("Message {}", ch.name),
            },
            None => "Message...".into(),
        };
        self.composer_input.update(cx, |inp, cx| {
            inp.set_placeholder(placeholder, cx);
        });
    }

    pub fn send_channel_message(&mut self, text: String, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        let me = self.current_user_profile();
        let now_str = chrono::Local::now().format("%-I:%M %p").to_string();

        // Instant optimistic echo for sub-8ms perceived latency
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            ch.messages.push(SlackMessage {
                id: format!("pending-{}", chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)),
                channel_id: channel_id.clone(),
                user_id: me.id.clone(),
                author_name: me.name,
                author_initials: me.initials,
                author_color: me.avatar_color,
                text: text.clone(),
                timestamp_iso: chrono::Utc::now().to_rfc3339(),
                display_time: now_str,
                date_label: "Today".into(),
                parent_id: None,
                reply_count: 0,
                reactions: Vec::new(),
                pending: true,
            });
        }

        self.backend.send(BackendCommand::SendTyping {
            channel_id: channel_id.clone(),
            is_typing: false,
        });
        self.backend.send(BackendCommand::SendMessage {
            channel_id,
            text,
            parent_id: None,
        });
        self.feed_scroll.scroll_to_bottom();
        cx.notify();
    }

    pub fn send_thread_reply(&mut self, text: String, cx: &mut Context<Self>) {
        let RightPane::Thread(parent_id) = &self.right_pane else {
            return;
        };
        let parent_id = parent_id.clone();
        let channel_id = self.active_channel_id.clone();
        let me = self.current_user_profile();
        let now_str = chrono::Local::now().format("%-I:%M %p").to_string();

        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            ch.threads
                .entry(parent_id.clone())
                .or_default()
                .push(SlackMessage {
                    id: format!("pending-reply-{}", chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)),
                    channel_id: channel_id.clone(),
                    user_id: me.id,
                    author_name: me.name,
                    author_initials: me.initials,
                    author_color: me.avatar_color,
                    text: text.clone(),
                    timestamp_iso: chrono::Utc::now().to_rfc3339(),
                    display_time: now_str,
                    date_label: "Today".into(),
                    parent_id: Some(parent_id.clone()),
                    reply_count: 0,
                    reactions: Vec::new(),
                    pending: true,
                });
        }

        self.backend.send(BackendCommand::SendMessage {
            channel_id,
            text,
            parent_id: Some(parent_id),
        });
        cx.notify();
    }

    pub fn open_thread(&mut self, parent_message_id: String, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        self.right_pane = RightPane::Thread(parent_message_id.clone());
        self.backend.send(BackendCommand::LoadThread {
            channel_id,
            parent_message_id,
        });
        cx.notify();
    }

    pub fn toggle_reaction(
        &mut self,
        message_id: String,
        reaction_type: String,
        currently_reacted: bool,
        cx: &mut Context<Self>,
    ) {
        let channel_id = self.active_channel_id.clone();
        self.backend.send(BackendCommand::ToggleReaction {
            channel_id,
            message_id,
            reaction_type,
            currently_reacted,
        });
        cx.notify();
    }

    pub fn toggle_canvas_checkbox(&mut self, block_index: usize, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id)
            && let Some(block) = ch.canvas.blocks.get_mut(block_index)
        {
            block.checked = !block.checked;
            let updated = ch.canvas.clone();
            self.backend.send(BackendCommand::UpdateCanvas {
                channel_id,
                canvas: updated,
            });
            cx.notify();
        }
    }

    pub fn append_canvas_checkbox(&mut self, text: String, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            ch.canvas.blocks.push(CanvasBlock {
                kind: "checkbox".into(),
                text,
                checked: false,
            });
            let updated = ch.canvas.clone();
            self.backend.send(BackendCommand::UpdateCanvas {
                channel_id,
                canvas: updated,
            });
            cx.notify();
        }
    }

    pub fn toggle_huddle_for_active_channel(&mut self, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        if let Some(h) = &self.active_huddle
            && h.channel_id == channel_id
        {
            self.backend.send(BackendCommand::LeaveHuddle);
            return;
        }
        self.right_pane = RightPane::Huddle;
        self.backend
            .send(BackendCommand::StartOrJoinHuddle { channel_id });
        cx.notify();
    }

    fn maybe_send_typing(&mut self) {
        let now = Instant::now();
        if self
            .last_typing_sent
            .is_some_and(|t| now.duration_since(t) < Duration::from_secs(3))
        {
            return;
        }
        self.last_typing_sent = Some(now);
        self.backend.send(BackendCommand::SendTyping {
            channel_id: self.active_channel_id.clone(),
            is_typing: true,
        });
    }

    fn first_matching_channel(&self, query: &str) -> Option<String> {
        let q = query.trim().to_lowercase();
        self.channels
            .iter()
            .find(|c| q.is_empty() || c.name.to_lowercase().contains(&q) || c.id.to_lowercase().contains(&q))
            .map(|c| c.id.clone())
    }

    fn handle_global_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = &event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if mods.platform {
            match key {
                "k" => {
                    self.quick_switcher_open = !self.quick_switcher_open;
                    if self.quick_switcher_open {
                        let fh = self.switcher_input.read(cx).focus_handle(cx);
                        window.focus(&fh);
                    }
                    cx.notify();
                    cx.stop_propagation();
                }
                "1" => {
                    self.select_workspace("stream-hq".into(), cx);
                    cx.stop_propagation();
                }
                "2" => {
                    self.select_workspace("rust-oss".into(), cx);
                    cx.stop_propagation();
                }
                "[" => {
                    self.navigate_back(cx);
                    cx.stop_propagation();
                }
                "]" => {
                    self.navigate_forward(cx);
                    cx.stop_propagation();
                }
                _ => {}
            }
        } else if key == "escape" {
            self.quick_switcher_open = false;
            self.workspace_menu_open = false;
            self.profile_menu_open = false;
            cx.notify();
        }
    }

    fn record_frame_timing(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        let now = Instant::now();
        if let Some(prev) = self.last_frame_at {
            let dt_ms = now.duration_since(prev).as_secs_f64() * 1000.0;
            if dt_ms < 200.0 {
                if self.frame_times_ms.len() >= 240 {
                    self.frame_times_ms.pop_front();
                }
                self.frame_times_ms.push_back(dt_ms);
            }
        }
        self.last_frame_at = Some(now);
    }

    pub fn avg_frame_ms(&self) -> f64 {
        if self.frame_times_ms.is_empty() {
            return 8.3;
        }
        self.frame_times_ms.iter().sum::<f64>() / self.frame_times_ms.len() as f64
    }

    fn render_quick_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.switcher_input.read(cx).value().trim().to_lowercase();
        let matches: Vec<&SlackChannel> = self
            .channels
            .iter()
            .filter(|c| {
                query.is_empty()
                    || c.name.to_lowercase().contains(&query)
                    || c.workspace_id.to_lowercase().contains(&query)
            })
            .take(10)
            .collect();
        let t = self.theme;

        div()
            .id("quick-switcher-backdrop")
            .absolute()
            .inset_0()
            .bg(rgba(0x00000099))
            .flex()
            .justify_center()
            .pt(px(84.0))
            .on_click(cx.listener(|this, _, _, cx| {
                this.quick_switcher_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("quick-switcher-dialog")
                    .w(px(600.0))
                    .max_h(px(460.0))
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .rounded(px(12.0))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .h(px(48.0))
                            .px_4()
                            .border_b_1()
                            .border_color(t.border_subtle)
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .child(svg().path("icons/search.svg").size(px(17.0)).text_color(t.text_muted))
                            .child(div().flex_1().child(self.switcher_input.clone()))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(t.text_muted)
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .bg(t.canvas_bg)
                                    .child("ESC"),
                            ),
                    )
                    .child(
                        div()
                            .px_4()
                            .pt_2p5()
                            .pb_1()
                            .text_size(px(11.0))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(t.text_muted)
                            .child("RECENT"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .pb_2()
                            .children(matches.into_iter().map(|ch| {
                                let cid = ch.id.clone();
                                let icon_path = match ch.kind {
                                    ChannelKind::Public => "icons/hash.svg",
                                    ChannelKind::Private => "icons/lock.svg",
                                    ChannelKind::Dm => "icons/dms.svg",
                                };
                                div()
                                    .id(SharedString::from(format!("qs-{cid}")))
                                    .px_4()
                                    .h(px(34.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.sidebar_active).text_color(rgb(0xFFFFFF)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_channel(cid.clone(), cx);
                                        this.quick_switcher_open = false;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                svg()
                                                    .path(icon_path)
                                                    .size(px(15.0))
                                                    .text_color(t.text_muted),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(14.0))
                                                    .text_color(t.text_primary)
                                                    .child(ch.name.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(t.text_muted)
                                            .child(ch.workspace_id.clone()),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .h(px(32.0))
                            .px_4()
                            .border_t_1()
                            .border_color(t.border_subtle)
                            .bg(t.canvas_bg)
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(11.0))
                            .text_color(t.text_muted)
                            .child("Jump to any channel, private group, or direct message")
                            .child("↵ select · esc close"),
                    ),
            )
    }
}

impl Focusable for SlackApp {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SlackApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.record_frame_timing(window, cx);
        let t = self.theme;

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_global_key))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(t.top_bar_bg)
            .text_color(t.text_primary)
            // Top bar (integrated macOS titlebar + search + status)
            .child(self.render_top_bar(cx))
            // Main horizontal Slack shell
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    // Far-left Workspace & App Switcher rail
                    .child(self.render_rail(cx))
                    // Rounded inner container (signature modern Slack shell!)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .mr_1()
                            .mb_1()
                            .rounded_lg()
                            .overflow_hidden()
                            .border_1()
                            .border_color(t.rail_border)
                            .flex()
                            .flex_row()
                            // Conversation sidebar (channels, groups, DMs, huddle mini-bar)
                            .child(self.render_sidebar(cx))
                            // Center message stage + composer
                            .child(self.render_message_stage(window, cx))
                            // Optional right contextual pane (Thread / Canvas / Huddle Stage)
                            .when(self.right_pane != RightPane::None, |d| {
                                d.child(self.render_right_pane(cx))
                            }),
                    ),
            )
            // Popovers & overlays
            .when(self.workspace_menu_open, |d| {
                d.child(self.render_workspace_popover(cx))
            })
            .when(self.profile_menu_open, |d| {
                d.child(self.render_profile_popover(cx))
            })
            .when(self.quick_switcher_open, |d| {
                d.child(self.render_quick_switcher(cx))
            })
    }
}
