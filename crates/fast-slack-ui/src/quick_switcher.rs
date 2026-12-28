//! The search box: the search itself, then the people and conversations whose
//! name matches what is typed, as Slack lists them.
use crate::app::SlackApp;
use crate::components::{mono_icon, paused_badge, user_avatar};
use crate::markdown::split_custom_emojis;
use chrono::{DateTime, Datelike, Local};
use fast_slack_core::{BackendCommand, ChannelKind, SlackChannel, UserProfile};
use gpui::{
    AnyElement, Context, FontWeight, HighlightStyle, KeyDownEvent, SharedString, StyledText, div,
    img, prelude::*, px, rgba,
};
use std::collections::HashMap;

const LIMIT: usize = 30;

#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    /// A person, with the conversation with them if there is one.
    Person {
        user_id: String,
        channel_id: Option<String>,
    },
    /// Several people: matching names first.
    Group {
        channel_id: String,
        names: Vec<String>,
    },
    Channel(String),
}

/// Whether a conversation's name holds `query`, already in lower case.
pub fn channel_matches_query(ch: &SlackChannel, query_lower: &str) -> bool {
    ch.name.to_lowercase().contains(query_lower)
}

/// Lower case, without French accents: "wasil" finds "Wâsil".
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// The letters of `query`, in order, anywhere in `text`.
fn scattered(text: &str, query: &str) -> bool {
    let mut rest = text.chars();
    query.chars().all(|q| rest.any(|c| c == q))
}

/// People and conversations for `query`, already folded: those whose name
/// holds it, then their group conversations, the channels, and last the people
/// who only have its letters. Without a query, the latest conversations.
pub fn matches(
    query: &str,
    channels: &[&SlackChannel],
    users: &HashMap<String, UserProfile>,
    me: &str,
    latest: &HashMap<String, f64>,
) -> Vec<Found> {
    let direct: HashMap<&str, &str> = channels
        .iter()
        .filter(|c| c.kind == ChannelKind::Dm && c.member_ids.len() <= 2)
        .filter_map(|c| Some((c.dm_peer_id(me)?, c.id.as_str())))
        .collect();
    let group = |c: &SlackChannel| c.kind == ChannelKind::Dm && c.member_ids.len() > 2;
    let time = |id: &str| latest.get(id).copied().unwrap_or(0.0);

    if query.is_empty() {
        let mut recent: Vec<&&SlackChannel> = channels.iter().collect();
        recent.sort_by(|a, b| time(&b.id).total_cmp(&time(&a.id)));
        return recent
            .into_iter()
            .take(10)
            .map(|c| match c.dm_peer_id(me) {
                _ if group(c) => Found::Group {
                    channel_id: c.id.clone(),
                    names: c.name.split(", ").map(str::to_string).collect(),
                },
                Some(peer) if c.kind == ChannelKind::Dm => Found::Person {
                    user_id: peer.to_string(),
                    channel_id: Some(c.id.clone()),
                },
                _ => Found::Channel(c.id.clone()),
            })
            .collect();
    }

    // 0: a word starts with it, 1: it is inside, 2: only its letters are there.
    let rank = |user: &UserProfile| {
        let names = [&user.name, &user.real_name, &user.handle].map(|n| fold(n));
        if names.iter().any(|n| {
            n.split([' ', '.', '-', '_']).any(|w| w.starts_with(query)) || n.starts_with(query)
        }) {
            Some(0)
        } else if names.iter().any(|n| n.contains(query)) {
            Some(1)
        } else {
            names[..2].iter().any(|n| scattered(n, query)).then_some(2)
        }
    };
    let mut people: Vec<(u8, f64, &UserProfile)> = users
        .values()
        .filter(|u| (!u.deactivated && !u.bot) || direct.contains_key(u.id.as_str()))
        .filter_map(|u| {
            let talked = direct.get(u.id.as_str()).map_or(0.0, |id| time(id));
            Some((rank(u)?, talked, u))
        })
        .collect();
    people.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(b.1.total_cmp(&a.1))
            .then_with(|| a.2.name.cmp(&b.2.name))
    });
    let person = |u: &UserProfile| Found::Person {
        user_id: u.id.clone(),
        channel_id: direct.get(u.id.as_str()).map(|id| id.to_string()),
    };

    // Conversations with someone Slack no longer lists go by their own name.
    let unlisted = channels.iter().filter_map(|c| {
        let peer = c.dm_peer_id(me).filter(|p| direct.get(p) == Some(&c.id.as_str()))?;
        (!users.contains_key(peer) && fold(&c.name).contains(query)).then(|| Found::Person {
            user_id: peer.to_string(),
            channel_id: Some(c.id.clone()),
        })
    });

    let mut groups: Vec<(usize, &str, Found)> = channels
        .iter()
        .filter(|c| group(c))
        .filter_map(|c| {
            let (mut hit, other): (Vec<&str>, Vec<&str>) =
                c.name.split(", ").partition(|n| fold(n).contains(query));
            if hit.is_empty() {
                return None;
            }
            hit.extend(other);
            let names: Vec<String> = hit.into_iter().map(str::to_string).collect();
            let found = Found::Group { channel_id: c.id.clone(), names };
            Some((c.member_ids.len(), c.name.as_str(), found))
        })
        .collect();
    groups.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));

    let named = channels
        .iter()
        .filter(|c| c.kind != ChannelKind::Dm && fold(&c.name).contains(query))
        .map(|c| Found::Channel(c.id.clone()));

    people
        .iter()
        .filter(|p| p.0 < 2)
        .map(|p| person(p.2))
        .chain(unlisted)
        .chain(groups.into_iter().map(|g| g.2))
        .chain(named)
        .chain(people.iter().filter(|p| p.0 == 2).map(|p| person(p.2)))
        .take(LIMIT)
        .collect()
}

