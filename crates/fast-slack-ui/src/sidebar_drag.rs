//! Dragging a sidebar conversation onto another section.
use crate::app::SlackApp;
use crate::components::{mono_icon, user_avatar};
use crate::extras::Dest;
use fast_slack_core::{ChannelKind, SectionInfo, SlackChannel};
use gpui::{
    AnyElement, Context, Div, ElementId, Hsla, SharedString, Stateful, Window, div, prelude::*, px,
    rgba,
};

/// What the pointer carries.
pub struct Dragged {
    pub channel_id: String,
    dm: bool,
    starred: bool,
    section: Option<(usize, String)>,
}

impl Dragged {
    pub fn of(ch: &SlackChannel, sections: &[SectionInfo]) -> Self {
        // A section Slack did not describe cannot be left.
        let section = ch.section.clone().filter(|(position, label)| {
            sections
                .iter()
                .any(|s| !s.stars && s.position == *position && s.label == *label)
        });
        Self {
            channel_id: ch.id.clone(),
            dm: ch.kind == ChannelKind::Dm,
            starred: ch.starred,
            section,
        }
    }
}

/// A part of the sidebar that may take a conversation.
#[derive(Clone)]
pub enum Zone {
    Favorites,
    Section(SectionInfo),
    Channels,
    Dms,
}

/// Slack's rule, and never the section the conversation is already listed in.
fn accepts(d: &Dragged, zone: &Zone) -> bool {
    let filed = d.starred || d.section.is_some();
    match zone {
        Zone::Favorites => !d.starred,
        Zone::Section(s) => {
            d.starred
                || !d
                    .section
                    .as_ref()
                    .is_some_and(|(position, label)| *position == s.position && *label == s.label)
        }
        Zone::Channels => !d.dm && filed,
        Zone::Dms => d.dm && filed,
    }
}

#[derive(Clone)]
enum Mark {
    Icon(&'static str),
    Avatar(String, String, u32),
    Group(usize),
}

/// The copy of the row that follows the pointer.
#[derive(Clone)]
pub struct Ghost {
    mark: Mark,
    name: SharedString,
    bg: Hsla,
    text: Hsla,
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(230.0))
            .h(px(28.0))
            .px_2p5()
            .rounded(px(6.0))
            .bg(self.bg)
            .shadow_lg()
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(15.0))
            .text_color(self.text)
            .child(match &self.mark {
                Mark::Icon(path) => mono_icon(path, 15.0, self.text).into_any_element(),
                Mark::Avatar(id, initials, color) => {
                    user_avatar(id, initials.clone(), *color, 20.0, 4.0, 10.0).into_any_element()
                }
                Mark::Group(others) => div()
                    .flex_none()
                    .size(px(20.0))
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgba(0xFFFFFF26))
                    .text_size(px(11.0))
                    .child(others.to_string())
                    .into_any_element(),
            })
            .child(div().min_w_0().truncate().child(self.name.clone()))
    }
}

impl SlackApp {
    pub fn drag_ghost(&self, ch: &SlackChannel) -> Ghost {
        let mark = match ch.kind {
            ChannelKind::Public => Mark::Icon("icons/hash.svg"),
            ChannelKind::Private => Mark::Icon("icons/lock.svg"),
            ChannelKind::Dm if ch.member_ids.len() > 2 => Mark::Group(ch.member_ids.len() - 1),
            ChannelKind::Dm => {
                let peer = ch
                    .dm_peer_id(&self.current_user_id)
                    .and_then(|id| self.users.get(id));
                Mark::Avatar(
                    peer.map(|u| u.id.clone()).unwrap_or_default(),
                    peer.map_or_else(|| "DM".into(), |u| u.initials.clone()),
                    peer.map_or(0x1264A3, |u| u.avatar_color),
                )
            }
        };
        Ghost {
            mark,
            name: ch.name.clone().into(),
            bg: self.theme.sidebar_active.into(),
            text: self.theme.sidebar_text_active.into(),
        }
    }

    /// Wraps a section's header and rows; `None` takes nothing.
    pub fn drop_zone(
        &self,
        id: impl Into<ElementId>,
        zone: Option<Zone>,
        rows: Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let base = div()
            .id(id)
            .flex_none()
            .flex()
            .flex_col()
            .rounded(px(6.0))
            .children(rows);
        let Some(zone) = zone else { return base };
        let allowed = zone.clone();
        base.can_drop(move |value, _, _| {
            value
                .downcast_ref::<Dragged>()
                .is_some_and(|d| accepts(d, &allowed))
        })
        .drag_over::<Dragged>(|style, _, _, _| style.bg(rgba(0xFFFFFF1F)))
        .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| {
            let dest = match &zone {
                Zone::Favorites => Dest::Favorites,
                Zone::Section(s) => Dest::Section(s.clone()),
                Zone::Channels | Zone::Dms => Dest::Default,
            };
            this.dragging = None;
            this.move_conversation(&dragged.channel_id, dest, cx);
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(position: usize) -> Zone {
        Zone::Section(SectionInfo {
            id: "s".into(),
            position,
            name: "A".into(),
            label: "A".into(),
            emoji: String::new(),
            stars: false,
        })
    }

    fn dragged(dm: bool, starred: bool, filed: bool) -> Dragged {
        Dragged {
            channel_id: "C".into(),
            dm,
            starred,
            section: filed.then(|| (1, "A".to_string())),
        }
    }

    #[test]
    fn own_section_takes_nothing() {
        assert!(!accepts(&dragged(false, false, true), &section(1)));
        assert!(!accepts(&dragged(false, true, false), &Zone::Favorites));
        assert!(!accepts(&dragged(false, false, false), &Zone::Channels));
        assert!(!accepts(&dragged(true, false, false), &Zone::Dms));
    }

    #[test]
    fn destinations_follow_the_kind() {
        assert!(accepts(&dragged(false, false, true), &Zone::Channels));
        assert!(!accepts(&dragged(false, false, true), &Zone::Dms));
        assert!(accepts(&dragged(true, true, false), &Zone::Dms));
        assert!(!accepts(&dragged(true, true, false), &Zone::Channels));
        assert!(accepts(&dragged(false, false, true), &section(2)));
        // A favorite dragged back to its section leaves the favorites.
        assert!(accepts(&dragged(false, true, true), &section(1)));
        assert!(accepts(&dragged(true, false, false), &Zone::Favorites));
    }
}
