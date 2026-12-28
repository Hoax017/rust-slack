//! What a search in the conversation found, in the right pane.
use crate::app::{RightPane, SlackApp};
use crate::components::user_avatar;
use chrono::{DateTime, Datelike, Local, Timelike};
use fast_slack_core::{BackendCommand, ChannelKind, SearchHit};
use gpui::{AnyElement, Context, FontWeight, HighlightStyle, StyledText, div, prelude::*, px};
use std::collections::HashSet;
use std::ops::Range;
use std::time::Duration;

const AROUND: usize = 60;

#[derive(Default)]
pub struct SearchPane {
    pub query: String,
    /// The last request, filters included.
    pub sent: String,
    /// Newest first; else what Slack ranks as most relevant.
    pub recent: bool,
    pub from_me: bool,
    pub has_link: bool,
    /// Messages where I am: in the thread or the conversation.
    pub with_me: bool,
    pub threads_only: bool,
    /// Every conversation, not only the open one.
    pub everywhere: bool,
    expanded: HashSet<usize>,
}

/// Where `query` first appears in `text`, whatever the case.
fn find(text: &str, query: &str) -> Option<Range<usize>> {
    let low = |c: char| c.to_lowercase().next().unwrap_or(c);
    let needle: Vec<char> = query.chars().map(low).collect();
    if needle.is_empty() {
        return None;
    }
    text.char_indices().find_map(|(start, _)| {
        let mut rest = text[start..].chars();
        let mut len = 0;
        for wanted in &needle {
            let c = rest.next().filter(|c| low(*c) == *wanted)?;
            len += c.len_utf8();
        }
        Some(start..start + len)
    })
}

