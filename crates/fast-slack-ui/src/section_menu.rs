//! The header button showing where the conversation is filed, and its
//! "Déplacer vers…" menu.
use crate::app::SlackApp;
use crate::components::mono_icon;
use crate::extras::{Dest, section_icon};
use fast_slack_core::{Action, Place, Places, SectionInfo, SlackChannel};
use gpui::{Context, Focusable, Stateful, div, prelude::*, px, rgb};

const STAR_YELLOW: u32 = 0xECB22E;

impl SlackApp {
    /// The custom section a conversation is shown in.
    fn section_of(&self, channel: &SlackChannel) -> Option<&SectionInfo> {
        let (position, label) = channel.section.as_ref()?;
        self.sections
            .iter()
            .find(|s| !s.stars && s.position == *position && s.label == *label)
    }

    fn place_of(&self, channel: &SlackChannel) -> Place {
        if channel.starred {
            return Place::Favorites;
        }
        self.section_of(channel)
            .map_or(Place::Default, |s| Place::Section(s.id.clone()))
    }

    /// Writes the place to show into the conversation.
    pub fn show_place(&mut self, channel_id: &str) {
        let Some(place) = self.places.get(channel_id).map(|p| p.shown().clone()) else {
            return;
        };
        let section = match &place {
            Place::Section(id) => self
                .sections
                .iter()
                .find(|s| s.id == *id)
                .map(|s| (s.position, s.label.clone())),
            _ => None,
        };
        if let Some(channel) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            channel.starred = place == Place::Favorites;
            channel.section = section;
        }
    }

    /// Records a move of a conversation and returns what it was in.
    fn record_move(&mut self, channel_id: &str, target: Option<Place>) -> Option<Place> {
        let was = self.place_of(self.channels.iter().find(|c| c.id == channel_id)?);
        self.places
            .entry(channel_id.to_string())
            .or_insert_with(|| Places::new(was.clone()))
            .push(target);
        Some(was)
    }

    /// Files the open conversation in exactly one place.
    pub fn move_to(&mut self, target: Place, cx: &mut Context<Self>) {
        self.section_menu_open = false;
        let channel_id = self.active_channel_id.clone();
        self.move_channel(channel_id, target, cx);
    }

    /// From the right-click menu or a drag, for any conversation.
    pub fn move_conversation(&mut self, channel_id: &str, dest: Dest, cx: &mut Context<Self>) {
        let target = match dest {
            Dest::Favorites => Place::Favorites,
            Dest::Section(s) => Place::Section(s.id),
            Dest::Unstar | Dest::Default => Place::Default,
        };
        self.move_channel(channel_id.to_string(), target, cx);
    }

    fn move_channel(&mut self, channel_id: String, target: Place, cx: &mut Context<Self>) {
        cx.notify();
        let channel = self.channels.iter().find(|c| c.id == channel_id);
        if channel.is_none_or(|c| self.place_of(c) == target) {
            return;
        }
        let Some(was) = self.record_move(&channel_id, Some(target.clone())) else {
            return;
        };
        let to = match &target {
            Place::Section(id) => Some(id.clone()),
            _ => None,
        };
        // A closed section would hide what was just moved into it.
        if let Some(s) = self.sections.iter().find(|s| Some(&s.id) == to.as_ref()) {
            self.closed_sections.remove(&s.label);
            crate::app::remember_closed_sections(&self.closed_sections);
        }
        self.show_place(&channel_id);
        self.act(Action::Move {
            channel_id,
            from: match was {
                Place::Section(id) => Some(id),
                _ => None,
            },
            to,
            star: Some(target == Place::Favorites),
        });
    }

    /// From the right-click menu when it is open, else for the open conversation.
    pub fn create_section(&mut self, name: String, cx: &mut Context<Self>) {
        self.section_menu_open = false;
        cx.notify();
        let channel_id = self
            .dismiss_context_menu()
            .unwrap_or_else(|| self.active_channel_id.clone());
        let Some(was) = self.record_move(&channel_id, None) else {
            return;
        };
        self.act(Action::NewSection {
            name,
            channel_id,
            unstar: was == Place::Favorites,
            from: match was {
                Place::Section(id) => Some(id),
                _ => None,
            },
        });
    }

    /// Slack accepted a move; `section_id` is the section it just created.
    pub fn moved(&mut self, channel_id: &str, section_id: Option<String>) {
        if let Some(places) = self.places.get_mut(channel_id) {
            places.done(section_id);
            self.show_place(channel_id);
        }
    }

    /// Slack refused a move: show the conversation where it still is.
    pub fn move_failed(&mut self, channel_id: &str, star_done: bool) {
        if let Some(places) = self.places.get_mut(channel_id) {
            places.failed(star_done);
            self.show_place(channel_id);
        }
    }

    /// Opens or closes the menu, the new section field folded.
    pub fn toggle_section_menu(&mut self, cx: &mut Context<Self>) {
        self.section_menu_open = !self.section_menu_open;
        self.section_creating = false;
        self.section_input.update(cx, |input, cx| input.clear(cx));
        cx.notify();
    }

    /// Left of the conversation name: the icon of where it is filed.
    pub fn section_button(&self, channel: &SlackChannel, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let t = self.theme;
        let icon = if channel.starred {
            mono_icon("icons/star-filled.svg", 15.0, rgb(STAR_YELLOW)).into_any_element()
        } else if channel.section.is_some() {
            match self.section_of(channel) {
                Some(s) => section_icon(s, t.text_secondary).into_any_element(),
                None => mono_icon("icons/list.svg", 15.0, t.text_secondary).into_any_element(),
            }
        } else {
            mono_icon("icons/star.svg", 15.0, t.text_muted).into_any_element()
        };
        div()
            .id("header-section-btn")
            .flex_none()
            .size(px(28.0))
            .rounded(px(6.0))
            .bg(t.surface_hover)
            .border_1()
            .border_color(t.border_subtle)
            .hover(|s| s.border_color(t.border))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(14.0))
            .cursor_pointer()
            .child(icon)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_section_menu(cx)))
    }

    /// Slack's "Move to…" list, under the header button.
    pub fn section_menu(&self, max_height: gpui::Pixels, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let t = self.theme;
        let current = self
            .active_channel()
            .map_or(Place::Default, |c| self.place_of(c));
        // Name of what holds the conversation, for the removal row.
        let holder = match &current {
            Place::Default => None,
            Place::Favorites => Some("Favoris".to_string()),
            Place::Section(id) => self
                .sections
                .iter()
                .find(|s| s.id == *id)
                .map(|s| s.name.clone()),
        };
        let row = move |id: (&'static str, usize)| {
            div()
                .id(id)
                .flex_none()
                .px_3()
                .py_1()
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .hover(|s| s.bg(t.surface_hover))
                .text_size(px(14.0))
                .text_color(t.text_primary)
        };
        let destination = |i: usize, icon: gpui::Div, name: String, target: Place, cx: &mut Context<Self>| {
            let checked = target == current;
            row(("section", i))
                .child(icon)
                .child(div().flex_1().min_w_0().truncate().child(name))
                .when(checked, |d| {
                    d.text_color(t.link_blue)
                        .child(mono_icon("icons/check.svg", 15.0, t.link_blue))
                })
                .on_click(cx.listener(move |this, _, _, cx| this.move_to(target.clone(), cx)))
        };
        let mut rows: Vec<_> = self
            .sections
            .iter()
            .filter(|s| !s.stars)
            .enumerate()
            .map(|(i, s)| {
                let icon = section_icon(s, t.text_muted);
                destination(i, icon, s.name.clone(), Place::Section(s.id.clone()), cx)
            })
            .collect();
        // Favorites last, as in Slack.
        let star = div()
            .flex_none()
            .w(px(20.0))
            .flex()
            .justify_center()
            .child(mono_icon("icons/star.svg", 15.0, t.text_muted));
        rows.push(destination(rows.len(), star, "Favoris".into(), Place::Favorites, cx));
        let separator = || div().flex_none().my_1().h(px(1.0)).bg(t.border);
        div()
            .id("section-menu")
            .occlude()
            .absolute()
            .top(px(44.0))
            .left(px(20.0))
            .w(px(300.0))
            .max_h(max_height)
            .overflow_y_scroll()
            .py_1()
            .rounded(px(8.0))
            .bg(t.surface_bg)
            .border_1()
            .border_color(t.border)
            .shadow_lg()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px_3()
                    .py_1()
                    .text_size(px(12.0))
                    .text_color(t.text_muted)
                    .child("Déplacer vers…"),
            )
            .children(rows)
            .child(separator())
            .child(if self.section_creating {
                div()
                    .flex_none()
                    .px_3()
                    .py_1()
                    .child(self.section_input.clone())
                    .into_any_element()
            } else {
                row(("new-section", 0))
                    .child("+ Créer une nouvelle section")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.section_creating = true;
                        window.focus(&this.section_input.focus_handle(cx));
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .when_some(holder, |d, name| {
                d.child(
                    row(("remove", 0))
                        .child(format!("Supprimer de {name}"))
                        .on_click(cx.listener(|this, _, _, cx| this.move_to(Place::Default, cx))),
                )
            })
    }
}
