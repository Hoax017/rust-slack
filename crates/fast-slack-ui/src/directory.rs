//! "Répertoires": people, channels, user groups and outside organisations,
//! as a full page.

use crate::app::{NavTab, SlackApp};
use crate::components::{mono_icon, user_avatar};
use crate::text_input::{SlackTextInput, TextInputEvent};
use fast_slack_core::{
    Action, BackendCommand, DirChannel, DirGroup, DirOrg, DirectoryRequest, DirectoryTab,
    DirectoryUpdate, UserProfile,
};
use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, ObjectFit, SharedString, Stateful,
    StyledImage, Window, div, img, prelude::*, px, rgb, uniform_list,
};
use std::collections::HashSet;
use std::ops::Range;

const CARD_W: f32 = 190.0;
const GAP: f32 = 16.0;
/// The rail, the sidebar and the page's own padding.
const BESIDE: f32 = 390.0;

const TABS: [(DirectoryTab, &str, &str); 4] = [
    (DirectoryTab::People, "Personnes", "Rechercher des personnes"),
    (DirectoryTab::Channels, "Canaux", "Rechercher des canaux"),
    (DirectoryTab::Groups, "Groupes d'utilisateurs", "Rechercher par nom d'équipe"),
    (DirectoryTab::External, "Externe(s)", "Rechercher une personne ou une entreprise"),
];

pub struct Directory {
    tab: DirectoryTab,
    search: Option<Entity<SlackTextInput>>,
    channels: Option<Vec<DirChannel>>,
    groups: Option<Vec<DirGroup>>,
    orgs: Option<Vec<DirOrg>>,
    failed: Option<(DirectoryTab, String)>,
    /// Groups and organisations unfolded.
    open: HashSet<String>,
    only_mine: bool,
    hide_disabled: bool,
}

impl Default for Directory {
    fn default() -> Self {
        Self {
            tab: DirectoryTab::People,
            search: None,
            channels: None,
            groups: None,
            orgs: None,
            failed: None,
            open: HashSet::new(),
            only_mine: false,
            hide_disabled: false,
        }
    }
}

fn holds(query: &str, fields: &[&str]) -> bool {
    let query = query.trim().to_lowercase();
    fields.iter().any(|f| f.to_lowercase().contains(&query))
}

/// Living people whose name, handle or title holds `query`, by name.
fn listed<'a>(users: impl Iterator<Item = &'a UserProfile>, query: &str) -> Vec<&'a UserProfile> {
    let mut found: Vec<&UserProfile> = users
        .filter(|u| !u.deactivated && !u.bot)
        .filter(|u| holds(query, &[&u.name, &u.handle, &u.title]))
        .collect();
    found.sort_by_cached_key(|u| u.name.to_lowercase());
    found
}

fn members(n: u64) -> String {
    if n == 1 {
        "1 membre".into()
    } else {
        format!("{n} membres")
    }
}

impl SlackApp {
    pub fn open_directory(&mut self, cx: &mut Context<Self>) {
        if self.directory.search.is_none() {
            let input = cx.new(|cx| SlackTextInput::new(TABS[0].2, false, cx));
            cx.subscribe(&input, |_, _, _: &TextInputEvent, cx| cx.notify())
                .detach();
            self.directory.search = Some(input);
        }
        self.open_view(NavTab::Directory, cx);
        self.directory_tab(self.directory.tab, cx);
    }

    /// Shows a tab and reads its list again.
    fn directory_tab(&mut self, tab: DirectoryTab, cx: &mut Context<Self>) {
        self.directory.tab = tab;
        self.directory.failed = None;
        if let (Some(input), Some((_, _, hint))) =
            (&self.directory.search, TABS.iter().find(|t| t.0 == tab))
        {
            input.update(cx, |i, cx| {
                i.clear(cx);
                i.set_placeholder(*hint, cx);
            });
        }
        if tab != DirectoryTab::People {
            self.act(Action::Directory(DirectoryRequest::List(tab)));
        }
        cx.notify();
    }

