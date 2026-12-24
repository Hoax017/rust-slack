//! The "Fichiers" rail view: its own side column and the list of files.
use crate::app::{NavTab, RightPane, SlackApp};
use crate::components::{icon_btn, mono_icon};
use crate::text_input::{SlackTextInput, TextInputEvent};
use chrono::{DateTime, Datelike, Local, NaiveDate};
use fast_slack_core::{Action, ChannelKind, FileAttachment, FilesRequest, FilesUpdate, HubFile};
use gpui::{
    AnyElement, ClipboardItem, Context, Entity, Focusable, FontWeight, ObjectFit, SharedString,
    Window, deferred, div, img, prelude::*, px, rgb,
};
use std::path::{Path, PathBuf};

const RECENT_MAX: usize = 50;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    All,
    Canvases,
    Lists,
    Recent,
    Starred,
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Self::All => "Tous les fichiers",
            Self::Canvases => "Canevas",
            Self::Lists => "Listes",
            Self::Recent => "Récemment consulté(es)",
            Self::Starred => "Starred",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Owner {
    #[default]
    All,
    Mine,
    Others,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Sort {
    #[default]
    Newest,
    Oldest,
    Name,
}

impl Sort {
    const ALL: [Self; 3] = [Self::Newest, Self::Oldest, Self::Name];

    fn label(self) -> &'static str {
        match self {
            Self::Newest => "Plus récents",
            Self::Oldest => "Plus anciens",
            Self::Name => "Nom (A-Z)",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum TypeFilter {
    #[default]
    Any,
    Images,
    Pdfs,
    Gdocs,
    Snippets,
    Canvases,
    Zips,
}

impl TypeFilter {
    const ALL: [Self; 7] = [
        Self::Any,
        Self::Images,
        Self::Pdfs,
        Self::Gdocs,
        Self::Snippets,
        Self::Canvases,
        Self::Zips,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Any => "Tous les types",
            Self::Images => "Images",
            Self::Pdfs => "PDF",
            Self::Gdocs => "Documents Google",
            Self::Snippets => "Extraits",
            Self::Canvases => "Canevas",
            Self::Zips => "Archives ZIP",
        }
    }

    /// Value of `types` in `files.list`.
    fn api(self) -> Option<&'static str> {
        match self {
            Self::Any => None,
            Self::Images => Some("images"),
            Self::Pdfs => Some("pdfs"),
            Self::Gdocs => Some("gdocs"),
            Self::Snippets => Some("snippets"),
            Self::Canvases => Some("spaces"),
            Self::Zips => Some("zips"),
        }
    }

    fn matches_type(self, filetype: &str) -> bool {
        matches!(
            filetype,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "heic"
        )
    }

    /// For the lists Slack cannot filter itself.
    fn matches(self, f: &HubFile) -> bool {
        let t = f.filetype.as_str();
        match self {
            Self::Any => true,
            Self::Images => self.matches_type(t),
            Self::Pdfs => t == "pdf",
            Self::Gdocs => matches!(t, "gdoc" | "gsheet" | "gpres" | "gdraw"),
            Self::Snippets => f.kind.eq_ignore_ascii_case("snippet"),
            Self::Canvases => f.is_canvas(),
            Self::Zips => t == "zip",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Menu {
    #[default]
    Closed,
    New,
    /// Choosing the conversation a file will be sent to.
    Destination,
    Types,
    Sorts,
    Row(String),
}

#[derive(Default)]
pub struct FilesState {
    section: Section,
    owner: Owner,
    types: TypeFilter,
    sort: Sort,
    menu: Menu,
    /// Submitted search, empty when there is none.
    query: String,
    search: Option<Entity<SlackTextInput>>,
    destination: Option<Entity<SlackTextInput>>,
    /// Answers to the current request.
    files: Vec<HubFile>,
    next: Option<u32>,
    loading: bool,
    error: Option<String>,
    generation: u64,
    recent: Vec<HubFile>,
}

fn recent_file() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(Path::new(&home).join("Library/Application Support/Fast Slack/recent_files.json"))
}

fn load_recent(path: &Path) -> Vec<HubFile> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Puts `file` first, keeping what was already known about it.
fn push_recent(list: &mut Vec<HubFile>, mut file: HubFile) {
    if let Some(i) = list.iter().position(|f| f.id == file.id) {
        let old = list.remove(i);
        // A file opened from a message says less than one from the list.
        if file.created == 0 {
            file = old;
        }
    }
    list.insert(0, file);
    list.truncate(RECENT_MAX);
}

fn save_recent(path: &Path, list: &[HubFile]) {
    // Losing it only empties "Récemment consulté(es)".
    if let Some(dir) = path.parent()
        && let Ok(bytes) = serde_json::to_vec(list)
    {
        let _ = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(path, bytes));
    }
}

/// What a message's attachment says of itself; the ids are in its permalink,
/// `https://team.slack.com/files/<user>/<file>/<name>`.
fn from_attachment(file: &FileAttachment) -> Option<HubFile> {
    let mut parts = file.permalink.split("/files/").nth(1)?.split('/');
    let (user, id) = (parts.next()?, parts.next()?);
    let extension = file.name.rsplit_once('.').map_or("", |(_, e)| e);
    let filetype = extension.to_lowercase();
    let image = TypeFilter::Images.matches_type(&filetype);
    Some(HubFile {
        thumb: if image {
            file.thumb.clone()
        } else {
            String::new()
        },
        id: id.to_string(),
        name: file.name.clone(),
        filetype,
        kind: file.kind.clone(),
        user: user.to_string(),
        permalink: file.permalink.clone(),
        download: file.download.clone(),
        ..Default::default()
    })
}

pub(crate) fn date_label(day: NaiveDate, today: NaiveDate) -> String {
    const MONTHS: [&str; 12] = [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ];
    match (today - day).num_days() {
        0 => "Aujourd'hui".into(),
        1 => "Hier".into(),
        _ => {
            let month = MONTHS[day.month0() as usize];
            if day.year() == today.year() {
                format!("{} {month}", day.day())
            } else {
                format!("{} {month} {}", day.day(), day.year())
            }
        }
    }
}

/// The colour of a file's square.
pub(crate) fn type_color(f: &HubFile) -> u32 {
    if f.is_canvas() {
        return 0x1264A3;
    }
    if f.is_list() {
        return 0xC9820E;
    }
    match f.filetype.as_str() {
        "pdf" => 0xD72B3F,
        "doc" | "docx" | "gdoc" | "odt" => 0x2B6CB0,
        "xls" | "xlsx" | "csv" | "gsheet" | "ods" => 0x1E7F4F,
        "ppt" | "pptx" | "gpres" | "key" => 0xD9631E,
        "mp4" | "mov" | "webm" | "mp3" | "m4a" | "wav" => 0x7C3085,
        _ => 0x5B5F66,
    }
}

/// A title may lack the extension the saved file needs.
fn download_name(file: &HubFile) -> String {
    let extension = file
        .download
        .rsplit_once('/')
        .and_then(|(_, last)| last.rsplit_once('.'))
        .map(|(_, e)| e)
        .filter(|e| e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric()));
    match extension {
        Some(e)
            if !file
                .name
                .to_lowercase()
                .ends_with(&format!(".{}", e.to_lowercase())) =>
        {
            format!("{}.{e}", file.name)
        }
        _ => file.name.clone(),
    }
}

impl SlackApp {
    pub fn open_files_view(&mut self, cx: &mut Context<Self>) {
        let t = self.theme;
        if self.files.search.is_none() {
            self.create_files_inputs(cx);
        }
        for input in [&self.files.search, &self.files.destination]
            .into_iter()
            .flatten()
        {
            input.update(cx, |i, cx| {
                i.set_colors(t.text_primary, t.text_muted, t.link_blue, cx)
            });
        }
        if let Some(path) = recent_file() {
            self.files.recent = load_recent(&path);
        }
        // Their previews are only on disk until the temporary folder is emptied.
        let urls: Vec<String> = self
            .files
            .recent
            .iter()
            .map(|f| f.thumb.clone())
            .filter(|url| !url.is_empty())
            .collect();
        if !urls.is_empty() {
            self.act(Action::Files(FilesRequest::Thumbs { urls }));
        }
        self.files.menu = Menu::Closed;
        self.schedule_note = None;
        self.reload_files(cx);
    }

    fn create_files_inputs(&mut self, cx: &mut Context<Self>) {
        let search = cx.new(|cx| SlackTextInput::new("Rechercher des fichiers", false, cx));
        cx.subscribe(
            &search,
            |this: &mut Self, input, event: &TextInputEvent, cx| {
                match event {
                    TextInputEvent::Submitted(text) => {
                        let text = text.clone();
                        this.files.query = text.trim().to_string();
                        // Submitting empties the field: put the search back.
                        input.update(cx, |i, cx| i.insert_str(&text, cx));
                        this.reload_files(cx);
                    }
                    TextInputEvent::Changed(text) if text.is_empty() => this.clear_search(cx),
                    TextInputEvent::Changed(_) => {}
                    TextInputEvent::Escape => {
                        input.update(cx, |i, cx| i.clear(cx));
                        this.clear_search(cx);
                    }
                }
            },
        )
        .detach();
        let destination = cx.new(|cx| SlackTextInput::new("Canal ou personne…", false, cx));
        cx.subscribe(
            &destination,
            |this: &mut Self, _, event: &TextInputEvent, cx| {
                if matches!(event, TextInputEvent::Escape) {
                    this.files.menu = Menu::Closed;
                }
                cx.notify();
            },
        )
        .detach();
        self.files.search = Some(search);
        self.files.destination = Some(destination);
    }

    fn clear_search(&mut self, cx: &mut Context<Self>) {
        if !self.files.query.is_empty() {
            self.files.query.clear();
            self.reload_files(cx);
        }
    }

    /// Asks for the first page of what the view now shows.
    fn reload_files(&mut self, cx: &mut Context<Self>) {
        self.files.generation += 1;
        self.files.files.clear();
        self.files.next = None;
        self.files.error = None;
        // The recent files are kept here, not asked for.
        self.files.loading = self.files.section != Section::Recent;
        if self.files.loading {
            self.request_files(1);
        }
        cx.notify();
    }

    fn request_files(&mut self, page: u32) {
        let state = &self.files;
        let generation = state.generation;
        let request = match state.section {
            Section::Recent => return,
            Section::Starred => FilesRequest::Starred { generation, page },
            _ if !state.query.is_empty() => FilesRequest::Search {
                generation,
                page,
                query: state.query.clone(),
                oldest_first: state.sort == Sort::Oldest,
            },
            section => FilesRequest::List {
                generation,
                page,
                user: (state.owner == Owner::Mine).then(|| self.current_user_id.clone()),
                types: match section {
                    Section::Canvases => Some("spaces"),
                    Section::Lists => Some("lists"),
                    _ => state.types.api(),
                },
            },
        };
        self.act(Action::Files(request));
    }

    pub fn files_update(&mut self, update: FilesUpdate) {
        if let FilesUpdate::Conversation { channel_id, files } = update {
            if self.conv_files.channel_id == channel_id {
                self.conv_files.files = Some(files);
            }
            return;
        }
        let state = &mut self.files;
        match update {
            FilesUpdate::Conversation { .. } => {}
            FilesUpdate::Loaded {
                generation,
                files,
                next,
            } if generation == state.generation => {
                for file in files {
                    if !state.files.iter().any(|f| f.id == file.id) {
                        state.files.push(file);
                    }
                }
                state.next = next;
                state.loading = false;
            }
            FilesUpdate::Failed {
                generation,
                message,
            } if generation == state.generation => {
                state.error = Some(message);
                state.loading = false;
            }
            FilesUpdate::StarFailed {
                file_id,
                starred,
                message,
            } => {
                self.set_star_shown(&file_id, !starred);
                self.status_error = Some(format!("Étoile : {message}"));
            }
            // An answer to a request that was replaced.
            FilesUpdate::Loaded { .. } | FilesUpdate::Failed { .. } => {}
        }
    }

    fn set_star_shown(&mut self, file_id: &str, starred: bool) {
        let state = &mut self.files;
        for f in state.files.iter_mut().chain(state.recent.iter_mut()) {
            if f.id == file_id {
                f.starred = starred;
            }
        }
        if let Some(path) = recent_file()
            && state.recent.iter().any(|f| f.id == file_id)
        {
            save_recent(&path, &state.recent);
        }
    }

    fn toggle_file_star(&mut self, file: &HubFile, cx: &mut Context<Self>) {
        let starred = !file.starred;
        self.set_star_shown(&file.id, starred);
        self.act(Action::Files(FilesRequest::SetStar {
            file_id: file.id.clone(),
            starred,
        }));
        cx.notify();
    }

    fn remember_file(&mut self, file: HubFile) {
        let Some(path) = recent_file() else { return };
        let mut list = load_recent(&path);
        push_recent(&mut list, file);
        save_recent(&path, &list);
        self.files.recent = list;
    }

    /// A file opened from a message counts as looked at too.
    pub fn remember_attachment(&mut self, file: &FileAttachment) {
        if let Some(file) = from_attachment(file) {
            self.remember_file(file);
        }
    }

    pub(crate) fn open_file(&mut self, file: HubFile, cx: &mut Context<Self>) {
        if !file.permalink.starts_with("https://") {
            return;
        }
        cx.open_url(&file.permalink);
        self.remember_file(file);
        cx.notify();
    }

    fn visible_files(&self) -> Vec<HubFile> {
        let state = &self.files;
        let section = state.section;
        let query = state.query.to_lowercase();
        let me = self.current_user_id.as_str();
        // These two are filtered here: Slack is never asked to search them.
        let local = matches!(section, Section::Recent | Section::Starred);
        let source = match section {
            Section::Recent => &state.recent,
            _ => &state.files,
        };
        let mut files: Vec<HubFile> = source
            .iter()
            .filter(|f| match state.owner {
                Owner::All => true,
                Owner::Mine => f.user == me,
                Owner::Others => f.user != me,
            })
            .filter(|f| match section {
                Section::Canvases => f.is_canvas(),
                Section::Lists => f.is_list(),
                Section::Starred => f.starred && state.types.matches(f),
                Section::Recent => state.types.matches(f),
                // `files.list` already filtered by type; a search did not.
                Section::All => query.is_empty() || state.types.matches(f),
            })
            .filter(|f| !local || f.name.to_lowercase().contains(&query))
            .cloned()
            .collect();
        match state.sort {
            // "Récemment consulté(es)" is in the order of consultation.
            Sort::Newest if section == Section::Recent => {}
            Sort::Newest => files.sort_by_key(|f| std::cmp::Reverse(f.created)),
            Sort::Oldest => files.sort_by_key(|f| f.created),
            Sort::Name => files.sort_by_key(|f| f.name.to_lowercase()),
        }
        files
    }

    pub fn render_files_view(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut parts = vec![
            self.render_files_sidebar(cx).into_any_element(),
            self.render_files_main(cx).into_any_element(),
        ];
        if self.right_pane == RightPane::Huddle {
            parts.push(self.render_right_pane(cx).into_any_element());
        }
        parts
    }

    fn open_files_menu(&mut self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) {
        // The click must not reach the view, which closes menus.
        cx.stop_propagation();
        self.files.menu = if self.files.menu == menu {
            Menu::Closed
        } else {
            menu
        };
        if self.files.menu == Menu::Destination
            && let Some(input) = &self.files.destination
        {
            input.update(cx, |i, cx| i.clear(cx));
            window.focus(&input.read(cx).focus_handle(cx));
        }
        cx.notify();
    }

    fn render_files_sidebar(&self, cx: &mut Context<Self>) -> gpui::Div {
        let t = self.theme;
        let entry = |section: Section, icon: &'static str, cx: &mut Context<Self>| {
            let active = self.files.section == section;
            self.files_nav_row(section.title(), icon, active)
                .id(section.title())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.files.section = section;
                    this.files.menu = Menu::Closed;
                    this.reload_files(cx);
                }))
        };
        let separator = || {
            div()
                .flex_none()
                .mx_4()
                .my_2()
                .h(px(1.0))
                .bg(t.sidebar_border)
        };
        div()
            .w(px(260.0))
            .h_full()
            .flex_none()
            .bg(t.sidebar_bg)
            .border_r_1()
            .border_color(t.sidebar_border)
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(49.0))
                    .flex_none()
                    .px_4()
                    .border_b_1()
                    .border_color(t.sidebar_border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.sidebar_text_active)
                            .child("Fichiers"),
                    )
                    .child(
                        icon_btn(
                            "files-sidebar-new",
                            "icons/plus.svg",
                            30.0,
                            16.0,
                            6.0,
                            t.sidebar_text,
                            t.sidebar_hover,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_files_menu(Menu::New, window, cx)
                        })),
                    ),
            )
            .child(
                div()
                    .id("files-sidebar-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .py_2()
                    .flex()
                    .flex_col()
                    .child(entry(Section::All, "icons/files.svg", cx))
                    .child(entry(Section::Canvases, "icons/canvas.svg", cx))
                    .child(entry(Section::Lists, "icons/list.svg", cx))
                    .child(separator())
                    // Deleted files are only handled by Slack itself.
                    .child(
                        self.files_nav_row("Supprimé(e) ↗", "icons/trash.svg", false)
                            .id("files-deleted")
                            .on_click(cx.listener(|this, _, _, cx| this.open_workspace_page(cx))),
                    )
                    .child(separator())
                    .child(entry(Section::Recent, "icons/clock.svg", cx))
                    .child(entry(Section::Starred, "icons/star.svg", cx)),
            )
            .when_some(self.active_huddle.as_ref(), |d, huddle| {
                d.child(self.render_sidebar_huddle_bar(huddle, cx))
            })
    }

    fn files_nav_row(&self, label: &'static str, icon: &'static str, active: bool) -> gpui::Div {
        let t = self.theme;
        let icon_color = if active {
            t.sidebar_text_active
        } else {
            t.sidebar_text_muted
        };
        div()
            .flex_none()
            .mx_2()
            .px_2p5()
            .h(px(28.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(15.0))
            .cursor_pointer()
            .text_color(if active {
                t.sidebar_text_active
            } else {
                t.sidebar_text
            })
            .when(active, |d| d.bg(t.sidebar_active))
            .when(!active, |d| d.hover(|s| s.bg(t.sidebar_hover)))
            .child(mono_icon(icon, 16.0, icon_color))
            .child(label)
    }

    fn render_files_main(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let state = &self.files;
        let files = self.visible_files();
        let note = |text: &'static str| {
            div()
                .py_6()
                .text_size(px(14.0))
                .text_color(t.text_muted)
                .child(text)
        };

        let new_button = div()
            .relative()
            .child(
                div()
                    .id("files-new")
                    .px_3()
                    .py_1p5()
                    .rounded(px(6.0))
                    .bg(t.send_green)
                    .hover(|s| s.bg(t.send_green_hover))
                    .cursor_pointer()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xFFFFFF))
                    .child("+ Nouveau")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_files_menu(Menu::New, window, cx)
                    })),
            )
            .when(state.menu == Menu::New, |d| {
                d.child(self.files_new_menu(cx))
            })
            .when(state.menu == Menu::Destination, |d| {
                d.child(self.files_destinations(cx))
            });

        let chips = [
            (Owner::All, "Tous"),
            (Owner::Mine, "Créé(e)(s) par vous"),
            (Owner::Others, "Partagé(e)(s) avec vous"),
        ]
        .map(|(owner, label)| {
            let on = state.owner == owner;
            div()
                .id(label)
                .px_3()
                .py_1()
                .rounded_full()
                .border_1()
                .border_color(if on { t.link_blue } else { t.border })
                .when(on, |d| d.bg(t.mention_pill_bg))
                .when(!on, |d| d.hover(|s| s.bg(t.surface_hover)))
                .cursor_pointer()
                .text_size(px(13.0))
                .text_color(if on { t.link_blue } else { t.text_primary })
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.files.owner != owner {
                        this.files.owner = owner;
                        this.reload_files(cx);
                    }
                }))
        });

        // Canvases and lists are a single type already.
        let typed = !matches!(state.section, Section::Canvases | Section::Lists);
        let types = typed.then(|| {
            div()
                .relative()
                .child(self.files_dropdown("files-types", state.types.label(), Menu::Types, cx))
                .when(state.menu == Menu::Types, |d| {
                    let items = TypeFilter::ALL.map(|value| {
                        self.files_menu_item(value.label(), state.types == value)
                            .id(value.label())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.files.types = value;
                                this.files.menu = Menu::Closed;
                                this.reload_files(cx);
                            }))
                            .into_any_element()
                    });
                    d.child(self.files_menu(items))
                })
        });
        let sorts = div()
            .relative()
            .child(self.files_dropdown("files-sorts", state.sort.label(), Menu::Sorts, cx))
            .when(state.menu == Menu::Sorts, |d| {
                let items = Sort::ALL.map(|value| {
                    self.files_menu_item(value.label(), state.sort == value)
                        .id(value.label())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.files.sort = value;
                            this.files.menu = Menu::Closed;
                            // A search is ordered by Slack.
                            if this.files.query.is_empty() {
                                cx.notify();
                            } else {
                                this.reload_files(cx);
                            }
                        }))
                        .into_any_element()
                });
                d.child(self.files_menu(items))
            });

        let count = files.len();
        let rows: Vec<AnyElement> = files
            .into_iter()
            .enumerate()
            .map(|(i, file)| {
                self.file_row(i, i + 1 == count, file, cx)
                    .into_any_element()
            })
            .collect();
        let empty = rows.is_empty().then(|| {
            if state.loading {
                "Chargement…"
            } else if state.section == Section::Starred && !state.files.iter().any(|f| f.starred) {
                "Cliquez sur l'étoile ⭐ d'un fichier pour l'ajouter ici et le consulter ultérieurement."
            } else if state.next.is_some() {
                "Aucun résultat dans les fichiers chargés"
            } else {
                "Aucun fichier"
            }
        });
        // Only what is loaded can be reordered here.
        let partial = state.next.is_some() && state.sort != Sort::Newest && state.query.is_empty();
        let more = state.next.filter(|_| !state.loading).map(|page| {
            div().flex_none().flex().justify_center().py_3().child(
                div()
                    .id("files-more")
                    .px_3()
                    .py_1p5()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(t.border)
                    .hover(|s| s.bg(t.surface_hover))
                    .cursor_pointer()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text_primary)
                    .child("Afficher plus")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.files.loading = true;
                        this.files.error = None;
                        this.request_files(page);
                        cx.notify();
                    })),
            )
        });

        let header = div()
            .flex_none()
            .px_6()
            .pt_4()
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
                            .text_color(t.text_primary)
                            .child(state.section.title()),
                    )
                    .child(new_button),
            )
            .children(state.search.clone().map(|input| {
                div()
                    .px_3()
                    .py_1p5()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(t.composer_border)
                    .text_size(px(14.0))
                    .child(mono_icon("icons/search.svg", 15.0, t.text_muted))
                    .child(div().flex_1().min_w_0().child(input))
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(div().flex().flex_wrap().gap_2().children(chips))
                    .child(div().flex().gap_2().children(types).child(sorts)),
            )
            .when_some(self.schedule_note.clone(), |d, note| {
                d.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .child(note),
                )
            })
            .when_some(state.error.clone(), |d, error| {
                d.child(
                    div()
                        .text_size(px(13.0))
                        .text_color(t.mention_red)
                        .child(format!("Erreur : {error}")),
                )
            });

        div()
            .id("files-main")
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(t.canvas_bg)
            .flex()
            .flex_col()
            // A click anywhere else closes the open menu.
            .on_click(cx.listener(|this, _, _, cx| {
                if this.files.menu != Menu::Closed {
                    this.files.menu = Menu::Closed;
                    cx.notify();
                }
            }))
            .child(header)
            .child(
                div()
                    .id("files-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_6()
                    .pt_3()
                    // Room for the menu of the last row.
                    .pb(px(100.0))
                    .flex()
                    .flex_col()
                    .when(!rows.is_empty(), |d| {
                        d.child(
                            div()
                                .flex_none()
                                .flex()
                                .flex_col()
                                .rounded(px(10.0))
                                .border_1()
                                .border_color(t.border)
                                .children(rows),
                        )
                    })
                    .children(empty.map(note))
                    .when(partial, |d| {
                        d.child(note("Tri appliqué aux fichiers déjà chargés"))
                    })
                    .children(more),
            )
    }

    fn files_dropdown(
        &self,
        id: &'static str,
        label: &'static str,
        menu: Menu,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .px_2p5()
            .py_1()
            .flex()
            .items_center()
            .gap_1()
            .rounded(px(6.0))
            .hover(|s| s.bg(t.surface_hover))
            .cursor_pointer()
            .text_size(px(13.0))
            .text_color(t.text_secondary)
            .child(label)
            .child(mono_icon("icons/chevron-down.svg", 12.0, t.text_muted))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_files_menu(menu.clone(), window, cx)
            }))
    }

    /// A menu hanging under the right edge of its button.
    fn files_menu(&self, items: impl IntoIterator<Item = AnyElement>) -> gpui::Deferred {
        let t = self.theme;
        deferred(
            div()
                .occlude()
                .absolute()
                .top(px(34.0))
                .right_0()
                .w(px(230.0))
                .py_1()
                .rounded(px(8.0))
                .bg(t.surface_bg)
                .border_1()
                .border_color(t.border)
                .shadow_lg()
                .flex()
                .flex_col()
                .children(items),
        )
    }

    fn files_menu_item(&self, label: &'static str, checked: bool) -> gpui::Div {
        let t = self.theme;
        div()
            .px_3()
            .py_1p5()
            .flex()
            .justify_between()
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .text_size(px(14.0))
            .text_color(t.text_primary)
            .child(label)
            .when(checked, |d| d.child("✓"))
    }

    fn files_new_menu(&self, cx: &mut Context<Self>) -> gpui::Deferred {
        let upload = self
            .files_menu_item("Envoyer un fichier…", false)
            .id("files-new-upload")
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_files_menu(Menu::Destination, window, cx)
            }))
            .into_any_element();
        let canvas = self
            .files_menu_item("Nouveau canevas ↗", false)
            .id("files-new-canvas")
            .on_click(cx.listener(|this, _, _, cx| {
                this.files.menu = Menu::Closed;
                this.open_workspace_page(cx);
                cx.notify();
            }))
            .into_any_element();
        self.files_menu([upload, canvas])
    }

    /// Where the file will go: it then waits above that composer until sent.
    fn files_destinations(&self, cx: &mut Context<Self>) -> gpui::Deferred {
        let t = self.theme;
        let input = self.files.destination.clone();
        let typed = input
            .as_ref()
            .map_or_else(String::new, |i| i.read(cx).value().trim().to_lowercase());
        let rows: Vec<AnyElement> = self
            .channels
            .iter()
            .filter(|c| c.workspace_id == self.active_workspace_id)
            .filter(|c| c.name.to_lowercase().contains(&typed))
            .take(100)
            .enumerate()
            .map(|(i, c)| {
                let id = c.id.clone();
                let name = match c.kind {
                    ChannelKind::Public | ChannelKind::Private => format!("# {}", c.name),
                    _ => c.name.clone(),
                };
                div()
                    .id(("files-destination", i))
                    .flex_none()
                    .px_3()
                    .py_1p5()
                    .truncate()
                    .cursor_pointer()
                    .hover(|s| s.bg(t.surface_hover))
                    .text_size(px(14.0))
                    .text_color(t.text_primary)
                    .child(SharedString::from(name))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.files.menu = Menu::Closed;
                        this.open_view(NavTab::Home, cx);
                        this.select_channel(id.clone(), cx);
                        this.attach_file(cx);
                    }))
                    .into_any_element()
            })
            .collect();
        deferred(
            div()
                .id("files-destinations")
                .occlude()
                .absolute()
                .top(px(34.0))
                .right_0()
                .w(px(300.0))
                .rounded(px(8.0))
                .bg(t.surface_bg)
                .border_1()
                .border_color(t.border)
                .shadow_lg()
                .flex()
                .flex_col()
                // Typing in the field must not close the menu.
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .px_3()
                        .py_2()
                        .border_b_1()
                        .border_color(t.border)
                        .text_size(px(14.0))
                        .children(input),
                )
                .child(
                    div()
                        .id("files-destination-list")
                        .max_h(px(320.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(rows),
                ),
        )
    }

    /// The picture of an image, else a square in the colour of the type.
    fn file_square(&self, file: &HubFile) -> gpui::Div {
        let square = div()
            .flex_none()
            .size(px(36.0))
            .rounded(px(8.0))
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center();
        if let Some(path) = fast_slack_core::avatars::photo(&file.thumb) {
            return square.child(
                img(path)
                    .size_full()
                    .rounded(px(8.0))
                    .object_fit(ObjectFit::Cover),
            );
        }
        let square = square.bg(rgb(type_color(file)));
        if file.is_canvas() {
            return square.child(mono_icon("icons/canvas.svg", 18.0, rgb(0xFFFFFF)));
        }
        if file.is_list() {
            return square.child(mono_icon("icons/list.svg", 18.0, rgb(0xFFFFFF)));
        }
        // A title often has no extension: the type then speaks.
        let label = if file.filetype.is_empty() {
            "?".to_string()
        } else {
            file.filetype
                .chars()
                .take(4)
                .collect::<String>()
                .to_uppercase()
        };
        square
            .text_size(px(11.0))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(0xFFFFFF))
            .child(label)
    }

    fn file_row(
        &self,
        i: usize,
        last: bool,
        file: HubFile,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let mut detail: Vec<String> = Vec::new();
        if let Some(user) = self.users.get(&file.user) {
            let you = if file.user == self.current_user_id {
                " (vous)"
            } else {
                ""
            };
            detail.push(format!("{}{you}", user.name));
        }
        if file.created > 0
            && let Some(at) = DateTime::from_timestamp(file.created, 0)
        {
            let day = at.with_timezone(&Local).date_naive();
            detail.push(date_label(day, Local::now().date_naive()));
        }
        let action = |id: &'static str| {
            div()
                .id((id, i))
                .flex_none()
                .size(px(30.0))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(t.surface_hover))
                .text_size(px(16.0))
                .text_color(t.text_secondary)
        };
        let download = file.downloadable().then(|| {
            let title = file.name.clone();
            let entry = (download_name(&file), file.download.clone());
            action("file-download")
                .child("⤓")
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.act(Action::DownloadFiles {
                        files: vec![entry.clone()],
                    });
                    this.schedule_note = Some(format!("Téléchargement de {title}…"));
                    cx.notify();
                }))
        });
        let (star_icon, star_color) = if file.starred {
            ("icons/star-filled.svg", gpui::Hsla::from(rgb(0xE8B031)))
        } else {
            ("icons/star.svg", t.text_secondary)
        };
        let starred = file.clone();
        let star = action("file-star")
            .child(mono_icon(star_icon, 16.0, star_color))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_file_star(&starred, cx);
            }));
        let linked = file.permalink.starts_with("https://");
        let menu = Menu::Row(file.id.clone());
        let open = self.files.menu == menu;
        // Both entries of the menu need the file's page.
        let more = linked.then(|| {
            div()
                .relative()
                .child(
                    action("file-more")
                        .child(mono_icon("icons/more-vert.svg", 16.0, t.text_secondary))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_files_menu(menu.clone(), window, cx)
                        })),
                )
                .when(open, |d| {
                    let link = file.permalink.clone();
                    let copy = self
                        .files_menu_item("Copier le lien", false)
                        .id("file-copy")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                            this.schedule_note = Some("Lien copié".into());
                            this.files.menu = Menu::Closed;
                            cx.notify();
                        }))
                        .into_any_element();
                    let target = file.clone();
                    let in_slack = self
                        .files_menu_item("Ouvrir dans Slack", false)
                        .id("file-open")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.files.menu = Menu::Closed;
                            this.open_file(target.clone(), cx);
                        }))
                        .into_any_element();
                    d.child(self.files_menu([copy, in_slack]))
                })
        });
        let square = self.file_square(&file);
        let name = file.name.clone();
        div()
            .id(("file-row", i))
            .flex_none()
            .px_3()
            .py_2()
            .flex()
            .items_center()
            .gap_3()
            .when(!last, |d| d.border_b_1().border_color(t.border))
            .cursor_pointer()
            .hover(|s| s.bg(t.row_hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.files.menu = Menu::Closed;
                this.open_file(file.clone(), cx);
            }))
            .child(square)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(15.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child(name),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .child(detail.join(" · ")),
                    ),
            )
            .children(download)
            .child(star)
            .children(more)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(id: &str, created: i64) -> HubFile {
        HubFile {
            id: id.into(),
            created,
            ..Default::default()
        }
    }

    #[test]
    fn recent_files_are_newest_first_without_repeats() {
        let mut list = vec![file("a", 1), file("b", 2)];
        push_recent(&mut list, file("b", 0));
        assert_eq!(list, [file("b", 2), file("a", 1)]);
        for i in 0..RECENT_MAX {
            push_recent(&mut list, file(&format!("n{i}"), 1));
        }
        assert_eq!(list.len(), RECENT_MAX);
    }

    #[test]
    fn a_permalink_names_the_file_and_its_author() {
        let found = from_attachment(&FileAttachment {
            name: "Plan.PDF".into(),
            permalink: "https://acme.slack.com/files/U1/F2/plan.pdf".into(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!((found.user.as_str(), found.id.as_str()), ("U1", "F2"));
        assert_eq!(found.filetype, "pdf");
        assert!(from_attachment(&FileAttachment::default()).is_none());
    }

    #[test]
    fn dates_and_download_names() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let today = day(2026, 12, 24);
        assert_eq!(date_label(today, today), "Aujourd'hui");
        assert_eq!(date_label(day(2026, 12, 23), today), "Hier");
        assert_eq!(date_label(day(2026, 3, 2), today), "2 mars");
        assert_eq!(date_label(day(2025, 2, 1), today), "1 févr. 2025");
        let mut named = HubFile {
            name: "Plan".into(),
            download: "https://files.slack.com/x/plan.pdf".into(),
            ..Default::default()
        };
        assert_eq!(download_name(&named), "Plan.pdf");
        named.name = "Plan.PDF".into();
        assert_eq!(download_name(&named), "Plan.PDF");
    }
}