/// `[label](url)` reads as its label.
fn unlink(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let link = rest[open + 1..].split_once("](").and_then(|(label, tail)| {
            let (url, after) = tail.split_once(')')?;
            url.starts_with("http").then_some((label, after))
        });
        match link {
            Some((label, after)) if !label.contains('[') => {
                out.push_str(&rest[..open]);
                out.push_str(label);
                rest = after;
            }
            _ => {
                out.push_str(&rest[..open + 1]);
                rest = &rest[open + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A few lines around the first match; without one, the start of the text.
fn snippet(text: &str, query: &str) -> String {
    let flat = unlink(text).split_whitespace().collect::<Vec<_>>().join(" ");
    let at = find(&flat, query).map_or(0, |r| flat[..r.start].chars().count());
    let chars: Vec<char> = flat.chars().collect();
    let start = at.saturating_sub(AROUND);
    let end = (at + query.chars().count() + AROUND * 2).min(chars.len());
    let mut out = String::from(if start > 0 { "…" } else { "" });
    out.extend(&chars[start..end]);
    if end < chars.len() {
        out.push('…');
    }
    out
}

fn when(ts: &str, now: DateTime<Local>) -> String {
    const MONTHS: [&str; 12] = [
        "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
        "déc.",
    ];
    let Some(at) = ts
        .split('.')
        .next()
        .and_then(|s| s.parse().ok())
        .and_then(|s| DateTime::from_timestamp(s, 0))
        .map(|d| d.with_timezone(&Local))
    else {
        return String::new();
    };
    let day = if at.date_naive() == now.date_naive() {
        "Aujourd'hui".to_string()
    } else {
        let year = if at.year() == now.year() {
            String::new()
        } else {
            format!(" {}", at.year())
        };
        format!("{} {}{year}", at.day(), MONTHS[at.month0() as usize])
    };
    format!("{day} à {} h {:02}", at.hour(), at.minute())
}

impl SlackApp {
    /// Searches the open conversation and shows what comes back beside it.
    pub fn search_here(&mut self, query: String, cx: &mut Context<Self>) {
        self.search_pane.query = query;
        self.search_pane.everywhere = false;
        self.show_search(cx);
    }

    /// Searches every conversation and shows what comes back in the pane.
    pub fn search_everywhere(&mut self, query: String, cx: &mut Context<Self>) {
        self.search_pane.query = query;
        self.search_pane.everywhere = true;
        self.show_search(cx);
    }

    fn show_search(&mut self, cx: &mut Context<Self>) {
        self.close_stages();
        self.leave_full_views();
        self.right_pane = RightPane::Search;
        self.run_search(cx);
    }

    /// Searches as one types in the box, once the typing pauses.
    pub fn preview_search(&mut self, typed: String, cx: &mut Context<Self>) {
        let query = typed.trim().to_string();
        if query.chars().count() < 2 {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            this.update(cx, |this, cx| {
                let same_conversation = this
                    .search_results
                    .as_ref()
                    .is_some_and(|(id, _)| *id == this.active_channel_id);
                if this.quick_switcher_open
                    && this.switcher_input.read(cx).value().trim() == query
                    && (this.search_pane.query != query || !same_conversation)
                {
                    this.search_pane.query = query;
                    this.search_pane.everywhere = false;
                    this.run_search(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn run_search(&mut self, cx: &mut Context<Self>) {
        if self.search_pane.query.is_empty() {
            return;
        }
        let channel_id = if self.search_pane.everywhere {
            String::new()
        } else {
            self.active_channel_id.clone()
        };
        self.search_pane.expanded.clear();
        self.search_results = Some((channel_id.clone(), None));
        let mut query = self.search_pane.query.clone();
        if self.search_pane.from_me {
            query.push_str(&format!(" from:<@{}>", self.current_user_id));
        }
        if self.search_pane.has_link {
            query.push_str(" has:link");
        }
        if self.search_pane.with_me {
            query.push_str(&format!(" with:<@{}>", self.current_user_id));
        }
        if self.search_pane.threads_only {
            query.push_str(" is:thread");
        }
        self.search_pane.sent = query.clone();
        self.backend.send(BackendCommand::SearchChannel {
            channel_id,
            query,
            recent: self.search_pane.recent,
        });
        cx.notify();
    }

    pub fn search_pane_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme;
        let note = |text: String| {
            div()
                .p_4()
                .text_size(px(13.0))
                .text_color(t.text_muted)
                .child(text)
        };
        let found = self.search_results.as_ref().map(|(id, hits)| (id.clone(), hits.clone()));
        let (channel_id, hits) = match found {
            Some((id, Some(hits))) => (id, hits),
            Some((_, None)) => return note("Recherche…".into()).into_any_element(),
            None => return note("La recherche a échoué.".into()).into_any_element(),
        };
        let count = match hits.len() {
            0 => "Aucun résultat".to_string(),
            1 => "1 résultat trouvé".to_string(),
            n => format!("{n} résultats trouvés"),
        };
        let now = Local::now();
        let cards: Vec<AnyElement> = hits
            .into_iter()
            .enumerate()
            .map(|(i, hit)| self.hit_card(i, hit, channel_id.clone(), now, false, cx))
            .collect();
        div()
            .id("search-pane")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(13.0))
                    .text_color(t.text_muted)
                    .child(count)
                    .child(
                        div()
                            .id("search-sort")
                            .px_2()
                            .py_1()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(t.border)
                            .cursor_pointer()
                            .child(if self.search_pane.recent {
                                "⇅ Les plus récents"
                            } else {
                                "⇅ Les plus pertinents"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.search_pane.recent = !this.search_pane.recent;
                                this.run_search(cx);
                            })),
                    ),
            )
            .children(cards)
            .into_any_element()
    }

    /// The first hits, under what is typed in the search box.
    pub fn box_hits(&self, channel_id: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let hits = match &self.search_results {
            Some((id, Some(hits))) if id == channel_id => hits.clone(),
            _ => return Vec::new(),
        };
        let now = Local::now();
        hits.into_iter()
            .take(3)
            .enumerate()
            .map(|(i, hit)| self.hit_card(i, hit, channel_id.to_string(), now, true, cx))
            .collect()
    }

    fn hit_card(
        &self,
        i: usize,
        hit: SearchHit,
        channel_id: String,
        now: DateTime<Local>,
        in_box: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme;
        let query = &self.search_pane.query;
        let marked = |text: String| match find(&text, query) {
            Some(range) => StyledText::new(text).with_highlights([(
                range,
                HighlightStyle {
                    color: Some(t.link_blue.into()),
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
            )]),
            None => StyledText::new(text),
        };
        let everywhere = !in_box && self.search_pane.everywhere;
        let place = everywhere.then(|| {
            let known = self.channels.iter().find(|c| c.id == hit.channel_id);
            match known {
                Some(c) if c.kind == ChannelKind::Dm => c.name.clone(),
                Some(c) => format!("#{}", c.name),
                None => format!("#{}", hit.channel_name),
            }
        });
        // Where it was found is where a click goes.
        let channel_id = if everywhere { hit.channel_id.clone() } else { channel_id };
        let expanded = self.search_pane.expanded.contains(&i);
        let long = hit.text.chars().count() > AROUND * 3;
        let text = if expanded { hit.text.clone() } else { snippet(&hit.text, query) };
        let initials: String = hit.author.chars().take(1).collect();
        let (ts, parent) = (hit.ts.clone(), hit.parent.clone());
        div()
            .id(("hit", i))
            .flex_none()
            .p_3()
            .flex()
            .gap_2()
            .rounded(px(8.0))
            .border_1()
            .border_color(t.border)
            .cursor_pointer()
            .hover(|s| s.border_color(t.link_blue))
            .on_click(cx.listener(move |this, _, _, cx| {
                if in_box {
                    this.close_quick_switcher(cx);
                }
                // A conversation one is not in opens in the browser.
                if this.channel(&channel_id).is_none() {
                    let domain = &this.active_workspace().domain;
                    let dot = if domain.contains('.') { "" } else { ".slack.com" };
                    let at = ts.replace('.', "");
                    cx.open_url(&format!("https://{domain}{dot}/archives/{channel_id}/p{at}"));
                    return;
                }
                this.jump_to(channel_id.clone(), ts.clone(), parent.clone(), cx);
                if !in_box {
                    this.right_pane = RightPane::Search;
                }
            }))
            .child(user_avatar(&hit.user_id, initials, 0x4A154B, 32.0, 6.0, 13.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(place.map(|name| {
                        div().text_size(px(12.0)).text_color(t.text_muted).child(name)
                    }))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(div().font_weight(FontWeight::BOLD).child(hit.author))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(t.text_muted)
                                    .child(when(&hit.ts, now)),
                            ),
                    )
                    .when(!text.is_empty(), |d| d.child(div().text_size(px(13.0)).child(marked(text))))
                    .children(hit.clip.map(|mut clip| {
                        clip.name = String::new();
                        // Playing is not asking to see the message.
                        div()
                            .id(("hit-clip", i))
                            .on_click(|_, _, cx| cx.stop_propagation())
                            .child(self.clip_card(clip, cx))
                    }))
                    .children(hit.transcript.map(|said| {
                        div().text_size(px(13.0)).child(marked(snippet(&said, query)))
                    }))
                    .when(long && !expanded, |d| {
                        d.child(
                            div()
                                .id(("hit-more", i))
                                .text_size(px(12.0))
                                .text_color(t.text_muted)
                                .child("… En afficher plus")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.search_pane.expanded.insert(i);
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn matches_are_found_and_cut_around() {
        assert_eq!(find("Été TEST ici", "test"), Some(6..10));
        assert_eq!(find("rien", "test"), None);
        let text = format!("{} Test fin", "a ".repeat(80));
        let out = snippet(&text, "test");
        assert!(out.starts_with('…') && out.ends_with("Test fin"));
    }

    #[test]
    fn dates_are_said_in_french() {
        let now = Local.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap();
        let at = |y, m, d| Local.with_ymd_and_hms(y, m, d, 9, 4, 0).unwrap().timestamp().to_string();
        assert_eq!(when(&at(2026, 12, 24), now), "Aujourd'hui à 9 h 04");
        assert_eq!(when(&at(2026, 10, 27), now), "27 oct. à 9 h 04");
        assert_eq!(when(&at(2025, 4, 15), now), "15 avr. 2025 à 9 h 04");
    }
}
