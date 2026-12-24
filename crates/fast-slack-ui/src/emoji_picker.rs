//! Emoji picker: a modal with one tab per category, like Slack's.

use crate::app::SlackApp;
use fast_slack_core::BackendCommand;
use gpui::{
    Context, Focusable, FontWeight, SharedString, Window, div, img, prelude::*, px, rgb, rgba,
};
use std::path::PathBuf;

/// Cells added by each "Afficher plus".
const PAGE: usize = 180;
/// Emojis kept in the "often used" tab.
const FREQUENT: usize = 36;

const TABS: [(&str, &str); 10] = [
    ("🕘", "Fréquemment utilisés"),
    ("😀", "Smileys et personnes"),
    ("🌿", "Animaux et nature"),
    ("🍔", "Nourriture et boissons"),
    ("✈️", "Voyages et lieux"),
    ("⚽", "Activités"),
    ("💡", "Objets"),
    ("☮️", "Symboles"),
    ("🚩", "Drapeaux"),
    ("✨", "Emojis de l'équipe"),
];
const CUSTOM_TAB: usize = 9;

/// Offered until some have been used.
const STARTERS: [&str; 18] = [
    "white_check_mark",
    "eyes",
    "raised_hands",
    "pray",
    "clap",
    "bulb",
    "dart",
    "wave",
    "+1",
    "tada",
    "mega",
    "ok",
    "rotating_light",
    "rocket",
    "fire",
    "heart",
    "100",
    "joy",
];

/// `name` is what Slack calls the emoji; a custom one has no `glyph`.
#[derive(Clone)]
struct Cell {
    name: String,
    glyph: Option<&'static str>,
}

impl Cell {
    fn custom(name: &str) -> Self {
        Self {
            name: name.to_string(),
            glyph: None,
        }
    }

    fn standard(e: &'static emojis::Emoji) -> Option<Self> {
        Some(Self {
            name: e.shortcode()?.to_string(),
            glyph: Some(e.as_str()),
        })
    }

    fn named(name: &str, custom: &[String]) -> Option<Self> {
        if custom.iter().any(|c| c == name) {
            return Some(Self::custom(name));
        }
        fast_slack_core::emoji_char(name)
            .and_then(emojis::get)
            .and_then(Self::standard)
    }
}

fn frequent_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join("Library/Application Support/Fast Slack/frequent_emojis"))
}

/// (name, uses), most used first.
fn frequent() -> Vec<(String, u32)> {
    let text = frequent_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let (name, count) = l.split_once('\t')?;
            Some((name.to_string(), count.parse().ok()?))
        })
        .collect()
}

fn remember(name: &str) {
    let mut all = frequent();
    match all.iter_mut().find(|(n, _)| n == name) {
        Some(entry) => entry.1 = entry.1.saturating_add(1),
        None => all.push((name.to_string(), 1)),
    }
    all.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let text: String = all
        .iter()
        .take(100)
        .map(|(n, c)| format!("{n}\t{c}\n"))
        .collect();
    let Some(path) = frequent_path() else { return };
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let _ = std::fs::write(path, text);
}

impl SlackApp {
    pub fn open_emoji_picker(
        &mut self,
        react_to: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.emoji_picker.as_ref() == Some(&react_to) {
            self.emoji_picker = None;
        } else {
            self.emoji_picker = Some(react_to);
            self.emoji_tab = 0;
            self.emoji_shown = PAGE;
            self.emoji_input.update(cx, |input, cx| input.clear(cx));
            let focus = self.emoji_input.read(cx).focus_handle(cx);
            window.focus(&focus);
            self.load_shown_emojis(cx);
        }
        cx.notify();
    }

    fn close_emoji_picker(&mut self, cx: &mut Context<Self>) {
        self.emoji_picker = None;
        cx.notify();
    }

    /// (title, cells to draw, whether there are more).
    fn emoji_page(&self, cx: &Context<Self>) -> (&'static str, Vec<Cell>, bool) {
        let query = self.emoji_input.read(cx).value().trim().to_lowercase();
        let custom = self.custom_emojis.as_slice();
        let tab = self.emoji_tab.min(TABS.len() - 1);
        let (title, mut cells): (_, Vec<Cell>) = if !query.is_empty() {
            let ours = custom
                .iter()
                .filter(|n| n.contains(&query))
                .map(|n| Cell::custom(n));
            let standard = emojis::iter()
                .filter(|e| {
                    e.shortcodes().any(|s| s.contains(&query)) || e.name().contains(&query)
                })
                .filter_map(Cell::standard);
            (
                "Résultats",
                ours.chain(standard).take(self.emoji_shown + 1).collect(),
            )
        } else if tab == 0 {
            let mut names: Vec<String> = frequent().into_iter().map(|(n, _)| n).collect();
            for starter in STARTERS {
                if !names.iter().any(|n| n == starter) {
                    names.push(starter.to_string());
                }
            }
            let cells = names
                .iter()
                .filter_map(|n| Cell::named(n, custom))
                .take(FREQUENT)
                .collect();
            (TABS[tab].1, cells)
        } else if tab == CUSTOM_TAB {
            let cells = custom
                .iter()
                .take(self.emoji_shown + 1)
                .map(|n| Cell::custom(n))
                .collect();
            (TABS[tab].1, cells)
        } else {
            use emojis::Group::*;
            let groups: &[emojis::Group] = match tab {
                1 => &[SmileysAndEmotion, PeopleAndBody],
                2 => &[AnimalsAndNature],
                3 => &[FoodAndDrink],
                4 => &[TravelAndPlaces],
                5 => &[Activities],
                6 => &[Objects],
                7 => &[Symbols],
                _ => &[Flags],
            };
            let cells = groups
                .iter()
                .flat_map(|g| g.emojis())
                .filter_map(Cell::standard)
                .take(self.emoji_shown + 1)
                .collect();
            (TABS[tab].1, cells)
        };
        let more = cells.len() > self.emoji_shown;
        cells.truncate(self.emoji_shown);
        (title, cells, more)
    }