/// "11 oct. 2024"; the year is left out when it is this one.
fn short_date(ts: f64, now: DateTime<Local>) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ];
    if ts <= 0.0 {
        return None;
    }
    let at = DateTime::from_timestamp(ts as i64, 0)?.with_timezone(&Local);
    let day = format!("{} {}", at.day(), MONTHS[at.month0() as usize]);
    Some(if at.year() == now.year() {
        day
    } else {
        format!("{day} {}", at.year())
    })
}

/// A row of the box.
enum Row {
    Everywhere,
    Here,
    Found(Found),
}

impl SlackApp {
    fn switcher_rows(&self, query: &str) -> Vec<Row> {
        let mine: Vec<&SlackChannel> = self
            .channels
            .iter()
            .filter(|c| c.workspace_id == self.active_workspace_id)
            .collect();
        let mut rows = Vec::new();
        if !query.is_empty() {
            rows.push(Row::Everywhere);
            if self.active_channel().is_some() {
                rows.push(Row::Here);
            }
        }
        let found = matches(
            &fold(query),
            &mine,
            &self.users,
            &self.current_user_id,
            &self.dm_latest,
        );
        rows.extend(found.into_iter().map(Row::Found));
        rows
    }

    /// Asks for the faces and presence that the rows on show miss.
    pub fn ask_switcher_rows(&mut self, typed: &str) {
        const ON_SHOW: usize = 12;
        const PER_OPENING: usize = 30;
        let people: Vec<String> = self
            .switcher_rows(typed.trim())
            .into_iter()
            .filter_map(|row| match row {
                Row::Found(Found::Person { user_id, .. }) => Some(user_id),
                Row::Found(Found::Group { names, .. }) => {
                    let first = names.first()?;
                    self.users.values().find(|u| u.name == *first).map(|u| u.id.clone())
                }
                _ => None,
            })
            .take(ON_SHOW)
            .collect();
        let faces: Vec<String> = people
            .iter()
            .filter(|id| fast_slack_core::avatars::photo(id).is_none())
            .cloned()
            .collect();
        if !faces.is_empty() {
            self.backend.send(BackendCommand::LoadFaces { ids: faces });
        }
        let room = PER_OPENING.saturating_sub(self.switcher_asked.len());
        let ids: Vec<String> = people
            .into_iter()
            .filter(|id| !self.switcher_asked.contains(id))
            .take(room)
            .collect();
        if !ids.is_empty() {
            self.switcher_asked.extend(ids.iter().cloned());
            self.backend.send(BackendCommand::LoadPresence { ids });
        }
    }

    /// What Enter and a click do on the row at `index`.
    pub fn open_switcher_row(&mut self, query: &str, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.switcher_rows(query).into_iter().nth(index) else {
            return;
        };
        self.close_quick_switcher(cx);
        match row {
            Row::Everywhere => self.search_everywhere(query.to_string(), cx),
            Row::Here => self.search_here(query.to_string(), cx),
            Row::Found(Found::Person { channel_id: Some(id), .. }) => self.select_channel(id, cx),
            Row::Found(Found::Person { user_id, .. }) => self.open_person(user_id, cx),
            Row::Found(Found::Group { channel_id, .. } | Found::Channel(channel_id)) => {
                self.select_channel(channel_id, cx)
            }
        }
    }

