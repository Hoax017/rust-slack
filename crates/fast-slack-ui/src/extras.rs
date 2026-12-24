//! Side lists (files, saved, drafts, directory) and the small header menus.
use crate::app::{RightPane, SlackApp};
use crate::components::mono_icon;
use fast_slack_core::{
    Action, BackendCommand, PanelKind, PanelRow, PanelTarget, SectionInfo, remap_section,
};
use gpui::{Context, div, prelude::*, px};

/// Where a conversation can be moved.
pub enum Dest {
    Favorites,
    Section(SectionInfo),
    /// Off the favorites, keeping its section.
    Unstar,
    Default,
}

type Run = fn(&mut SlackApp, &mut Context<SlackApp>);

/// A section's icon: its emoji, standard or custom, else Slack's "list" glyph.
pub(crate) fn section_icon(section: &SectionInfo, color: gpui::Hsla) -> gpui::Div {
    let slot = div().flex_none().w(px(20.0)).flex().items_center().justify_center();
    if section.stars {
        slot.child(mono_icon("icons/star.svg", 15.0, color))
    } else if let Some(e) = fast_slack_core::emoji_char(&section.emoji) {
        slot.child(e)
    } else if let Some(path) = fast_slack_core::avatars::photo(&format!(":{}:", section.emoji)) {
        slot.child(gpui::img(path).size(px(16.0)))
    } else {
        // No emoji, or a custom one not there (yet): never blank.
        slot.child(mono_icon("icons/list.svg", 15.0, color))
    }
}

impl SlackApp {
    pub fn act(&mut self, action: Action) {
        self.backend.send(BackendCommand::Action(action));
    }

    /// Opens a list in the right pane and asks Slack to fill it.
    pub fn open_panel(&mut self, kind: PanelKind, cx: &mut Context<Self>) {
        let title = match kind {
            PanelKind::Files => "Fichiers",
            PanelKind::Bookmarks => "Signets",
            PanelKind::Saved => "Plus tard",
            PanelKind::Drafts => "Brouillons et programmés",
        };
        self.panel = (title, None);
        self.panel_kind = Some(kind);
        self.right_pane = RightPane::Panel;
        if kind == PanelKind::Files {
            self.load_conversation_files(cx);
        } else {
            let channel_id = self.active_channel_id.clone();
            self.act(Action::Panel { kind, channel_id });
        }
        cx.notify();
    }

    /// The directory needs no request: the people are already known.
    pub fn open_directory(&mut self, cx: &mut Context<Self>) {
        let mut people: Vec<_> = self.users.values().filter(|u| !u.deactivated).collect();
        people.sort_by_key(|u| u.name.to_lowercase());
        let rows = people
            .into_iter()
            .map(|u| PanelRow {
                title: u.name.clone(),
                detail: u.handle.clone(),
                target: Some(PanelTarget::User(u.id.clone())),
            })
            .collect();
        self.panel = ("Annuaire", Some(rows));
        self.panel_kind = None;
        self.right_pane = RightPane::Panel;
        cx.notify();
    }

    fn open_target(&mut self, target: PanelTarget, cx: &mut Context<Self>) {
        match target {
            PanelTarget::Url(url) => cx.open_url(&url),
            PanelTarget::Channel(id) => self.select_channel(id, cx),
            PanelTarget::User(user) => {
                let existing = self
                    .channels
                    .iter()
                    .find(|c| {
                        c.member_ids.len() <= 2
                            && c.dm_peer_id(&self.current_user_id) == Some(user.as_str())
                    })
                    .map(|c| c.id.clone());
                match existing {
                    Some(id) => self.select_channel(id, cx),
                    None => self.act(Action::OpenDm { user_id: user }),
                }
            }
        }
    }