    pub fn load_shown_emojis(&mut self, cx: &mut Context<Self>) {
        let (_, cells, _) = self.emoji_page(cx);
        let names = cells
            .into_iter()
            .filter(|c| c.glyph.is_none())
            .map(|c| c.name)
            .collect();
        self.backend.send(BackendCommand::LoadEmojis { names });
    }

    fn pick_emoji(&mut self, cell: &Cell, window: &mut Window, cx: &mut Context<Self>) {
        remember(&cell.name);
        let name = cell.name.clone();
        match self.emoji_picker.take().flatten() {
            Some(target) if target == crate::profile_menu::STATUS_PICK => {
                self.status_emoji_picked(name, window, cx);
            }
            Some(message_id) => {
                let reacted = self.active_channel().is_some_and(|ch| {
                    ch.messages
                        .iter()
                        .chain(ch.threads.values().flatten())
                        .any(|m| {
                            m.id == message_id
                                && m.reactions
                                    .iter()
                                    .any(|r| r.kind == name && r.reacted_by_me)
                        })
                });
                self.toggle_reaction(message_id, name, reacted, cx);
            }
            None => {
                let text = cell
                    .glyph
                    .map_or_else(|| format!(":{name}: "), str::to_string);
                self.composer_input
                    .update(cx, |input, cx| input.insert_str(&text, cx));
                let focus = self.composer_input.read(cx).focus_handle(cx);
                window.focus(&focus);
            }
        }
        cx.notify();
    }

    /// Covers the window: a click outside the panel closes it.
    pub fn render_emoji_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let searching = !self.emoji_input.read(cx).value().trim().is_empty();
        let (title, cells, more) = self.emoji_page(cx);

        let tabs = TABS.iter().enumerate().map(|(i, (icon, _))| {
            let active = !searching && i == self.emoji_tab;
            div()
                .id(SharedString::from(format!("emoji-tab-{i}")))
                .w(px(38.0))
                .h(px(36.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(17.0))
                .border_b_2()
                .border_color(if active {
                    rgb(0x1D9BD1).into()
                } else {
                    gpui::transparent_black()
                })
                .cursor_pointer()
                .hover(|s| s.bg(t.surface_hover))
                .child(*icon)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.emoji_tab = i;
                    this.emoji_shown = PAGE;
                    this.emoji_input.update(cx, |input, cx| input.clear(cx));
                    this.load_shown_emojis(cx);
                    cx.notify();
                }))
        });

        let cells = cells.into_iter().map(|cell| {
            let kind = if cell.glyph.is_some() { "std" } else { "custom" };
            let button = div()
                .id(SharedString::from(format!("{kind}-{}", cell.name)))
                .size(px(40.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.0))
                .cursor_pointer()
                .hover(|s| s.bg(t.surface_hover));
            let button = match cell.glyph {
                Some(glyph) => button.text_size(px(24.0)).child(glyph),
                None => match fast_slack_core::avatars::photo(&format!(":{}:", cell.name)) {
                    Some(path) => button.child(img(path).size(px(26.0))),
                    // Still downloading.
                    None => button.text_color(t.text_muted).child("…"),
                },
            };
            button.on_click(cx.listener(move |this, _, window, cx| {
                this.pick_emoji(&cell, window, cx);
            }))
        });

        let panel = div()
            .w(px(392.0))
            .rounded(px(10.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .shadow_lg()
            .flex()
            .flex_col()
            // Clicks in here must not reach the backdrop.
            .occlude()
            .child(
                div()
                    .flex()
                    .px_1()
                    .border_b_1()
                    .border_color(t.border)
                    .children(tabs),
            )
            .child(
                div()
                    .mx_3()
                    .mt_3()
                    .px_2()
                    .py_1p5()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(rgb(0x1D9BD1))
                    .text_color(t.text_primary)
                    .child(self.emoji_input.clone()),
            )
            .child(
                div()
                    .mx_4()
                    .mt_2()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text_primary)
                    .child(title),
            )
            .child(
                div()
                    // A new id per tab so that each one starts at the top.
                    .id(SharedString::from(format!("emoji-grid-{}", self.emoji_tab)))
                    .h(px(320.0))
                    .px_4()
                    .py_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_wrap()
                    .content_start()
                    .children(cells)
                    .when(more, |d| {
                        d.child(
                            div()
                                .id("emoji-more")
                                .w_full()
                                .py_2()
                                .flex()
                                .justify_center()
                                .cursor_pointer()
                                .text_size(px(13.0))
                                .text_color(rgb(0x1D9BD1))
                                .child("Afficher plus")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.emoji_shown += PAGE;
                                    this.load_shown_emojis(cx);
                                    cx.notify();
                                })),
                        )
                    }),
            );

        div()
            .id("emoji-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000066))
            .occlude()
            .on_click(cx.listener(|this, _, _, cx| this.close_emoji_picker(cx)))
            .child(panel)
    }
}