    pub fn directory_update(&mut self, update: DirectoryUpdate) {
        match update {
            DirectoryUpdate::Channels(list) => self.directory.channels = Some(list),
            DirectoryUpdate::Groups(list) => self.directory.groups = Some(list),
            DirectoryUpdate::External(list) => self.directory.orgs = Some(list),
            DirectoryUpdate::Failed(tab, error) => self.directory.failed = Some((tab, error)),
        }
    }

    pub fn render_directory(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let tab = self.directory.tab;
        let search = self.directory.search.clone();
        if let Some(input) = &search {
            input.update(cx, |i, cx| {
                i.set_colors(t.text_primary, t.text_muted, t.link_blue, cx)
            });
        }
        let query = search
            .as_ref()
            .map_or_else(String::new, |i| i.read(cx).value().to_string());
        let tabs = TABS.iter().enumerate().map(|(i, (each, label, _))| {
            let each = *each;
            div()
                .id(("directory-tab", i))
                .pb_1p5()
                .border_b_2()
                .border_color(if each == tab {
                    t.text_primary
                } else {
                    gpui::transparent_black()
                })
                .cursor_pointer()
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if each == tab {
                    t.text_primary
                } else {
                    t.text_muted
                })
                .child(*label)
                .on_click(cx.listener(move |this, _, _, cx| this.directory_tab(each, cx)))
        })
        .collect::<Vec<_>>();
        let failed = self
            .directory
            .failed
            .as_ref()
            .filter(|(of, _)| *of == tab)
            .map(|(_, error)| error.clone());
        let body = match failed {
            Some(error) => self.directory_note(error),
            None => match tab {
                DirectoryTab::People => self.directory_people(&query, window, cx),
                DirectoryTab::Channels => self.directory_channels(&query, cx),
                DirectoryTab::Groups => self.directory_groups(&query, cx),
                DirectoryTab::External => self.directory_external(&query, cx),
            },
        };

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(t.canvas_bg)
            .flex()
            .flex_col()
            .px_6()
            .pt_4()
            .gap_3()
            .child(
                div()
                    .text_size(px(20.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text_primary)
                    .child("Répertoires"),
            )
            .child(
                div()
                    .flex()
                    .gap_5()
                    .border_b_1()
                    .border_color(t.border_subtle)
                    .children(tabs),
            )
            .child(
                div()
                    .h(px(36.0))
                    .flex_none()
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(t.border)
                    .child(mono_icon("icons/search.svg", 15.0, t.text_muted))
                    .children(search.map(|input| div().flex_1().child(input))),
            )
            .child(body)
            .into_any_element()
    }

    fn directory_note(&self, text: impl Into<SharedString>) -> AnyElement {
        div()
            .py_2()
            .text_size(px(13.0))
            .text_color(self.theme.text_muted)
            .child(text.into())
            .into_any_element()
    }

    fn chip(&self, id: &'static str, label: &'static str, on: bool) -> Stateful<gpui::Div> {
        let t = self.theme;
        div()
            .id(id)
            .px_3()
            .py_1()
            .rounded(px(8.0))
            .border_1()
            .border_color(if on { t.link_blue } else { t.border })
            .cursor_pointer()
            .text_size(px(13.0))
            .text_color(if on { t.link_blue } else { t.text_primary })
            .child(label)
    }