    fn switcher_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let step: isize = match event.keystroke.key.as_str() {
            "up" => -1,
            "down" => 1,
            _ => return,
        };
        let query = self.switcher_input.read(cx).value().trim().to_string();
        let count = self.switcher_rows(&query).len() as isize;
        if count > 0 {
            self.switcher_selected =
                (self.switcher_selected as isize + step).rem_euclid(count) as usize;
            self.switcher_scroll.scroll_to_item(self.switcher_selected);
            cx.notify();
        }
        cx.stop_propagation();
    }

    /// A face with the presence in its corner, or the number of other people.
    fn switcher_face(&self, user: Option<&UserProfile>, others: Option<usize>) -> AnyElement {
        let t = self.theme;
        let photo = match user {
            Some(u) => user_avatar(&u.id, u.initials.clone(), u.avatar_color, 24.0, 5.0, 10.0),
            None => div().size(px(24.0)).rounded(px(5.0)).bg(t.reaction_bg),
        };
        let corner = match (others, user) {
            (Some(n), _) => Some(
                div()
                    .absolute()
                    .right(px(-5.0))
                    .bottom(px(-4.0))
                    .size(px(15.0))
                    .rounded(px(4.0))
                    .bg(t.reaction_bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(10.0))
                    .font_weight(FontWeight::BOLD)
                    .child(n.to_string()),
            ),
            (None, Some(u)) if self.dms.paused.contains(&u.id) => Some(
                paused_badge(u.online, t.presence_green, t.text_muted, t.surface_bg)
                    .absolute()
                    .right(px(-5.0))
                    .bottom(px(-5.0)),
            ),
            (None, Some(u)) => Some(
                div()
                    .absolute()
                    .right(px(-4.0))
                    .bottom(px(-3.0))
                    .size(px(11.0))
                    .rounded_full()
                    .border_2()
                    .border_color(if u.online { t.surface_bg } else { t.text_muted })
                    .bg(if u.online { t.presence_green } else { t.surface_bg }),
            ),
            _ => None,
        };
        div()
            .flex_none()
            .relative()
            .size(px(24.0))
            .child(photo)
            .children(corner)
            .into_any_element()
    }

    /// The line of a person or a conversation.
    fn found_line(&self, found: &Found, query: &str) -> gpui::Div {
        let t = self.theme;
        let line = div().flex().items_center().gap_2p5().min_w_0();
        let soft = |text: String| div().text_size(px(13.0)).text_color(t.text_muted).child(text);
        match found {
            Found::Person { user_id, channel_id } => {
                let user = self.users.get(user_id);
                let conversation = || {
                    let c = self.channels.iter().find(|c| Some(&c.id) == channel_id.as_ref());
                    c.map_or_else(|| user_id.clone(), |c| c.name.clone())
                };
                let mut name = user.map_or_else(conversation, |u| u.name.clone());
                if *user_id == self.current_user_id {
                    name.push_str(" (vous)");
                }
                let status = user.filter(|u| !u.status_emoji.is_empty()).map(|u| {
                    split_custom_emojis(&u.status_emoji).into_iter().map(|part| match part {
                        Ok(path) => img(path).size(px(15.0)).into_any_element(),
                        Err(text) => div().text_size(px(13.0)).child(text).into_any_element(),
                    })
                });
                line.child(self.switcher_face(user, None))
                    .child(div().flex_none().font_weight(FontWeight::BOLD).child(name))
                    .children(
                        user.filter(|u| !u.real_name.is_empty())
                            .map(|u| soft(format!("· {}", u.real_name))),
                    )
                    .children(status.into_iter().flatten())
                    .children(
                        user.filter(|u| !u.status_text.is_empty())
                            .map(|u| soft(u.status_text.clone()).truncate()),
                    )
            }
            Found::Group { channel_id, names } => {
                let face = names.first().and_then(|first| {
                    self.users.values().find(|u| u.name == *first)
                });
                let text = names.join(", ");
                // The names that matched come first and stand out.
                let strong: usize = names
                    .iter()
                    .take_while(|n| !query.is_empty() && fold(n).contains(query))
                    .map(|n| n.len() + 2)
                    .sum();
                let bold = HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                };
                let marks = (strong > 0).then(|| (0..strong - 2, bold));
                let date = self
                    .dm_latest
                    .get(channel_id)
                    .and_then(|ts| short_date(*ts, Local::now()));
                line.child(self.switcher_face(face, Some(names.len())))
                    .child(div().min_w_0().truncate().child(StyledText::new(text).with_highlights(marks)))
                    .children(date.map(|d| soft(format!("· {d}")).flex_none()))
            }
            Found::Channel(id) => {
                let channel = self.channels.iter().find(|c| c.id == *id);
                let icon = match channel.map(|c| c.kind) {
                    Some(ChannelKind::Private) => "icons/lock.svg",
                    _ => "icons/hash.svg",
                };
                line.child(
                    div()
                        .flex_none()
                        .size(px(24.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(mono_icon(icon, 15.0, t.text_muted)),
                )
                .child(channel.map(|c| c.name.clone()).unwrap_or_default())
            }
        }
    }

    fn switcher_chips(&self, cx: &mut Context<Self>) -> impl IntoElement {
        type Flip = fn(&mut crate::search_pane::SearchPane);
        let t = self.theme;
        let pane = &self.search_pane;
        let chips: [(&'static str, bool, Flip); 4] = [
            ("De moi", pane.from_me, |p| p.from_me = !p.from_me),
            ("M'inclut", pane.with_me, |p| p.with_me = !p.with_me),
            ("Dispose d'un lien", pane.has_link, |p| p.has_link = !p.has_link),
            ("Fils de discussion uniquement", pane.threads_only, |p| {
                p.threads_only = !p.threads_only
            }),
        ];
        div()
            .px_3()
            .pb_2p5()
            .flex()
            .flex_wrap()
            .gap_2()
            .border_b_1()
            .border_color(t.border_subtle)
            .children(chips.into_iter().map(|(label, on, flip)| {
                div()
                    .id(label)
                    .px_2p5()
                    .py_1()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(if on { t.link_blue } else { t.border })
                    .text_color(if on { t.link_blue } else { t.text_muted })
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .cursor_pointer()
                    .hover(|s| s.bg(t.surface_hover))
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        flip(&mut this.search_pane);
                        this.run_search(cx);
                        cx.notify();
                    }))
            }))
    }

    pub fn render_quick_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let typed = self.switcher_input.read(cx).value().trim().to_string();
        let folded = fold(&typed);
        let t = self.theme;
        let rows = self.switcher_rows(&typed);
        let selected = self.switcher_selected.min(rows.len().saturating_sub(1));
        let nobody = !rows.iter().any(|r| matches!(r, Row::Found(_)));
        let channel = self.active_channel();
        let here = channel.map(|c| c.name.clone()).unwrap_or_default();

        let last_action = rows.iter().rposition(|r| !matches!(r, Row::Found(_)));
        let mut lines: Vec<AnyElement> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let action = |label: String| {
                div()
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .child(
                        div()
                            .flex_none()
                            .size(px(24.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(mono_icon("icons/search.svg", 16.0, t.text_muted)),
                    )
                    .child(label)
                    .child(div().font_weight(FontWeight::BOLD).child(typed.clone()))
            };
            let content = match row {
                Row::Everywhere => action("Afficher les résultats pour :".into()),
                Row::Here => action(format!("Afficher les résultats dans {here} pour :")),
                Row::Found(found) => self.found_line(found, &folded),
            };
            let query = typed.clone();
            let line = div()
                .id(SharedString::from(format!("qs-row-{i}")))
                .flex_none()
                .h(px(40.0))
                .px_4()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .overflow_hidden()
                .text_size(px(15.0))
                .text_color(t.text_primary)
                .cursor_pointer()
                .when(i == selected, |d| d.bg(t.surface_hover))
                .hover(|s| s.bg(t.surface_hover))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_switcher_row(&query, i, cx);
                }))
                .child(content)
                .when(i == selected, |d| {
                    d.child(div().flex_none().text_size(px(12.0)).text_color(t.text_muted).child("Enter"))
                });
            lines.push(
                div()
                    .flex_none()
                    .when(Some(i) == last_action, |d| {
                        d.border_b_1().border_color(t.border_subtle)
                    })
                    .child(line)
                    .into_any_element(),
            );
        }
        // Only words were typed: show some of what was said here.
        if nobody && !typed.is_empty() && !self.search_pane.everywhere && self.search_pane.query == typed
        {
            let cards = channel.map(|c| self.box_hits(&c.id, cx)).unwrap_or_default();
            if !cards.is_empty() {
                lines.push(
                    div()
                        .px_3()
                        .py_2()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .children(cards)
                        .into_any_element(),
                );
            }
        }

        div()
            .id("quick-switcher-backdrop")
            .occlude()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000099))
            .flex()
            .justify_center()
            .items_start()
            .pt(px(60.0))
            .on_click(cx.listener(|this, _, _, cx| {
                this.close_quick_switcher(cx);
            }))
            .child(
                div()
                    .id("quick-switcher-dialog")
                    .w(px(760.0))
                    .max_h(px(680.0))
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .rounded(px(12.0))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .on_key_down(cx.listener(|this, event, _, cx| this.switcher_key(event, cx)))
                    .child(
                        div()
                            .flex_none()
                            .h(px(52.0))
                            .px_4()
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .child(mono_icon("icons/search.svg", 18.0, t.text_muted))
                            .child(div().flex_1().min_w_0().child(self.switcher_input.clone()))
                            .child(
                                div()
                                    .id("qs-clear")
                                    .text_size(px(13.0))
                                    .text_color(t.text_muted)
                                    .cursor_pointer()
                                    .child(if typed.is_empty() { "Fermer" } else { "Effacer" })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.switcher_input.read(cx).value().is_empty() {
                                            this.close_quick_switcher(cx);
                                        } else {
                                            this.switcher_selected = 0;
                                            this.switcher_input.update(cx, |input, cx| input.clear(cx));
                                            cx.notify();
                                        }
                                    })),
                            ),
                    )
                    .child(self.switcher_chips(cx))
                    .child(
                        div()
                            .id("qs-list")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.switcher_scroll)
                            .flex()
                            .flex_col()
                            .py_1p5()
                            .children(lines),
                    )
                    .child(
                        div()
                            .flex_none()
                            .h(px(34.0))
                            .px_4()
                            .border_t_1()
                            .border_color(t.border_subtle)
                            .flex()
                            .items_center()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .child("↑ ↓ Sélectionner · ↵ Ouvrir · esc Fermer"),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fast_slack_core::CanvasDoc;

    fn chat(id: &str, name: &str, kind: ChannelKind, members: &[&str]) -> SlackChannel {
        SlackChannel {
            id: id.into(),
            cid: format!("messaging:{id}"),
            channel_type: "messaging".into(),
            workspace_id: "w".into(),
            kind,
            name: name.into(),
            topic: String::new(),
            starred: false,
            section: None,
            member_ids: members.iter().map(|m| m.to_string()).collect(),
            messages: Vec::new(),
            threads: HashMap::new(),
            canvas: CanvasDoc::default_for(name),
            active_huddle_users: Vec::new(),
            unread_count: 0,
            mention_count: 0,
        }
    }

    fn person(id: &str, name: &str, real: &str) -> (String, UserProfile) {
        let mut user = UserProfile::fallback(id);
        user.name = name.into();
        user.real_name = real.into();
        user.handle = id.to_lowercase();
        (id.into(), user)
    }

    #[test]
    fn people_come_first_then_their_groups_then_loose_matches() {
        let users = HashMap::from([
            person("U1", "Gus", "Augustin Marchand"),
            person("U2", "Guillaume", "Guillaume Vinson"),
            person("U3", "Zoé", "Zoé Martin"),
        ]);
        let dm = chat("D1", "Gus", ChannelKind::Dm, &["ME", "U1"]);
        let big = chat("G2", "Alex, Gus, Zoé", ChannelKind::Dm, &["ME", "A", "U1", "U3"]);
        let small = chat("G1", "Alex, Gus", ChannelKind::Dm, &["ME", "A", "U1"]);
        let channel = chat("C1", "gustave", ChannelKind::Public, &[]);
        let all = [&big, &dm, &small, &channel];
        let found = matches("gus", &all, &users, "ME", &HashMap::new());
        let group = |id: &str, names: &[&str]| Found::Group {
            channel_id: id.into(),
            names: names.iter().map(|n| n.to_string()).collect(),
        };
        assert_eq!(
            found,
            vec![
                Found::Person { user_id: "U1".into(), channel_id: Some("D1".into()) },
                group("G1", &["Gus", "Alex"]),
                group("G2", &["Gus", "Alex", "Zoé"]),
                Found::Channel("C1".into()),
                Found::Person { user_id: "U2".into(), channel_id: None },
            ]
        );
        assert_eq!(matches("zoe", &[], &users, "ME", &HashMap::new()).len(), 1);
    }

    #[test]
    fn without_a_query_the_latest_conversations_are_listed() {
        let old = chat("C1", "a", ChannelKind::Public, &[]);
        let new = chat("C2", "b", ChannelKind::Public, &[]);
        let latest = HashMap::from([("C2".to_string(), 2.0), ("C1".to_string(), 1.0)]);
        let found = matches("", &[&old, &new], &HashMap::new(), "ME", &latest);
        assert_eq!(found, vec![Found::Channel("C2".into()), Found::Channel("C1".into())]);
    }
}
