use crate::text_input::{SlackTextInput, TextInputEvent};
use crate::theme::SlackTheme;
use fast_slack_core::{
    Action, BackendCommand, BackendHandle, BackendUpdate, CanvasBlock, ChannelKind, PanelKind, PanelRow, SectionInfo, SlackChannel,
    SlackMessage, UserProfile, WorkspaceInfo, spawn_backend,
};
use fast_slack_huddle::HuddleSnapshot;
use gpui::{
    Context, Entity, FocusHandle, Focusable, KeyDownEvent, ScrollHandle, Window, div, prelude::*,
    px,
};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

/// Where the open conversation is kept, to come back to it at the next launch.
fn last_channel_file() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(std::path::Path::new(&home).join("Library/Application Support/Fast Slack/last_channel"))
}

fn last_channel() -> Option<String> {
    let id = std::fs::read_to_string(last_channel_file()?).ok()?;
    Some(id.trim().to_string())
}

fn remember_channel(channel_id: &str) {
    // Losing it only means opening another conversation next time.
    if let Some(file) = last_channel_file()
        && let Some(dir) = file.parent()
    {
        let _ = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(file, channel_id));
    }
}

/// The sidebar sections left collapsed, one label per line.
fn closed_sections_file() -> Option<std::path::PathBuf> {
    Some(last_channel_file()?.with_file_name("closed_sections"))
}