    fn directory_people(
        &self,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let people: Vec<String> = listed(self.users.values(), query)
            .iter()
            .map(|u| u.id.clone())
            .collect();
        let count = people.len();
        let width = f32::from(window.viewport_size().width) - BESIDE;
        let columns = ((width + GAP) / (CARD_W + GAP)).floor().max(1.0) as usize;
        let grid = uniform_list(
            "directory-grid",
            count.div_ceil(columns),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                let from = (range.start * columns).min(people.len());
                let to = (range.end * columns).min(people.len());
                // Only the faces on screen are downloaded.
                let missing: Vec<String> = people[from..to]
                    .iter()
                    .map(|id| format!("big:{id}"))
                    .filter(|key| fast_slack_core::avatars::photo(key).is_none())
                    .collect();
                if !missing.is_empty() {
                    this.backend.send(BackendCommand::LoadFaces { ids: missing });
                }
                range
                    .map(|row| {
                        let start = row * columns;
                        let end = (start + columns).min(people.len());
                        div().flex().gap(px(GAP)).pb(px(GAP)).children(
                            people[start..end]
                                .iter()
                                .filter_map(|id| this.users.get(id))
                                .map(|u| this.person_card(u, cx)),
                        )
                    })
                    .collect()
            }),
        )
        .flex_1()
        .min_h_0();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.directory_note(match count {
                0 => "Personne ne correspond".to_string(),
                1 => "1 personne".to_string(),
                n => format!("{n} personnes"),
            }))
            .child(grid)
            .into_any_element()
    }

    fn person_card(&self, user: &UserProfile, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let photo = fast_slack_core::avatars::photo(&format!("big:{}", user.id))
            .or_else(|| fast_slack_core::avatars::photo(&user.id));
        let face = div()
            .w_full()
            .h(px(CARD_W))
            .bg(rgb(user.avatar_color))
            .flex()
            .items_center()
            .justify_center();
        let face = match photo {
            Some(path) => face.child(img(path).size_full().object_fit(ObjectFit::Cover)),
            None => face
                .text_size(px(48.0))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xFFFFFF))
                .child(user.initials.clone()),
        };
        let id = user.id.clone();
        // Always the same lines, so that every row has the same height.
        let line = |text: String| {
            div()
                .w_full()
                .h(px(18.0))
                .truncate()
                .text_size(px(12.0))
                .text_color(t.text_muted)
                .child(text)
        };
        div()
            .id(SharedString::from(format!("person-{}", user.id)))
            .w(px(CARD_W))
            .flex_none()
            .flex()
            .flex_col()
            .rounded(px(10.0))
            .border_1()
            .border_color(t.border)
            .overflow_hidden()
            .cursor_pointer()
            .hover(|s| s.border_color(t.text_muted))
            .on_click(cx.listener(move |this, _, _, cx| this.open_person(id.clone(), cx)))
            .child(face)
            .child(
                div()
                    .p_2p5()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child(user.name.clone()),
                            )
                            .children(user.online.then(|| {
                                div()
                                    .flex_none()
                                    .size(px(8.0))
                                    .rounded_full()
                                    .bg(t.presence_green)
                            })),
                    )
                    .child(line(user.title.clone()))
                    .child(line(format!("{}  {}", user.status_emoji, user.status_text))),
            )
            .into_any_element()
    }

    fn directory_channels(&self, query: &str, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let Some(all) = &self.directory.channels else {
            return self.directory_note("Chargement…");
        };
        let only_mine = self.directory.only_mine;
        let found: Vec<DirChannel> = all
            .iter()
            .filter(|c| (!only_mine || c.joined) && holds(query, &[&c.name, &c.purpose]))
            .cloned()
            .collect();
        let count = found.len();
        let list = uniform_list(
            "directory-channels",
            count,
            cx.processor(move |this, range: Range<usize>, _, cx| {
                found[range]
                    .iter()
                    .map(|c| this.directory_channel(c, cx))
                    .collect()
            }),
        )
        .flex_1()
        .min_h_0();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        self.chip("directory-mine", "Mes canaux", only_mine)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.directory.only_mine = !this.directory.only_mine;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(t.text_muted)
                            .child(format!("{count} canaux")),
                    ),
            )
            .child(list)
            .into_any_element()
    }

    fn directory_channel(&self, channel: &DirChannel, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let id = channel.id.clone();
        let joined = channel.joined;
        let mark = if channel.private { "🔒 " } else { "# " };
        let mut details = members(channel.members);
        if !channel.purpose.is_empty() {
            details = format!("{details}  ·  {}", channel.purpose);
        }
        div()
            .id(SharedString::from(format!("dir-{}", channel.id)))
            .w_full()
            .h(px(58.0))
            .px_3()
            .flex()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(t.border_subtle)
            .when(joined, |d| {
                let id = id.clone();
                d.cursor_pointer()
                    .hover(|s| s.bg(t.surface_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_shared(id.clone(), cx);
                    }))
            })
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
                            .child(format!("{mark}{}", channel.name)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .when(joined, |d| {
                                d.child(div().text_color(t.presence_green).child("✓ a rejoint"))
                            })
                            .child(div().min_w_0().truncate().child(details)),
                    ),
            )
            .when(!joined, |d| {
                d.child(self.chip("directory-join", "Rejoindre", false).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.act(Action::Directory(DirectoryRequest::Join {
                            channel_id: id.clone(),
                        }));
                        this.schedule_note = Some("Je rejoins le canal…".into());
                        this.leave_full_views();
                        cx.notify();
                    }),
                ))
            })
            .into_any_element()
    }

    /// A conversation picked in the directory.
    fn open_shared(&mut self, channel_id: String, cx: &mut Context<Self>) {
        self.leave_full_views();
        self.select_channel(channel_id, cx);
    }

    /// One person of an unfolded group, or an outside one.
    fn member_row(&self, group: &str, user: &UserProfile, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let id = user.id.clone();
        div()
            .id(SharedString::from(format!("member-{group}-{}", user.id)))
            .px_3()
            .py_1()
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .on_click(cx.listener(move |this, _, _, cx| this.open_person(id.clone(), cx)))
            .child(user_avatar(
                &user.id,
                user.initials.clone(),
                user.avatar_color,
                24.0,
                5.0,
                11.0,
            ))
            .child(
                div()
                    .text_size(px(14.0))
                    .text_color(t.text_primary)
                    .child(user.name.clone()),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.0))
                    .text_color(t.text_muted)
                    .child(user.title.clone()),
            )
            .into_any_element()
    }

    /// A line that unfolds: title, what is after it, a count below.
    fn fold_row(
        &self,
        id: &str,
        lead: Option<AnyElement>,
        title: String,
        after: String,
        below: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let key = id.to_string();
        div()
            .id(SharedString::from(format!("fold-{id}")))
            .px_3()
            .py_2()
            .flex()
            .items_center()
            .gap_3()
            .border_b_1()
            .border_color(t.border_subtle)
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.directory.open.remove(&key) {
                    this.directory.open.insert(key.clone());
                }
                cx.notify();
            }))
            .children(lead)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .text_size(px(15.0))
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child(title),
                            )
                            .child(div().text_color(t.text_muted).child(after)),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .child(below),
                    ),
            )
            .into_any_element()
    }

    fn scrolled(&self, id: &'static str, rows: Vec<AnyElement>) -> AnyElement {
        div()
            .id(id)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .children(rows.into_iter().map(|r| div().flex_none().child(r)))
            .into_any_element()
    }

    fn directory_groups(&self, query: &str, cx: &mut Context<Self>) -> AnyElement {
        let Some(all) = &self.directory.groups else {
            return self.directory_note("Chargement…");
        };
        let hide = self.directory.hide_disabled;
        let mut rows = Vec::new();
        for group in all
            .iter()
            .filter(|g| (!hide || !g.disabled) && holds(query, &[&g.name, &g.handle]))
        {
            let off = if group.disabled { " (désactivé)" } else { "" };
            rows.push(self.fold_row(
                &group.id,
                None,
                format!("{}{off}", group.name),
                format!("@{}", group.handle),
                members(group.members.len() as u64),
                cx,
            ));
            if self.directory.open.contains(&group.id) {
                rows.extend(
                    group
                        .members
                        .iter()
                        .filter_map(|id| self.users.get(id))
                        .map(|u| self.member_row(&group.id, u, cx)),
                );
            }
        }
        if rows.is_empty() {
            rows.push(self.directory_note("Aucun groupe"));
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div().flex().child(
                    self.chip("directory-disabled", "Exclure les groupes désactivés", hide)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.directory.hide_disabled = !this.directory.hide_disabled;
                            cx.notify();
                        })),
                ),
            )
            .child(self.scrolled("directory-groups", rows))
            .into_any_element()
    }

    fn directory_external(&self, query: &str, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let Some(all) = &self.directory.orgs else {
            return self.directory_note("Chargement…");
        };
        let found: Vec<&DirOrg> = all.iter().filter(|o| holds(query, &[&o.name])).collect();
        let mut rows = Vec::new();
        for (mine, heading) in [(true, "Vos connexions"), (false, "Autres connexions")] {
            let part: Vec<&&DirOrg> = found.iter().filter(|o| o.mine() == mine).collect();
            if part.is_empty() {
                continue;
            }
            rows.push(self.directory_note(heading));
            for org in part {
                let icon = div().flex_none().size(px(36.0)).rounded(px(6.0)).overflow_hidden();
                let icon = match fast_slack_core::avatars::photo(&DirOrg::icon_key(&org.id)) {
                    Some(path) => icon.child(img(path).size_full()),
                    None => icon.bg(t.surface_hover),
                };
                let n = org.conversations.len();
                rows.push(self.fold_row(
                    &org.id,
                    Some(icon.into_any_element()),
                    org.name.clone(),
                    String::new(),
                    format!("{n} conversation{}", if n > 1 { "s" } else { "" }),
                    cx,
                ));
                if !self.directory.open.contains(&org.id) {
                    continue;
                }
                for (id, name, joined) in &org.conversations {
                    let (id, joined) = (id.clone(), *joined);
                    let row = div()
                        .id(SharedString::from(format!("shared-{}-{id}", org.id)))
                        .px_3()
                        .py_1()
                        .rounded(px(6.0))
                        .text_size(px(14.0))
                        .text_color(if joined { t.text_primary } else { t.text_muted })
                        .child(name.clone());
                    let row = if joined {
                        row.cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_shared(id.clone(), cx);
                            }))
                    } else {
                        row
                    };
                    rows.push(row.into_any_element());
                }
            }
        }
        // Looking for someone: the outside people too.
        if !query.trim().is_empty() {
            let team = self
                .users
                .get(&self.current_user_id)
                .map_or("", |u| u.team.as_str());
            let outside = listed(self.users.values(), query)
                .into_iter()
                .filter(|u| !u.team.is_empty() && u.team != team);
            let people: Vec<AnyElement> = outside
                .take(50)
                .map(|u| self.member_row("external", u, cx))
                .collect();
            if !people.is_empty() {
                rows.push(self.directory_note("Personnes"));
                rows.extend(people);
            }
        }
        if rows.is_empty() {
            rows.push(self.directory_note("Aucune connexion externe"));
        }
        self.scrolled("directory-external", rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bots_and_closed_accounts_are_left_out() {
        let person = |id: &str, name: &str| {
            let mut u = UserProfile::fallback(id);
            u.name = name.into();
            u
        };
        let mut bot = person("U3", "Webhook");
        bot.bot = true;
        let mut gone = person("U4", "Ancien");
        gone.deactivated = true;
        let mut ana = person("U2", "ana");
        ana.title = "Développeuse".into();
        let users = [person("U1", "Zoé"), ana, bot, gone];
        let names = |q: &str| -> Vec<String> {
            listed(users.iter(), q).iter().map(|u| u.name.clone()).collect()
        };
        assert_eq!(names(""), ["ana", "Zoé"]);
        assert_eq!(names("dévelop"), ["ana"]);
    }
}