    pub fn render_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let note = |text: &'static str| {
            div()
                .p_4()
                .text_size(px(13.0))
                .text_color(t.text_muted)
                .child(text)
                .into_any_element()
        };
        let rows: Vec<gpui::AnyElement> = match &self.panel.1 {
            None => vec![note("Chargement…")],
            Some(rows) if rows.is_empty() => vec![note("Rien ici")],
            Some(rows) => rows
                .iter()
                .take(200)
                .enumerate()
                .map(|(i, row)| {
                    let target = row.target.clone();
                    div()
                        .id(("panel-row", i))
                        .flex_none()
                        .px_4()
                        .py_2()
                        .flex()
                        .flex_col()
                        .cursor_pointer()
                        .hover(|s| s.bg(t.surface_hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(target) = target.clone() {
                                this.open_target(target, cx);
                            }
                        }))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .text_color(t.text_primary)
                                .child(row.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(t.text_muted)
                                .child(row.detail.clone()),
                        )
                        .into_any_element()
                })
                .collect(),
        };
        div()
            .id("panel-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .children(rows)
    }

    /// A small menu; the caller positions it.
    fn popup(
        &self,
        id: &'static str,
        items: Vec<(&'static str, Run)>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let t = self.theme;
        div()
            .id(id)
            .occlude()
            .absolute()
            .w(px(250.0))
            .py_1()
            .rounded(px(8.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .shadow_lg()
            .flex()
            .flex_col()
            .children(items.into_iter().enumerate().map(|(i, (label, run))| {
                div()
                    .id(("popup-item", i))
                    .px_3()
                    .py_1p5()
                    .cursor_pointer()
                    .hover(|s| s.bg(t.surface_hover))
                    .text_size(px(14.0))
                    .text_color(t.text_primary)
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.bell_menu_open = false;
                        this.add_menu_open = false;
                        run(this, cx);
                        cx.notify();
                    }))
            }))
    }

    fn notify_channel(&mut self, name: &'static str, value: &'static str, label: &'static str) {
        let channel_id = self.active_channel_id.clone();
        self.act(Action::Notify {
            channel_id,
            name,
            value,
            label,
            unmute: false,
        });
    }

    pub fn bell_menu(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let items: Vec<(&'static str, Run)> = vec![
            ("Tous les messages", |this, _| {
                this.notify_channel("desktop", "everything", "tous les messages")
            }),
            ("Mentions seulement", |this, _| {
                this.notify_channel("desktop", "mentions_dms", "mentions seulement")
            }),
            ("Aucune", |this, _| {
                this.notify_channel("desktop", "nothing", "aucune")
            }),
            ("Mettre en sourdine", |this, _| {
                this.notify_channel("muted", "true", "conversation en sourdine")
            }),
            ("Réactiver le son", |this, _| {
                this.notify_channel("muted", "false", "son réactivé")
            }),
        ];
        self.popup("bell-menu", items, cx)
            .top(px(44.0))
            .right(px(80.0))
    }

    pub fn add_menu(&self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let items: Vec<(&'static str, Run)> = vec![
            ("Envoyer un fichier", |this, cx| this.attach_file(cx)),
            ("Ajouter le lien copié aux signets", |this, cx| {
                let url = cx
                    .read_from_clipboard()
                    .and_then(|item| item.text())
                    .map(|t| t.trim().to_string())
                    .filter(|t| t.starts_with("http") && !t.contains(char::is_whitespace));
                match url {
                    Some(url) => {
                        let channel_id = this.active_channel_id.clone();
                        this.act(Action::Bookmark { channel_id, url });
                    }
                    None => this.schedule_note = Some("Copie d'abord un lien".into()),
                }
            }),
            ("Retirer le lien copié des signets", |this, cx| {
                if let Some(url) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    let channel_id = this.active_channel_id.clone();
                    let url = url.trim().to_string();
                    this.act(Action::Unbookmark { channel_id, url });
                }
            }),
            ("Voir les signets", |this, cx| {
                this.open_panel(PanelKind::Bookmarks, cx)
            }),
        ];
        self.popup("add-menu", items, cx)
            .top(px(34.0))
            .left(px(300.0))
    }

    /// New section list: ranks shift, so what is filed follows its section.
    pub fn set_sections(&mut self, sections: Vec<SectionInfo>) {
        let old = std::mem::replace(&mut self.sections, sections);
        for channel in &mut self.channels {
            if let Some(section) = &mut channel.section
                && let Some(moved) = remap_section(&old, &self.sections, section)
            {
                *section = moved;
            }
        }
        // A section just listed may be where a move put a conversation.
        let moved: Vec<String> = self.places.keys().cloned().collect();
        for id in moved {
            self.show_place(&id);
        }
        let names = self
            .sections
            .iter()
            .filter(|s| !s.emoji.is_empty())
            .map(|s| s.emoji.clone())
            .collect();
        self.backend.send(BackendCommand::LoadEmojis { names });
    }

    /// Puts a message of yours back in the composer; Enter then saves it.
    pub fn start_editing(&mut self, message_id: String, text: &str, cx: &mut Context<Self>) {
        // The file names are added by us, not part of the message.
        let marks = [fast_slack_core::AUDIO_MARK, fast_slack_core::FILE_MARK];
        let text: Vec<&str> = text.lines().filter(|l| !l.starts_with(marks)).collect();
        let text = text.join("\n");
        self.editing = Some((self.active_channel_id.clone(), message_id));
        self.composer_input.update(cx, |input, cx| {
            input.clear(cx);
            input.insert_str(&text, cx);
        });
        cx.notify();
    }

    pub fn cancel_editing(&mut self, cx: &mut Context<Self>) {
        if self.editing.take().is_some() {
            self.composer_input.update(cx, |input, cx| input.clear(cx));
            cx.notify();
        }
    }
}