fn closed_sections() -> std::collections::HashSet<String> {
    closed_sections_file()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .map(|text| text.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

pub(crate) fn remember_closed_sections(closed: &std::collections::HashSet<String>) {
    // Losing it only means finding them open next time.
    if let Some(file) = closed_sections_file()
        && let Some(dir) = file.parent()
    {
        let mut labels: Vec<&str> = closed.iter().map(String::as_str).collect();
        labels.sort_unstable();
        let _ = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(file, labels.join("\n")));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    Home,
    Dms,
    Activity,
    Files,
    Lists,
    Directory,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RightPane {
    None,
    Thread(String), // parent message id
    Canvas,
    Huddle,
    /// A list: files, saved items, drafts, directory.
    Panel,
    Search,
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
    pub profile: crate::profile_menu::ProfileMenu,
    /// The "+" menu of the rail.
    pub create: crate::create_menu::CreateState,
    /// The "Fichiers" rail view.
    pub files: crate::files_view::FilesState,
    /// Notifications are paused (Slack's "z" on your avatar).
    pub snoozed: bool,
    pub calls: crate::calls_view::CallsView,
    /// The "Activité" view.
    pub activity: crate::activity_view::ActivityState,
    /// Time of the last message of each DM.
    pub dm_latest: std::collections::HashMap<String, f64>,
    /// The "Messages directs" view.
    pub dms: crate::dm_list::DmsState,
    dark_preset: crate::theme::ThemePreset,
    pub quick_switcher_open: bool,
    pub show_perf_hud: bool,

    // Collapsible sidebar sections
    pub starred_open: bool,
    pub closed_sections: std::collections::HashSet<String>,
    pub channels_open: bool,
    /// Messages are only marked as read while the window has the focus.
    window_active: bool,
    pub dms_open: bool,

    // Right contextual split pane
    pub right_pane: RightPane,
    /// "Fils de discussion".
    pub threads: crate::threads_view::ThreadsState,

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
    /// Row of the search box that Enter opens.
    pub switcher_selected: usize,
    /// The conversation whose text the composer holds.
    pub composer_channel: String,
    /// What is unsent in each conversation written in since launch.
    pub unsent: HashMap<String, String>,
    /// What Slack was last told of it.
    pub saved_drafts: HashMap<String, String>,
    /// Previews of the links being written; `None` while asked or when there is
    /// none.
    pub draft_previews: HashMap<String, Option<fast_slack_core::LinkPreview>>,
    /// Links whose preview was closed: sent without it.
    pub refused_previews: HashSet<String>,
    /// People whose presence was asked since the box opened.
    pub switcher_asked: HashSet<String>,
    pub switcher_scroll: gpui::ScrollHandle,
    pub emoji_input: Entity<SlackTextInput>,
    /// The emoji picker: `Some(None)` writes into the message, `Some(Some(id))`
    /// reacts to that message.
    pub emoji_picker: Option<Option<String>>,
    pub emoji_tab: usize,
    /// How many emojis the open tab draws.
    pub emoji_shown: usize,
    pub custom_emojis: Vec<String>,
    pub slash_commands: Vec<(String, String)>,
    pub schedule_menu_open: bool,
    pub inline: std::rc::Rc<std::cell::RefCell<crate::inline_player::Inline>>,
    /// The video being downloaded, and whether its card can hold the player.
    pub pending_video: Option<(String, bool)>,
    pub date_menu: crate::date_menu::DateMenu,
    pub conv_files: crate::conv_files::ConvFiles,
    pub focus_mode: crate::focus_mode::FocusMode,
    pub search_pane: crate::search_pane::SearchPane,
    pub schedule_modal: Option<crate::schedule_modal::ScheduleModal>,
    pub directory: crate::directory::Directory,
    /// Open with `Some(copied)`.
    pub mcp_help: Option<bool>,
    pub format_bar_hidden: bool,
    pub bell_menu_open: bool,
    pub sections: Vec<SectionInfo>,
    pub section_menu_open: bool,
    /// Right-click menu of a sidebar conversation.
    pub context_menu: Option<crate::conversation_menu::ContextMenu>,
    /// Keyboard focus to give back at the next frame.
    pub restore_focus: Option<FocusHandle>,
    /// `None` until Slack told them.
    pub notify_prefs: Option<fast_slack_core::NotifyPrefs>,
    /// Time of the last message of each conversation, to mark it read.
    pub latest: HashMap<String, f64>,
    /// Sidebar conversation last picked up with the mouse.
    pub dragging: Option<String>,
    /// (favorite, section) of conversations before their last move.
    /// Where the conversations moved in this session are filed.
    pub places: std::collections::HashMap<String, fast_slack_core::Places>,
    pub section_creating: bool,
    /// Name typed for a new section.
    pub section_input: Entity<SlackTextInput>,
    pub add_menu_open: bool,
    /// The "Listes de tâches" view and the jumps made from it.
    pub lists: crate::lists_view::ListsState,
    /// Title and rows of the list in the right pane; `None` while loading.
    pub panel: (&'static str, Option<Vec<PanelRow>>),
    pub panel_kind: Option<PanelKind>,
    /// (channel, message) being edited in the composer.
    pub editing: Option<(String, String)>,
    pending_schedule: Option<String>,
    /// "Brouillons et envoyés".
    pub outbox: crate::outbox::Outbox,
    /// The three-dots menu of the channel header.
    pub channel_menu_open: bool,
    pub schedule_note: Option<String>,
    /// Voice message being recorded, and the conversation it is for.
    pub recording: Option<(String, fast_slack_huddle::recorder::Recorder)>,
    /// A recorded voice message waiting to be sent.
    pub voice_draft: Option<crate::voice::Draft>,
    pub player: Option<crate::voice::Player>,
    pub ticking: bool,
    /// Voice messages on their way, for the spinner.
    pub uploads: usize,
    /// (channel, file) picked but not sent yet.
    pub pending_files: Vec<(String, std::path::PathBuf)>,
    /// Messages whose attachments are folded away.
    pub collapsed_files: std::collections::HashSet<String>,
    /// The viewer, the menu and the dialogs of attached files.
    pub files_ui: crate::viewer::FileUi,
    /// Last search inside a conversation: (channel, hits); `None` while waiting.
    pub search_results: Option<(String, Option<Vec<fast_slack_core::SearchHit>>)>,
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
        demo_send: Option<(u64, String)>,
        demo_tour: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Some(dir) = fast_slack_core::mcp::default_dir() {
            fast_slack_core::mcp::init(dir);
        }
        let backend = spawn_backend(initial_user_id.clone());
        // The moon must know whether notifications are already paused.
        backend.send(BackendCommand::Action(Action::Own(
            fast_slack_core::own::OwnAction::Load,
        )));
        let focus_handle = cx.focus_handle();
        cx.default_global::<crate::selectable::Selection>().home = Some(focus_handle.clone());

        let composer_input =
            cx.new(|cx| SlackTextInput::new("Message #general", true, cx));
        let section_input =
            cx.new(|cx| SlackTextInput::new("Nouvelle section…", false, cx));
        cx.subscribe(&section_input, |this: &mut Self, _, ev: &TextInputEvent, cx| match ev {
            TextInputEvent::Submitted(name) => this.create_section(name.clone(), cx),
            TextInputEvent::Escape => {
                this.section_menu_open = false;
                this.dismiss_context_menu();
                cx.notify();
            }
            TextInputEvent::Changed(_) => {}
        })
        .detach();
        let thread_input = cx.new(|cx| SlackTextInput::new("Reply in thread...", true, cx));
        let canvas_input =
            cx.new(|cx| SlackTextInput::new("Add a checklist item to Canvas...", false, cx));
        let switcher_input =
            cx.new(|cx| SlackTextInput::new("Rechercher", false, cx));

        let emoji_input = cx.new(|cx| SlackTextInput::new("Chercher un emoji...", false, cx));
        cx.subscribe(&emoji_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Changed(_) => this.load_shown_emojis(cx),
                TextInputEvent::Escape => this.emoji_picker = None,
                TextInputEvent::Submitted(_) => {}
            }
            cx.notify();
        })
        .detach();

        // Every change to the composer, clearing included, is a draft's.
        cx.observe(&composer_input, |this: &mut Self, _, cx| this.note_draft(cx)).detach();

        // Subscribe to composer events
        cx.subscribe(&composer_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Submitted(text) => {
                    // Enter takes the open suggestion instead of sending.
                    match this.completion_for(text) {
                        Some(completed) => this
                            .composer_input
                            .update(cx, |input, cx| input.insert_str(&completed, cx)),
                        None => this.submit_composer(text.clone(), cx),
                    }
                }
                TextInputEvent::Changed(text) => {
                    if !text.is_empty() {
                        this.maybe_send_typing();
                    }
                    this.ask_draft_previews(cx);
                }
                TextInputEvent::Escape => {
                    this.cancel_editing(cx);
                    this.schedule_menu_open = false;
                    this.emoji_picker = None;
                    cx.notify();
                }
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

        switcher_input.update(cx, |input, _| input.submit_empty = true);
        cx.subscribe(&switcher_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Changed(typed) => {
                    this.switcher_selected = 0;
                    this.switcher_scroll.scroll_to_item(0);
                    this.preview_search(typed.clone(), cx);
                    this.ask_switcher_rows(typed);
                    cx.notify();
                }
                TextInputEvent::Escape => this.close_quick_switcher(cx),
                TextInputEvent::Submitted(query) => {
                    let query = query.trim().to_string();
                    this.open_switcher_row(&query, this.switcher_selected, cx);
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

        // Optional `--demo-send <delay_ms>:<text>`: types smoothly into the real GPUI composer
        // character-by-character (lighting up the Send button and triggering real typing events)
        // before sending live over Stream Chat WSS.
        if let Some((delay_ms, text)) = demo_send {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;
                for ch in text.chars() {
                    let s = ch.to_string();
                    let ok = this
                        .update(cx, |app, cx| {
                            app.composer_input.update(cx, |inp, cx| inp.insert_str(&s, cx));
                            cx.notify();
                        })
                        .is_ok();
                    if !ok {
                        return;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(36))
                        .await;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(260))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    let msg = app.composer_input.read(cx).value().trim().to_string();
                    if !msg.is_empty() {
                        app.composer_input.update(cx, |inp, cx| inp.clear(cx));
                        app.send_channel_message(msg, cx);
                    }
                });
            })
            .detach();
        }

        // Optional `--demo-tour`: populates rich multi-screen DM history and drives aggressive
        // macOS-style 120Hz momentum flicks (high velocity + exponential deceleration) to
        // demonstrate zero-stutter native Metal scrolling.
        if demo_tour {
            cx.spawn(async move |this, cx| {
                // Wait for initial WSS hydration
                cx.background_executor().timer(Duration::from_millis(2200)).await;

                // Prepend believable earlier conversation history so there is ~3,600px of dense
                // scrollable content (avatars, markdown, code pills, mentions, reactions) while
                // preserving the real bottom messages (Huddle card + Activity Monitor snapshot).
                let _ = this.update(cx, |app, cx| {
                    if let Some(ch) = app.channels.iter_mut().find(|c| c.id == app.active_channel_id) {
                        let sample_history: &[(&str, &str, &str, &str)] = &[
                            ("deven", "9:12 AM", "Yesterday", "Morning! Just kicked off the native Rust prototype — evaluating `gpui` vs iced vs egui for macOS Metal."),
                            ("neevash", "9:14 AM", "Yesterday", "Definitely `gpui` — direct Metal shaders + CoreText means zero WebViews and true 120Hz ProMotion frame pacing."),
                            ("deven", "9:19 AM", "Yesterday", "Wired up `stream-chat-rs` over `/api/v2/connect` WSS. Auth handshake + channel watch are coming back in **<35ms**."),
                            ("neevash", "9:22 AM", "Yesterday", "Nice! Make sure timestamps handle both ISO-8601 strings and Unix nanosecond ints from the WS `connection.ok` payload."),
                            ("deven", "9:31 AM", "Yesterday", "Good catch — added a custom serde deserializer in `crates/stream-chat-rs/src/models.rs` with full unit tests."),
                            ("neevash", "9:45 AM", "Yesterday", "Just profiled the release binary with `otool -L`: links only 20 native macOS frameworks (`Metal`, `CoreText`, `CoreAudio`, `AppKit`). **0 WebKit libs**."),
                            ("deven", "10:02 AM", "Yesterday", "Matched the #design color tokens from live Slack Desktop 4.53: `#131E4F` top bar, `#131A38` sidebar, `#3950A7` active pill."),
                            ("neevash", "10:15 AM", "Yesterday", "Ported all 40 monochrome SVG icons into `SlackAssets` via `include_bytes!` — zero runtime disk I/O on cold start."),
                            ("deven", "10:28 AM", "Yesterday", "Huddles audio pipeline is compiling cleanly with `getstream 0.2.1` + `cpal` CoreAudio + lock-free `ringbuf` SPSC queues."),
                            ("neevash", "10:41 AM", "Yesterday", "Zero heap allocations on the real-time audio callback thread. Tested a 2-client voice call across us-east SFU — crystal clear."),
                            ("deven", "11:05 AM", "Yesterday", "Added inline Slack markdown rendering: `**bold**`, `` `code` `` coral pills, `@mentions`, and `#channel` badges with proper line wrapping."),
                            ("neevash", "11:18 AM", "Yesterday", "Also built `Cmd+K` Quick Switcher so jumping between #general, #engineering, #project-nitro, and Rust OSS is instant."),
                            ("deven", "11:44 AM", "Yesterday", "Canvas right-pane is synced live over `channel.updated` — clicking checkboxes updates both windows in real time."),
                            ("neevash", "12:10 PM", "Yesterday", "Ran `cargo clippy --workspace --all-targets -- -D warnings` — **0 warnings**, 21/21 unit tests green 🦀"),
                            ("deven", "1:20 PM", "Yesterday", "Just checked `footprint` vs `/Applications/Slack.app`: **58 MB** physical RAM vs **579 MB** across Slack's 7 Helper processes."),
                            ("neevash", "1:24 PM", "Yesterday", "And total RSS is **70.5 MB** vs **1,172.4 MB** — **16.6× lower** memory and `0.0%` idle CPU!"),
                            ("deven", "2:05 PM", "Yesterday", "Cold start is ridiculous too: first Metal frame paints in **50ms**, full workspace hydrated in **0.90s** vs **2.95s** on Electron."),
                            ("neevash", "2:18 PM", "Yesterday", "Bundled our X profile photos directly into `SlackAssets` so `gpui::img` renders them at full Retina crispness with zero network stall."),
                            ("deven", "3:02 PM", "Yesterday", "Let's test aggressive trackpad flick scrolling at 120Hz — zero blank frames, zero DOM layout thrash, zero GC pauses."),
                            ("neevash", "3:15 PM", "Yesterday", "Ready whenever you are @deven — fire up the benchmark recorder and let's capture this side by side 🚀"),
                        ];
                        let mut synthetic = Vec::with_capacity(sample_history.len());
                        for (idx, (uid, time, date, body)) in sample_history.iter().enumerate() {
                            let (name, init, col) = if *uid == "neevash" {
                                ("Neevash", "NV", 0x1E3A8A)
                            } else {
                                ("Deven Joshi", "DJ", 0x0F766E)
                            };
                            synthetic.push(SlackMessage {
                                id: format!("tour-hist-{idx}"),
                                channel_id: ch.id.clone(),
                                user_id: (*uid).to_string(),
                                author_name: name.to_string(),
                                author_initials: init.to_string(),
                                author_color: col,
                                text: (*body).to_string(),
                                timestamp_iso: String::new(),
                                display_time: (*time).to_string(),
                                date_label: (*date).to_string(),
                                parent_id: None,
                                reply_count: 0,
                                reactions: Vec::new(),
                                pending: false,
                                previews: Vec::new(),
                                edited: false,
                            });
                        }
                        synthetic.append(&mut ch.messages);
                        ch.messages = synthetic;
                    }
                    app.feed_scroll.scroll_to_bottom();
                    cx.notify();
                });

                // Wait a brief moment for layout to compute full max_offset at bottom
                cx.background_executor().timer(Duration::from_millis(350)).await;

                let bottom_y: f32 = this
                    .read_with(cx, |app, _| {
                        let y: f32 = app.feed_scroll.offset().y.into();
                        if y < -100.0 { y } else { -2400.0 }
                    })
                    .unwrap_or(-2400.0);

                // Helper closure-like async step runner for authentic macOS momentum flick physics
                // Positive velocity moves offset toward 0.0 (scrolling UP through history);
                // Negative velocity moves offset toward bottom_y (scrolling DOWN toward latest).
                let flicks: &[(f32, f32, usize, u64)] = &[
                    // (initial_vel_px_per_sec, friction_per_120hz_frame, max_steps, pause_after_ms)
                    (7800.0, 0.962, 130, 120),   // 1. Hard aggressive upward flick!
                    (9200.0, 0.960, 115, 180),   // 2. Second whip all the way to top!
                    (-11800.0, 0.964, 150, 120), // 3. Massive fast downward whip back through history!
                    (8600.0, 0.955, 95, 90),     // 4. Quick snappy flick back up mid-feed!
                    (-10400.0, 0.962, 135, 300), // 5. Crisp final whip landing cleanly at bottom!
                ];

                let mut y = bottom_y;
                let dt: f32 = 1.0 / 120.0;
                for &(v0, decay, steps, pause_ms) in flicks {
                    let mut vel = v0;
                    for _ in 0..steps {
                        y = (y + vel * dt).clamp(bottom_y, 0.0);
                        vel *= decay;
                        if this
                            .update(cx, |app, cx| {
                                app.feed_scroll.set_offset(gpui::point(px(0.0), px(y)));
                                cx.notify();
                            })
                            .is_err()
                        {
                            return;
                        }
                        cx.background_executor()
                            .timer(Duration::from_micros(8333))
                            .await;
                        if vel.abs() < 40.0 || (vel > 0.0 && y >= -0.5) || (vel < 0.0 && y <= bottom_y + 0.5) {
                            break;
                        }
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(pause_ms))
                        .await;
                }
            })
            .detach();
        }

        // In `--bench-scroll` mode, drive a 120Hz scroll pump after initial layout/WSS sync
        // and report actual GPUI Render::render frame-to-frame deltas from `frame_times_ms`.
        if bench_scroll {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(800)).await;
                let _ = this.update(cx, |app, _| {
                    app.frame_times_ms.clear();
                    app.last_frame_at = None;
                });
                for frame in 0..180usize {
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
                }
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let mut latencies_ms: Vec<f64> = this
                    .read_with(cx, |app, _| app.frame_times_ms.iter().copied().collect())
                    .unwrap_or_default();
                latencies_ms.sort_by(|a, b| a.total_cmp(b));
                if !latencies_ms.is_empty() {
                    let n = latencies_ms.len();
                    let p50 = latencies_ms[n / 2];
                    let p95 = latencies_ms[((n * 95) / 100).min(n - 1)];
                    let p99 = latencies_ms[((n * 99) / 100).min(n - 1)];
                    let avg = latencies_ms.iter().sum::<f64>() / n as f64;
                    let fps = if avg > 0.0 { 1000.0 / avg } else { 0.0 };
                    println!(
                        "BENCH_RESULT frames={n} avg_ms={avg:.2} p50_ms={p50:.2} p95_ms={p95:.2} p99_ms={p99:.2} est_fps={fps:.1}"
                    );
                    let _ = std::io::Write::flush(&mut std::io::stdout());
                }
                std::process::exit(0);
            })
            .detach();
        }

        let dms = crate::dm_list::DmsState::new(cx);

        Self {
            theme: SlackTheme::midnight_dark(),
            backend,
            focus_handle,
            current_user_id: initial_user_id,
            connection_id: None,
            status_error: None,
            workspaces: WorkspaceInfo::defaults(),
            active_workspace_id: "stream-hq".into(),
            active_nav: NavTab::Home,
            active_channel_id: "dm-neevash-deven".into(),
            nav_history: vec!["dm-neevash-deven".into()],
            nav_cursor: 0,
            workspace_menu_open: false,
            profile_menu_open: false,
            profile: Default::default(),
            create: Default::default(),
            files: Default::default(),
            activity: crate::activity_view::ActivityState::new(cx),
            snoozed: false,
            calls: Default::default(),
            dm_latest: Default::default(),
            dms,
            dark_preset: crate::theme::ThemePreset::MidnightDark,
            quick_switcher_open: false,
            show_perf_hud: bench_scroll,
            starred_open: true,
            closed_sections: closed_sections(),
            channels_open: true,
            window_active: false,
            dms_open: true,
            right_pane: RightPane::None,
            threads: Default::default(),
            users: HashMap::new(),
            channels: Vec::new(),
            typing_users: HashMap::new(),
            active_huddle: None,
            composer_input,
            thread_input,
            canvas_input,
            switcher_input,
            switcher_selected: 0,
            draft_previews: Default::default(),
            composer_channel: String::new(),
            unsent: Default::default(),
            saved_drafts: Default::default(),
            refused_previews: Default::default(),
            switcher_asked: Default::default(),
            switcher_scroll: Default::default(),
            emoji_input,
            emoji_picker: None,
            emoji_tab: 0,
            emoji_shown: 0,
            custom_emojis: Vec::new(),
            slash_commands: Vec::new(),
            schedule_menu_open: false,
            schedule_modal: None,
            directory: Default::default(),
            mcp_help: None,
            search_pane: Default::default(),
            focus_mode: Default::default(),
            conv_files: Default::default(),
            date_menu: Default::default(),
            inline: Default::default(),
            pending_video: None,
            format_bar_hidden: false,
            bell_menu_open: false,
            sections: Vec::new(),
            section_menu_open: false,
            places: Default::default(),
            section_creating: false,
            context_menu: None,
            restore_focus: None,
            notify_prefs: None,
            latest: Default::default(),
            dragging: None,
            section_input,
            add_menu_open: false,
            lists: Default::default(),
            panel: ("", None),
            panel_kind: None,
            editing: None,
            pending_schedule: None,
            outbox: crate::outbox::Outbox::new(cx),
            channel_menu_open: false,
            schedule_note: None,
            recording: None,
            voice_draft: None,
            player: None,
            ticking: false,
            uploads: 0,
            pending_files: Vec::new(),
            collapsed_files: Default::default(),
            files_ui: crate::viewer::FileUi::new(cx),
            search_results: None,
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
                self.follow_own_presence();
                self.channels = channels;
                // This list may predate moves made since it was read.
                let moved: Vec<String> = self.places.keys().cloned().collect();
                for id in moved {
                    self.show_place(&id);
                }
                self.act(Action::Prefs);
                // Keep active channel if present, otherwise pick dm-neevash-deven, dm-alice-bob, or first channel
                if !self.channels.iter().any(|c| c.id == self.active_channel_id)
                    && let Some(first) = last_channel()
                        .and_then(|id| self.channels.iter().find(|c| c.id == id))
                        .or_else(|| self.channels.iter().find(|c| c.id == "dm-neevash-deven"))
                        .or_else(|| self.channels.iter().find(|c| c.id == "dm-alice-bob"))
                        .or_else(|| self.channels.first())
                {
                    self.active_channel_id = first.id.clone();
                    self.nav_history = vec![first.id.clone()];
                    self.nav_cursor = 0;
                }
                self.sync_composer_placeholder(cx);
                self.feed_scroll.scroll_to_bottom();
                // Ask for the history of the channel shown on startup.
                if !self.active_channel_id.is_empty() {
                    self.backend.send(BackendCommand::SelectChannel {
                        channel_id: self.active_channel_id.clone(),
                    });
                }
            }
            BackendUpdate::ChannelHistoryLoaded {
                channel_id,
                mut messages,
            } => {
                // An answer asked before the jump must not replace its window.
                if self.lists.is_anchored(&channel_id) {
                    return;
                }
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    let grew = messages.last().map(|m| &m.id)
                        != ch.messages.iter().rev().find(|m| !m.pending).map(|m| &m.id);
                    // Keep optimistic messages that Slack has not returned yet.
                    let pending: Vec<_> = ch
                        .messages
                        .drain(..)
                        .filter(|p| {
                            p.pending
                                && !messages
                                    .iter()
                                    .any(|m| m.user_id == p.user_id && m.text == p.text)
                        })
                        .collect();
                    messages.extend(pending);
                    ch.messages = messages;
                    if grew && channel_id == self.active_channel_id {
                        self.feed_scroll.scroll_to_bottom();
                    }
                }
                if channel_id == self.active_channel_id {
                    self.mark_active_read();
                }
                // A later successful refresh clears a transient refresh error only.
                if self
                    .status_error
                    .as_ref()
                    .is_some_and(|e| e.starts_with("Refresh failed"))
                {
                    self.status_error = None;
                }
            }
            BackendUpdate::MessageReceived {
                channel_id,
                message,
            } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    let from_other_user = message.user_id != self.current_user_id;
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
                        if from_other_user {
                            ch.unread_count = ch.unread_count.saturating_add(1);
                            if ch.kind == ChannelKind::Dm {
                                ch.mention_count = ch.mention_count.saturating_add(1);
                            }
                        }
                    } else if self.lists.anchor.is_none() {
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
                self.follow_own_presence();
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
                if self
                    .status_error
                    .as_ref()
                    .is_some_and(|e| e.starts_with("Huddle à confirmer"))
                {
                    self.status_error = None;
                }
                self.active_huddle = Some(snap);
            }
            BackendUpdate::HuddleLeft => {
                self.active_huddle = None;
                if self.right_pane == RightPane::Huddle {
                    self.right_pane = RightPane::None;
                }
            }
            // Only a redraw is needed.
            BackendUpdate::AvatarsLoaded => {}
            BackendUpdate::Snoozed(snoozed) => self.snoozed = snoozed,
            BackendUpdate::OpenConversation(id) => self.select_channel(id, cx),
            BackendUpdate::Calls {
                calls,
                scanned,
                total,
                failed,
                error,
            } => {
                self.calls.loading = false;
                self.calls.history = Some(crate::calls_view::History {
                    calls,
                    scanned,
                    total,
                    failed,
                    error,
                    at: Instant::now(),
                });
            }
            BackendUpdate::Own(update) => {
                self.apply_own_update(update, cx);
                self.follow_own_presence();
            }
            BackendUpdate::DmActivity(latest) => self.dm_latest.extend(latest),
            BackendUpdate::DmPreview {
                channel_id,
                latest,
                preview,
            } => {
                self.dms.previews.insert(channel_id, (latest, preview));
            }
            BackendUpdate::DmPaused(states) => self.dms.set_paused(states),
            BackendUpdate::Activity(feed) => self.activity.set_feed(feed),
            BackendUpdate::Unreads(counts) => {
                for count in counts {
                    self.latest.insert(count.channel_id.clone(), count.latest);
                    let seen = self.sees_latest() && count.channel_id == self.active_channel_id;
                    if let Some(ch) = self.channels.iter_mut().find(|c| c.id == count.channel_id) {
                        (ch.unread_count, ch.mention_count) =
                            if seen { (0, 0) } else { (count.unread, count.mentions) };
                    }
                }
            }
            BackendUpdate::Threads(update) => self.apply_threads(update, cx),
            BackendUpdate::CustomEmojis(names) => self.custom_emojis = names,
            BackendUpdate::SlashCommands(commands) => self.slash_commands = commands,
            BackendUpdate::Panel { kind, rows } => {
                if self.panel_kind == Some(kind) {
                    self.panel.1 = Some(rows);
                }
            }
            BackendUpdate::OpenUrl(url) => cx.open_url(&url),
            BackendUpdate::Directory(update) => self.directory_update(update),
            BackendUpdate::ImageReady { url, path } => self.picture_ready(url, path, cx),
            BackendUpdate::Downloaded { path } => {
                self.schedule_note = Some("Fichier dans Téléchargements".into());
                cx.reveal_path(&path);
            }
            BackendUpdate::Saved(update) => self.saved_update(update, cx),
            BackendUpdate::Files(update) => self.files_update(update),
            BackendUpdate::AudioReady { url, path } => self.clip_downloaded(url, &path, cx),
            BackendUpdate::VideoReady { url, path } => match self.pending_video.take() {
                Some((asked, true)) if asked == url => {
                    self.schedule_note = None;
                    self.play_inline(url, crate::inline_player::Source::File(path), cx);
                }
                Some((asked, false)) if asked == url => self.play_video(&path),
                other => self.pending_video = other,
            },
            BackendUpdate::UploadDone { path } => self.upload_done(&path),
            BackendUpdate::UploadFailed {
                channel_id,
                paths,
                comment,
            } => self.upload_failed(&channel_id, paths, comment, cx),
            BackendUpdate::Sections(sections) => self.set_sections(sections),
            BackendUpdate::NotifyPrefs(prefs) => self.notify_prefs = Some(prefs),
            BackendUpdate::ChannelRemoved { channel_id } => {
                self.remove_channel(&channel_id, cx)
            }
            BackendUpdate::Filed {
                channel_id,
                section_id,
            } => self.moved(&channel_id, Some(section_id)),
            BackendUpdate::Moved { channel_id } => self.moved(&channel_id, None),
            BackendUpdate::MoveFailed {
                channel_id,
                star_done,
            } => self.move_failed(&channel_id, star_done),
            BackendUpdate::Notice(note) => self.schedule_note = Some(note),
            BackendUpdate::OpenChannel(channel) => {
                let id = channel.id.clone();
                if !self.channels.iter().any(|c| c.id == id) {
                    self.channels.push(*channel);
                }
                self.select_channel(id, cx);
            }
            BackendUpdate::Outbox(update) => {
                let listed = matches!(update, fast_slack_core::OutboxUpdate::Drafts(_));
                self.outbox.apply(update);
                // Just launched: the list may arrive after the conversation.
                if listed {
                    self.fill_from_draft(cx);
                }
                // The band says it better than the note.
                if listed
                    && self.schedule_note.as_ref().is_some_and(|n| n.starts_with("Message programmé"))
                    && self.scheduled_band(cx).is_some()
                {
                    self.schedule_note = None;
                }
            }
            BackendUpdate::Scheduled(at) => {
                use chrono::TimeZone;
                if let Some(text) = self.pending_schedule.take()
                    && self.composer_input.read(cx).value().trim() == text
                {
                    self.composer_input.update(cx, |input, cx| input.clear(cx));
                }
                self.schedule_note = chrono::Local
                    .timestamp_opt(at, 0)
                    .single()
                    .map(|t| format!("Message programmé le {}", t.format("%d/%m à %H:%M")));
            }
            BackendUpdate::LinkUnfurled { url, preview } => {
                self.draft_previews.insert(url, preview.map(|p| *p));
            }
            BackendUpdate::SearchResults { channel_id, query, hits } => {
                if let Some((asked, found)) = &mut self.search_results
                    && *asked == channel_id
                    && query == self.search_pane.sent
                {
                    *found = Some(hits);
                }
            }
            BackendUpdate::MessageDeleted {
                channel_id,
                message_id,
            } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.messages.retain(|m| m.id != message_id);
                    for replies in ch.threads.values_mut() {
                        replies.retain(|m| m.id != message_id);
                    }
                }
            }
            BackendUpdate::WorkspaceLoaded { name, domain } => {
                // One real workspace replaces the demo ones. The id stays, since
                // channels are filtered on it.
                self.workspaces.truncate(1);
                if let Some(ws) = self.workspaces.first_mut() {
                    ws.short_name = name
                        .split_whitespace()
                        .filter_map(|w| w.chars().next())
                        .take(2)
                        .collect::<String>()
                        .to_uppercase();
                    ws.name = name;
                    ws.domain = domain;
                }
            }
            BackendUpdate::Error(err) => {
                if matches!(self.search_results, Some((_, None))) {
                    self.search_results = None;
                }
                self.pending_schedule = None;
                self.files_error(&err);
                self.status_error = Some(err);
            }
        }
        cx.notify();
    }

    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        // Light or dark only: the dark theme chosen in the menu comes back.
        let preset = if self.theme.is_dark {
            self.dark_preset = self.theme.preset;
            crate::theme::ThemePreset::AubergineLight
        } else {
            self.dark_preset
        };
        self.set_theme(preset, cx);
    }

    /// Deletes one of your own messages on Slack, after a confirmation.
    pub fn delete_message(
        &mut self,
        message_id: String,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let channel_id = self.active_channel_id.clone();
        let answer = window.prompt(
            gpui::PromptLevel::Warning,
            "Supprimer ce message ?",
            Some("Il sera supprimé de Slack pour tout le monde. Action définitive."),
            &["Supprimer", "Annuler"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            let _ = this.update(cx, |this, _| {
                this.backend.send(BackendCommand::DeleteMessage {
                    channel_id,
                    message_id,
                });
            });
        })
        .detach();
    }

    pub fn copy_channel_link(&mut self, cx: &mut Context<Self>) {
        let link = self.channel_link(&self.active_channel_id);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(link));
    }

    pub fn channel_link(&self, channel_id: &str) -> String {
        let domain = &self.active_workspace().domain;
        let host = if domain.contains('.') {
            domain.clone()
        } else {
            format!("{domain}.slack.com")
        };
        format!("https://{host}/archives/{channel_id}")
    }

    /// Schedules what is written in the composer.
    pub fn schedule_message(&mut self, post_at: i64, cx: &mut Context<Self>) {
        self.schedule_menu_open = false;
        let text = self.composer_input.read(cx).value().trim().to_string();
        if !text.is_empty() {
            // Cleared only once Slack accepts, so a failure loses nothing.
            self.pending_schedule = Some(text.clone());
            self.backend.send(BackendCommand::ScheduleMessage {
                channel_id: self.active_channel_id.clone(),
                text,
                post_at,
            });
        }
        cx.notify();
    }

    pub fn set_theme(&mut self, preset: crate::theme::ThemePreset, cx: &mut Context<Self>) {
        self.theme = SlackTheme::from_preset(preset);
        let t = self.theme;
        for inp in [
            &self.composer_input,
            &self.thread_input,
            &self.emoji_input,
            &self.activity.filter,
            &self.section_input,
            &self.canvas_input,
            &self.switcher_input,
            &self.outbox.input,
            &self.dms.search,
        ] {
            inp.update(cx, |i, cx| {
                i.set_colors(t.text_primary, t.text_muted, t.link_blue, cx);
            });
        }
        self.recolor_thread_inputs(cx);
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

    pub fn current_user_profile(&self) -> Cow<'_, UserProfile> {
        self.users
            .get(&self.current_user_id)
            .map(Cow::Borrowed)
            .unwrap_or_else(|| Cow::Owned(UserProfile::fallback(&self.current_user_id)))
    }

    /// Follows the focus of the window, to know what the user can see.
    pub fn watch_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.window_active = window.is_window_active();
        cx.observe_window_activation(window, |this, window, cx| {
            this.window_active = window.is_window_active();
            this.mark_active_read();
            cx.notify();
        })
        .detach();
    }

    /// Marks the open conversation as read up to its last message, if the
    /// user is looking at it.
    fn mark_active_read(&mut self) {
        if !self.sees_latest() {
            return;
        }
        let Some(ch) = self.channels.iter_mut().find(|c| c.id == self.active_channel_id) else {
            return;
        };
        (ch.unread_count, ch.mention_count) = (0, 0);
        if let Some(last) = ch.messages.iter().rev().find(|m| !m.pending) {
            self.backend.send(BackendCommand::MarkRead {
                channel_id: ch.id.clone(),
                ts: last.id.clone(),
            });
        }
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

    /// The latest messages of the open conversation are on screen.
    fn sees_latest(&self) -> bool {
        self.window_active
            && self.active_nav != NavTab::Lists
            && self.active_nav != NavTab::Files
            && self.lists.anchor.is_none()
            && !self.calls.open
            && !self.threads.open
            && !self.outbox.open
    }

    pub fn select_channel(&mut self, channel_id: String, cx: &mut Context<Self>) {
        self.outbox.open = false;
        self.calls.open = false;
        self.threads.open = false;
        // The list view has no conversation to show it in.
        if self.active_nav == NavTab::Lists {
            self.active_nav = NavTab::Home;
        }
        self.drop_window();
        let anchor = self.lists.take_jump(&channel_id);
        if anchor.is_some()
            && let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id)
        {
            ch.messages.clear();
        }
        // "Fichiers" and "Répertoires" show no conversation: leave them.
        if matches!(self.active_nav, NavTab::Files | NavTab::Directory) {
            self.active_nav = NavTab::Home;
        }
        if self.active_channel_id != channel_id {
            self.active_channel_id = channel_id.clone();
            remember_channel(&channel_id);
            self.channel_menu_open = false;
            self.schedule_menu_open = false;
            self.bell_menu_open = false;
            self.add_menu_open = false;
            self.section_menu_open = false;
            self.cancel_editing(cx);
            self.nav_history.truncate(self.nav_cursor + 1);
            self.nav_history.push(channel_id.clone());
            self.nav_cursor = self.nav_history.len().saturating_sub(1);
            if matches!(self.right_pane, RightPane::Thread(_) | RightPane::Search) {
                self.right_pane = RightPane::None;
            }
        }
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            (ch.unread_count, ch.mention_count) = (0, 0);
            self.active_workspace_id = ch.workspace_id.clone();
        }
        match anchor {
            Some(ts) => self.backend.send(BackendCommand::SelectChannelAt { channel_id, ts }),
            None => {
                self.backend.send(BackendCommand::SelectChannel { channel_id });
                self.feed_scroll.scroll_to_bottom();
            }
        }
        self.sync_composer_placeholder(cx);
        self.sync_submit_empty(cx);
        cx.notify();
    }

    pub fn navigate_back(&mut self, cx: &mut Context<Self>) {
        if self.nav_cursor > 0 {
            self.nav_cursor -= 1;
            self.apply_nav_cursor(cx);
        }
    }

    pub fn navigate_forward(&mut self, cx: &mut Context<Self>) {
        if self.nav_cursor + 1 < self.nav_history.len() {
            self.nav_cursor += 1;
            self.apply_nav_cursor(cx);
        }
    }

    fn apply_nav_cursor(&mut self, cx: &mut Context<Self>) {
        if let Some(cid) = self.nav_history.get(self.nav_cursor).cloned() {
            self.outbox.open = false;
            self.calls.open = false;
            self.threads.open = false;
            self.active_channel_id = cid.clone();
            self.drop_window();
            self.lists.clear_jump();
            if self.active_nav == NavTab::Lists {
                self.active_nav = NavTab::Home;
            }
            if matches!(self.right_pane, RightPane::Thread(_) | RightPane::Search) {
                self.right_pane = RightPane::None;
            }
            if let Some(ch) = self.channels.iter_mut().find(|c| c.id == cid) {
                (ch.unread_count, ch.mention_count) = (0, 0);
                self.active_workspace_id = ch.workspace_id.clone();
            }
            self.backend.send(BackendCommand::SelectChannel { channel_id: cid });
            self.sync_composer_placeholder(cx);
            self.feed_scroll.scroll_to_bottom();
            cx.notify();
        }
    }

    pub fn switch_profile(&mut self, user_id: String, cx: &mut Context<Self>) {
        self.profile_menu_open = false;
        if user_id == self.current_user_id {
            return;
        }
        self.current_user_id = user_id.clone();
        self.connection_id = None;
        self.unsent.clear();
        self.saved_drafts.clear();
        self.composer_channel.clear();
        self.channels.clear();
        self.calls = Default::default();
        self.typing_users.clear();
        self.active_huddle = None;
        self.backend.send(BackendCommand::Connect { user_id });
        cx.notify();
    }

    fn sync_composer_placeholder(&mut self, cx: &mut Context<Self>) {
        self.open_draft(cx);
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

    pub fn open_quick_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quick_switcher_open = true;
        self.switcher_selected = 0;
        self.switcher_scroll.scroll_to_item(0);
        self.switcher_asked.clear();
        self.ask_switcher_rows("");
        let fh = self.switcher_input.read(cx).focus_handle(cx);
        window.focus(&fh);
        cx.notify();
    }

    pub fn close_quick_switcher(&mut self, cx: &mut Context<Self>) {
        self.quick_switcher_open = false;
        self.switcher_input.update(cx, |inp, cx| inp.clear(cx));
        cx.notify();
    }

    pub fn toggle_active_channel_star(&mut self, cx: &mut Context<Self>) {
        use fast_slack_core::Place;
        let Some(starred) = self.active_channel().map(|c| c.starred) else {
            return;
        };
        let target = if starred { Place::Default } else { Place::Favorites };
        self.move_to(target, cx);
    }

    pub fn toggle_canvas_pane(&mut self, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        self.act(Action::Canvas { channel_id });
        cx.notify();
    }

    /// What Enter and the send button both do: save the message being
    /// edited, or send a new one.
    pub fn submit_composer(&mut self, text: String, cx: &mut Context<Self>) {
        match self.editing.take() {
            Some((channel_id, message_id)) => {
                self.act(Action::Edit {
                    channel_id,
                    message_id,
                    text,
                });
                self.restore_draft(cx);
                cx.notify();
            }
            None if !self.pending_here().is_empty() => self.send_files(text, cx),
            None if !text.is_empty() => self.send_channel_message(text, cx),
            None => {}
        }
        self.refused_previews.clear();
    }

    pub fn send_channel_message(&mut self, text: String, cx: &mut Context<Self>) {
        self.leave_anchor(cx);
        let channel_id = self.active_channel_id.clone();
        let optimistic = self.make_optimistic_message(&channel_id, &text, None);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64());
        self.dm_latest.insert(channel_id.clone(), now);

        // Instant optimistic echo for sub-8ms perceived latency
        self.schedule_note = None;
        // A command is not a message: no echo.
        if !text.starts_with('/')
            && let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id)
        {
            ch.messages.push(optimistic);
        }

        self.backend.send(BackendCommand::SendTyping {
            channel_id: channel_id.clone(),
            is_typing: false,
        });
        self.refuse_previews(&channel_id, &text);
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
        let optimistic =
            self.make_optimistic_message(&channel_id, &text, Some(parent_id.clone()));

        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            ch.threads
                .entry(parent_id.clone())
                .or_default()
                .push(optimistic);
        }

        self.backend.send(BackendCommand::SendMessage {
            channel_id,
            text,
            parent_id: Some(parent_id),
        });
        cx.notify();
    }

    pub fn make_optimistic_message(
        &self,
        channel_id: &str,
        text: &str,
        parent_id: Option<String>,
    ) -> SlackMessage {
        let me = self.current_user_profile();
        let prefix = if parent_id.is_some() {
            "pending-reply"
        } else {
            "pending"
        };
        SlackMessage {
            id: format!(
                "{prefix}-{}",
                chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
            ),
            channel_id: channel_id.to_string(),
            user_id: me.id.clone(),
            author_name: me.name.clone(),
            author_initials: me.initials.clone(),
            author_color: me.avatar_color,
            text: text.to_string(),
            timestamp_iso: chrono::Utc::now().to_rfc3339(),
            display_time: chrono::Local::now().format("%-I:%M %p").to_string(),
            date_label: "Today".into(),
            parent_id,
            reply_count: 0,
            reactions: Vec::new(),
            pending: true,
            previews: Vec::new(),
            edited: false,
        }
    }

    pub fn open_thread(&mut self, parent_message_id: String, cx: &mut Context<Self>) {
        // A reply has no thread of its own: stay in its parent's.
        let parent_message_id = self
            .active_channel()
            .and_then(|ch| {
                ch.threads.iter().find_map(|(parent, replies)| {
                    replies
                        .iter()
                        .any(|m| m.id == parent_message_id)
                        .then(|| parent.clone())
                })
            })
            .unwrap_or(parent_message_id);
        if self.right_pane != RightPane::Thread(parent_message_id.clone()) {
            self.thread_input.update(cx, |input, cx| input.clear(cx));
        }
        let channel_id = self.active_channel_id.clone();
        self.calls.open = false;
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
        if self.is_self_dm(&channel_id) {
            return;
        }
        if let Some(h) = &self.active_huddle
            && h.channel_id == channel_id
        {
            self.backend.send(BackendCommand::LeaveHuddle);
            return;
        }
        self.calls.open = false;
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

    fn handle_global_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = &event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if self.files_key(key, mods.platform, window, cx) {
            cx.stop_propagation();
            return;
        }
        if mods.platform
            && key == "c"
            && let Some(text) = crate::selectable::selected_text(cx)
        {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            cx.stop_propagation();
            return;
        }
        if mods.platform {
            match key {
                "k" => {
                    if self.quick_switcher_open {
                        self.close_quick_switcher(cx);
                    } else {
                        self.open_quick_switcher(window, cx);
                    }
                    cx.stop_propagation();
                }
                "n" => {
                    self.create_shortcut(mods.shift, window, cx);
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
                "," => {
                    self.open_profile_side(crate::profile_menu::Side::Preferences, window, cx);
                    cx.stop_propagation();
                }
                "j" if mods.shift => {
                    self.open_profile_side(crate::profile_menu::Side::Downloads, window, cx);
                    cx.stop_propagation();
                }
                _ => {}
            }
        } else if key == "escape" {
            // The menu closes alone: an edit in progress stays.
            if self.context_menu.is_some() {
                self.close_context_menu(window, cx);
                return;
            }
            if self.quick_switcher_open {
                self.close_quick_switcher(cx);
            }
            self.workspace_menu_open = false;
            self.profile_menu_open = false;
            self.create = Default::default();
            self.channel_menu_open = false;
            self.bell_menu_open = false;
            self.add_menu_open = false;
            self.section_menu_open = false;
            self.cancel_editing(cx);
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
}

impl Focusable for SlackApp {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SlackApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.record_frame_timing(window, cx);
        if !cx.has_active_drag() {
            self.dragging = None;
        }
        if let Some(focus) = self.restore_focus.take() {
            window.focus(&focus);
        }
        if std::mem::take(&mut self.profile.refocus) {
            window.focus(&self.focus_handle);
        }
        let t = self.theme;
        self.inline_begin();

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
                            // Sidebar, conversation and right pane of the current view
                            .children(self.render_main_view(window, cx)),
                    ),
            )
            // Popovers & overlays
            .when(self.workspace_menu_open, |d| {
                d.child(self.render_workspace_popover(cx))
            })
            .when(self.profile_menu_open, |d| {
                let max_height = window.viewport_size().height - px(48.0);
                d.child(self.render_profile_menu(max_height, cx))
            })
            .when(self.create.open, |d| d.child(self.render_create_menu(cx)))
            .when(self.quick_switcher_open, |d| {
                d.child(self.render_quick_switcher(cx))
            })
            .when(self.context_menu.is_some(), |d| {
                d.child(gpui::deferred(self.render_context_menu(window, cx)))
            })
            .when(self.emoji_picker.is_some(), |d| {
                d.child(gpui::deferred(self.render_emoji_picker(cx)))
            })
            .children(self.file_overlays(window, cx))
            .children(self.schedule_overlay(cx).map(gpui::deferred))
            .children(self.focus_panel(cx).map(gpui::deferred))
            .children(self.mcp_help.map(|copied| self.render_mcp_help(copied, cx)))
            .child(self.inline_end())
    }
}
