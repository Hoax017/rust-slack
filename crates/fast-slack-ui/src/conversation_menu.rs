//! The right-click menu of a sidebar conversation.
use crate::app::{RightPane, SlackApp};
use crate::components::mono_icon;
use crate::extras::{Dest, section_icon};
use fast_slack_core::{Action, BackendCommand, ChannelKind, NotifyLevel, PanelKind, SlackChannel};
use gpui::{
    AnyElement, ClickEvent, Context, Div, FocusHandle, MouseButton, Pixels, Point, SharedString,
    Stateful, Window, div, prelude::*, px, rgb,
};

const WIDTH: f32 = 280.0;
const ROW: f32 = 30.0;
const SEPARATOR: f32 = 9.0;
/// Padding and border above the first row.
const EDGE: f32 = 7.0;
const MARGIN: f32 = 8.0;
const DANGER: u32 = 0xE8567C;

pub struct ContextMenu {
    pub channel_id: String,
    position: Point<Pixels>,
    sub: Option<Sub>,
    /// Leave or close was clicked once.
    confirming: bool,
    /// Where the keyboard was.
    focus: Option<FocusHandle>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sub {
    Info,
    Copy,
    Move,
    More,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Channel,
    Person,
    Group,
}

fn kind_of(ch: &SlackChannel) -> Kind {
    match ch.kind {
        ChannelKind::Dm if ch.member_ids.len() > 2 => Kind::Group,
        ChannelKind::Dm => Kind::Person,
        ChannelKind::Public | ChannelKind::Private => Kind::Channel,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    MarkRead,
    Notify(NotifyLevel),
    Browser,
    /// Hide a person's conversation (by muting it), or show it again.
    Hide(bool),
    /// Leave a channel, or close a DM.
    Remove,
}

#[derive(Debug, PartialEq)]
enum Item {
    Separator,
    Title(&'static str),
    Sub(&'static str, Sub),
    Choice {
        label: SharedString,
        choice: Choice,
        checked: bool,
    },
}

/// The main menu, top to bottom.
fn items(
    kind: Kind,
    name: &str,
    level: Option<NotifyLevel>,
    unread: bool,
    confirming: bool,
) -> Vec<Item> {
    let choice = |label: &str, choice| Item::Choice {
        label: label.to_string().into(),
        choice,
        checked: false,
    };
    let channel = kind == Kind::Channel;
    let mut out = Vec::new();
    if unread {
        out.push(choice("Marquer comme lu", Choice::MarkRead));
    }
    out.push(Item::Sub(
        if channel {
            "Informations du canal"
        } else {
            "Détails de la conversation"
        },
        Sub::Info,
    ));
    out.push(Item::Sub("Copie", Sub::Copy));
    out.push(Item::Sub(
        if channel {
            "Déplacer canal"
        } else {
            "Déplacer conversation"
        },
        Sub::Move,
    ));
    if kind != Kind::Person {
        out.push(Item::Separator);
        out.push(Item::Title("Vous notifier à propos de…"));
        for (label, value) in [
            ("Toutes les nouvelles publications", NotifyLevel::All),
            ("Les mentions uniquement", NotifyLevel::Mentions),
            ("Mettre en sourdine et masquer", NotifyLevel::Muted),
        ] {
            out.push(Item::Choice {
                label: label.into(),
                choice: Choice::Notify(value),
                checked: level == Some(value),
            });
        }
        out.push(Item::Sub("Plus d'options", Sub::More));
    }
    if kind == Kind::Person {
        out.push(Item::Separator);
        let hidden = level == Some(NotifyLevel::Muted);
        let verb = if hidden { "Ne plus masquer" } else { "Masquer" };
        out.push(choice(&format!("{verb} {name}"), Choice::Hide(!hidden)));
    }
    if kind != Kind::Group {
        out.push(Item::Separator);
        out.push(choice("Ouvrir dans le navigateur", Choice::Browser));
    }
    out.push(Item::Separator);
    out.push(choice(
        match (channel, confirming) {
            (true, false) => "Quitter le canal",
            (true, true) => "Confirmer : quitter le canal",
            (false, false) => "Fermer la conversation",
            (false, true) => "Confirmer : fermer la conversation",
        },
        Choice::Remove,
    ));
    out
}

fn height(item: &Item) -> f32 {
    if *item == Item::Separator {
        SEPARATOR
    } else {
        ROW
    }
}

/// Keeps a panel of this size inside the window.
fn place(at: (f32, f32), size: (f32, f32), window: (f32, f32)) -> (f32, f32) {
    let fit = |at: f32, size: f32, window: f32| at.min(window - size - MARGIN).max(MARGIN);
    (fit(at.0, size.0, window.0), fit(at.1, size.1, window.1))
}

/// A submenu opens on the right of its row, on the left when there is no room.
fn beside(menu_x: f32, window_width: f32) -> f32 {
    let right = menu_x + WIDTH - 4.0;
    if right + WIDTH + MARGIN <= window_width {
        right
    } else {
        menu_x - WIDTH + 4.0
    }
}

/// History without `gone`, and where the cursor then stands.
fn forget(history: &[String], cursor: usize, gone: &str) -> (Vec<String>, usize) {
    let before = history
        .iter()
        .take(cursor + 1)
        .filter(|id| *id != gone)
        .count();
    let kept = history.iter().filter(|id| *id != gone).cloned().collect();
    (kept, before.saturating_sub(1))
}

impl SlackApp {
    pub fn open_context_menu(
        &mut self,
        channel_id: String,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = window.focused(cx);
        // So that Escape reaches the app.
        window.focus(&self.focus_handle);
        self.workspace_menu_open = false;
        self.profile_menu_open = false;
        self.channel_menu_open = false;
        self.bell_menu_open = false;
        self.add_menu_open = false;
        self.section_menu_open = false;
        self.context_menu = Some(ContextMenu {
            channel_id,
            position,
            sub: None,
            confirming: false,
            focus,
        });
        self.act(Action::Prefs);
        cx.notify();
    }

    pub fn close_context_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_context_menu();
        if let Some(focus) = self.restore_focus.take() {
            window.focus(&focus);
        }
        cx.notify();
    }

    /// Closes the menu where there is no window: the next frame gives the
    /// keyboard back. Returns the conversation it was for.
    pub fn dismiss_context_menu(&mut self) -> Option<String> {
        let menu = self.context_menu.take()?;
        self.restore_focus = menu.focus;
        Some(menu.channel_id)
    }

    /// Slack confirmed that the user left or closed the conversation.
    pub fn remove_channel(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        self.channels.retain(|c| c.id != channel_id);
        if self
            .context_menu
            .as_ref()
            .is_some_and(|m| m.channel_id == channel_id)
        {
            self.context_menu = None;
        }
        (self.nav_history, self.nav_cursor) =
            forget(&self.nav_history, self.nav_cursor, channel_id);
        if self.active_channel_id != channel_id {
            return;
        }
        if self.right_pane != RightPane::Huddle {
            self.right_pane = RightPane::None;
        }
        let next = self
            .nav_history
            .get(self.nav_cursor)
            .filter(|id| self.channels.iter().any(|c| c.id == **id))
            .cloned()
            .or_else(|| self.channels.first().map(|c| c.id.clone()));
        if let Some(next) = next {
            self.select_channel(next, cx);
        }
    }

    fn choose(
        &mut self,
        choice: Choice,
        clicks: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = &mut self.context_menu else {
            return;
        };
        let channel_id = menu.channel_id.clone();
        if choice == Choice::Remove {
            if !menu.confirming {
                menu.confirming = true;
                cx.notify();
                return;
            }
            // A double click is not a confirmation.
            if clicks > 1 {
                return;
            }
        }
        let Some(kind) = self
            .channels
            .iter()
            .find(|c| c.id == channel_id)
            .map(kind_of)
        else {
            return;
        };
        self.close_context_menu(window, cx);
        match choice {
            Choice::MarkRead => {
                let Some(latest) = self.latest.get(&channel_id) else {
                    return;
                };
                let ts = format!("{latest:.6}");
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    (ch.unread_count, ch.mention_count) = (0, 0);
                }
                self.backend
                    .send(BackendCommand::MarkRead { channel_id, ts });
            }
            Choice::Notify(level) => {
                let (name, value, label) = match level {
                    NotifyLevel::All => ("desktop", "everything", "toutes les publications"),
                    NotifyLevel::Mentions => ("desktop", "mentions_dms", "mentions uniquement"),
                    NotifyLevel::Muted => ("muted", "true", "conversation en sourdine"),
                };
                self.act(Action::Notify {
                    channel_id,
                    name,
                    value,
                    label,
                    unmute: level != NotifyLevel::Muted,
                });
            }
            Choice::Hide(hide) => self.act(Action::Notify {
                channel_id,
                name: "muted",
                value: if hide { "true" } else { "false" },
                label: if hide {
                    "conversation masquée"
                } else {
                    "conversation affichée"
                },
                unmute: false,
            }),
            Choice::Browser => cx.open_url(&self.channel_link(&channel_id)),
            Choice::Remove => self.act(if kind == Kind::Channel {
                Action::Leave { channel_id }
            } else {
                Action::Close { channel_id }
            }),
        }
    }

    fn menu_row(&self, id: impl Into<SharedString>) -> Stateful<Div> {
        let t = self.theme;
        div()
            .id(id.into())
            .flex_none()
            .h(px(ROW))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .text_size(px(14.0))
            .text_color(t.text_primary)
    }

    fn panel_at(&self, id: &'static str, at: (f32, f32)) -> Stateful<Div> {
        let t = self.theme;
        div()
            .id(id)
            .occlude()
            // A click inside must not reach the backdrop, which closes.
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .absolute()
            .left(px(at.0))
            .top(px(at.1))
            .w(px(WIDTH))
            .py(px(6.0))
            .rounded(px(8.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .shadow_lg()
            .flex()
            .flex_col()
    }

    pub fn render_context_menu(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let Some(menu) = &self.context_menu else {
            return div().into_any_element();
        };
        let Some(ch) = self.channels.iter().find(|c| c.id == menu.channel_id) else {
            return div().into_any_element();
        };
        let level = self.notify_prefs.as_ref().and_then(|p| p.level(&ch.id));
        let unread = ch.unread_count > 0 && self.latest.get(&ch.id).is_some_and(|l| *l > 0.0);
        let list = items(kind_of(ch), &ch.name, level, unread, menu.confirming);

        let viewport = window.viewport_size();
        let viewport = (f32::from(viewport.width), f32::from(viewport.height));
        let total = 2.0 * EDGE + list.iter().map(height).sum::<f32>();
        let at = place(
            (f32::from(menu.position.x), f32::from(menu.position.y)),
            (WIDTH, total),
            viewport,
        );

        let mut sub_top = at.1;
        let mut top = at.1 + EDGE;
        let mut rows = Vec::new();
        for (i, item) in list.iter().enumerate() {
            if let Item::Sub(_, sub) = item
                && menu.sub == Some(*sub)
            {
                sub_top = top - EDGE;
            }
            top += height(item);
            rows.push(match item {
                Item::Separator => div()
                    .flex_none()
                    .my(px(4.0))
                    .h(px(1.0))
                    .bg(t.border)
                    .into_any_element(),
                Item::Title(title) => div()
                    .flex_none()
                    .h(px(ROW))
                    .px_3()
                    .flex()
                    .items_center()
                    .text_size(px(12.0))
                    .text_color(t.text_muted)
                    .child(*title)
                    .into_any_element(),
                Item::Sub(label, sub) => {
                    let sub = *sub;
                    self.menu_row(format!("ctx-{i}"))
                        .justify_between()
                        .when(menu.sub == Some(sub), |d| d.bg(t.surface_hover))
                        .child(*label)
                        .child(mono_icon("icons/chevron-right.svg", 13.0, t.text_muted))
                        .on_mouse_move(cx.listener(move |this, _, _, cx| {
                            this.open_submenu(Some(sub), cx);
                        }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_submenu(Some(sub), cx);
                        }))
                        .into_any_element()
                }
                Item::Choice {
                    label,
                    choice,
                    checked,
                } => {
                    let (choice, checked) = (*choice, *checked);
                    let label = label.clone();
                    let notify = matches!(choice, Choice::Notify(_));
                    self.menu_row(format!("ctx-{i}"))
                        .when(checked, |d| d.text_color(t.link_blue))
                        .when(choice == Choice::Remove, |d| d.text_color(rgb(DANGER)))
                        .when(notify, |d| {
                            d.child(div().w(px(12.0)).child(if checked { "✓" } else { "" }))
                        })
                        .child(div().min_w_0().truncate().child(label))
                        .on_mouse_move(cx.listener(|this, _, _, cx| this.open_submenu(None, cx)))
                        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                            this.choose(choice, event.click_count(), window, cx);
                        }))
                        .into_any_element()
                }
            });
        }

        let submenu = menu.sub.map(|sub| {
            let rows = self.submenu_rows(sub, ch, cx);
            let max = (viewport.1 - 2.0 * MARGIN).min(520.0);
            // Rows are all about the same height, the name input included.
            let size = (rows.len() as f32 * ROW + 2.0 * EDGE).min(max);
            let at = place((beside(at.0, viewport.0), sub_top), (WIDTH, size), viewport);
            self.panel_at("ctx-sub", at)
                .max_h(px(max))
                .overflow_y_scroll()
                .children(rows)
        });

        div()
            .id("ctx-backdrop")
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_context_menu(window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| this.close_context_menu(window, cx)),
            )
            .child(self.panel_at("ctx-menu", at).children(rows))
            .children(submenu)
            .into_any_element()
    }

    fn open_submenu(&mut self, sub: Option<Sub>, cx: &mut Context<Self>) {
        if let Some(menu) = &mut self.context_menu
            && menu.sub != sub
        {
            menu.sub = sub;
            cx.notify();
        }
    }

    /// A submenu row that closes the menu, then acts on its conversation.
    fn sub_row(
        &self,
        id: &'static str,
        label: &'static str,
        run: fn(&mut SlackApp, String, &mut Window, &mut Context<SlackApp>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.menu_row(id)
            .child(label)
            .on_click(cx.listener(move |this, _, window, cx| {
                let Some(channel_id) = this.context_menu.as_ref().map(|m| m.channel_id.clone())
                else {
                    return;
                };
                this.close_context_menu(window, cx);
                run(this, channel_id, window, cx);
            }))
            .into_any_element()
    }

    fn submenu_rows(
        &self,
        sub: Sub,
        ch: &SlackChannel,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        match sub {
            // The right pane belongs to the open conversation: open it first.
            Sub::Info => vec![
                self.sub_row(
                    "ctx-files",
                    "Fichiers",
                    |this, id, _, cx| {
                        this.select_channel(id, cx);
                        this.open_panel(PanelKind::Files, cx);
                    },
                    cx,
                ),
                self.sub_row(
                    "ctx-bookmarks",
                    "Signets",
                    |this, id, _, cx| {
                        this.select_channel(id, cx);
                        this.open_panel(PanelKind::Bookmarks, cx);
                    },
                    cx,
                ),
                self.sub_row(
                    "ctx-canvas",
                    "Canvas",
                    |this, channel_id, _, _| this.act(Action::Canvas { channel_id }),
                    cx,
                ),
            ],
            Sub::Copy => vec![
                self.sub_row(
                    "ctx-copy-name",
                    "Copier le nom",
                    |this, id, _, cx| {
                        if let Some(c) = this.channels.iter().find(|c| c.id == id) {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(c.name.clone()));
                        }
                    },
                    cx,
                ),
                self.sub_row(
                    "ctx-copy-link",
                    "Copier le lien",
                    |this, id, _, cx| {
                        let link = this.channel_link(&id);
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(link));
                    },
                    cx,
                ),
            ],
            Sub::More => vec![self.sub_row(
                "ctx-search",
                "Rechercher dans la conversation",
                |this, id, window, cx| {
                    this.select_channel(id, cx);
                    this.open_quick_switcher(window, cx);
                },
                cx,
            )],
            Sub::Move => self.move_rows(ch, cx),
        }
    }

    fn move_rows(&self, ch: &SlackChannel, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = self.theme;
        let starred = ch.starred;
        let position = ch.section.as_ref().map(|s| s.0);
        // Favorites last, as in Slack.
        let mut sections = self.sections.clone();
        sections.sort_by_key(|s| s.stars);
        let has_stars = sections.iter().any(|s| s.stars);
        let mut rows: Vec<AnyElement> = sections
            .into_iter()
            .enumerate()
            .map(|(i, s)| {
                let checked = if s.stars {
                    starred
                } else {
                    !starred && position == Some(s.position)
                };
                let icon = section_icon(&s, t.text_muted.into());
                let name = s.name.clone();
                self.menu_row(format!("ctx-section-{i}"))
                    .child(div().w(px(12.0)).child(if checked { "✓" } else { "" }))
                    .child(icon)
                    .child(div().min_w_0().truncate().child(name))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let Some(menu) = &this.context_menu else {
                            return;
                        };
                        let id = menu.channel_id.clone();
                        this.close_context_menu(window, cx);
                        if !checked {
                            let dest = if s.stars {
                                Dest::Favorites
                            } else {
                                Dest::Section(s.clone())
                            };
                            this.move_conversation(&id, dest, cx);
                        }
                    }))
                    .into_any_element()
            })
            .collect();
        if !has_stars && !starred {
            rows.push(self.sub_row(
                "ctx-star",
                "Ajouter aux favoris",
                |this, id, _, cx| this.move_conversation(&id, Dest::Favorites, cx),
                cx,
            ));
        }
        if !self.sections.is_empty() {
            rows.push(
                div()
                    .flex_none()
                    .mx_2()
                    .px_1()
                    .py_1()
                    .border_t_1()
                    .border_color(t.border)
                    .text_size(px(14.0))
                    .child(self.section_input.clone())
                    .into_any_element(),
            );
        }
        if starred {
            rows.push(self.sub_row(
                "ctx-unstar",
                "Supprimer de Favoris",
                |this, id, _, cx| this.move_conversation(&id, Dest::Unstar, cx),
                cx,
            ));
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(list: &[Item]) -> Vec<String> {
        list.iter()
            .filter_map(|i| match i {
                Item::Sub(l, _) | Item::Title(l) => Some(l.to_string()),
                Item::Choice { label, .. } => Some(label.to_string()),
                Item::Separator => None,
            })
            .collect()
    }

    #[test]
    fn each_kind_has_its_entries() {
        let person = labels(&items(Kind::Person, "Sam", None, false, false));
        assert_eq!(
            person,
            [
                "Détails de la conversation",
                "Copie",
                "Déplacer conversation",
                "Masquer Sam",
                "Ouvrir dans le navigateur",
                "Fermer la conversation",
            ]
        );
        let muted = Some(NotifyLevel::Muted);
        let hidden = labels(&items(Kind::Person, "Sam", muted, false, false));
        assert!(hidden.contains(&"Ne plus masquer Sam".to_string()));
        let group = labels(&items(Kind::Group, "a, b", None, false, false));
        assert!(group.contains(&"Les mentions uniquement".to_string()));
        assert!(!group.contains(&"Ouvrir dans le navigateur".to_string()));
        assert_eq!(group.last().unwrap(), "Fermer la conversation");
        let channel = labels(&items(Kind::Channel, "general", None, true, true));
        assert_eq!(channel[0], "Marquer comme lu");
        assert_eq!(channel.last().unwrap(), "Confirmer : quitter le canal");
    }

    #[test]
    fn only_the_current_choice_is_checked() {
        let checked = |level| {
            items(Kind::Channel, "general", level, false, false)
                .into_iter()
                .filter(|i| matches!(i, Item::Choice { checked: true, .. }))
                .count()
        };
        assert_eq!(checked(Some(NotifyLevel::Muted)), 1);
        assert_eq!(checked(None), 0);
    }

    #[test]
    fn menus_stay_in_the_window() {
        let size = (280.0, 300.0);
        let window = (1000.0, 700.0);
        assert_eq!(place((10.0, 20.0), size, window), (10.0, 20.0));
        assert_eq!(place((900.0, 690.0), size, window), (712.0, 392.0));
        assert!(beside(10.0, 1000.0) > 10.0);
        assert!(beside(700.0, 1000.0) < 700.0);
    }

    #[test]
    fn a_left_conversation_leaves_the_history() {
        let history: Vec<String> = ["a", "b", "c", "b"].map(String::from).to_vec();
        assert_eq!(
            forget(&history, 3, "b"),
            (vec!["a".to_string(), "c".to_string()], 1)
        );
        assert_eq!(forget(&history, 0, "a").1, 0);
    }
}
