use crate::theme::SlackTheme;
use crate::selectable;
use gpui::{AnyElement, App, FontWeight, HighlightStyle, SharedString, div, img, prelude::*, px};
use std::path::PathBuf;
use std::rc::Rc;

/// Splits a text around the custom emojis whose image has been downloaded.
pub(crate) fn split_custom_emojis(text: &str) -> Vec<Result<PathBuf, String>> {
    let mut out: Vec<Result<PathBuf, String>> = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(start) = rest.find(':') {
        let after = &rest[start + 1..];
        let found = after.find(':').and_then(|end| {
            fast_slack_core::avatars::photo(&rest[start..start + end + 2]).map(|p| (p, end))
        });
        plain.push_str(&rest[..start]);
        match found {
            Some((path, end)) => {
                if !plain.is_empty() {
                    out.push(Err(std::mem::take(&mut plain)));
                }
                out.push(Ok(path));
                rest = &after[end + 1..];
            }
            None => {
                plain.push(':');
                rest = after;
            }
        }
    }
    plain.push_str(rest);
    if !plain.is_empty() {
        out.push(Err(plain));
    }
    out
}

/// Inline Slack Markdown token produced by [`parse_inline_spans`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdSpan {
    Text(String),
    Bold(String),
    Code(String),
    Mention(String),
    Link { label: String, url: String },
}

/// Lightweight zero-bloat inline Slack Markdown renderer:
/// `**bold**`, `` `inline code` `` (coral bordered pill), `@mention`/`#channel` blue pills,
/// and multiline lines.
pub fn render_markdown_body(key: &str, text: &str, t: SlackTheme, cx: &App) -> impl IntoElement {
    let lines: Vec<Vec<MdSpan>> = text.lines().map(parse_inline_spans).collect();
    // Each line as one string, and its marks: what can be selected and copied.
    let (plain, styles): (Vec<_>, Vec<_>) = lines.iter().map(|spans| flatten(spans, t)).unzip();
    let plain = Rc::new(plain);
    let key = SharedString::from(key.to_string());
    let body = lines
        .into_iter()
        .zip(styles)
        .enumerate()
        .map(|(n, (spans, styles))| {
            let pictured = spans.iter().any(|span| {
                matches!(span, MdSpan::Text(s) if split_custom_emojis(s).iter().any(Result::is_ok))
            });
            if pictured {
                return pictured_line(spans, t);
            }
            div()
                .w_full()
                .min_w_0()
                .text_size(px(15.0))
                .line_height(px(22.0))
                .text_color(t.text_primary)
                .child(selectable::line(
                    key.clone(),
                    n,
                    plain.clone(),
                    styles,
                    gpui::rgba(0x1D9BD155).into(),
                    cx,
                ))
                .into_any_element()
        })
        .collect::<Vec<_>>();
    div().w_full().min_w_0().flex().flex_col().gap_0p5().children(body)
}

fn flatten(
    spans: &[MdSpan],
    t: SlackTheme,
) -> (selectable::Line, Vec<(std::ops::Range<usize>, HighlightStyle)>) {
    let mut line = selectable::Line::default();
    let mut styles = Vec::new();
    for span in spans {
        let start = line.text.len();
        let mut style = HighlightStyle::default();
        match span {
            MdSpan::Text(s) => {
                line.text.push_str(s);
                continue;
            }
            MdSpan::Bold(s) => {
                line.text.push_str(s);
                style.font_weight = Some(FontWeight::BOLD);
            }
            MdSpan::Code(s) => {
                line.text.push_str(s);
                style.color = Some(t.code_fg);
                style.background_color = Some(t.code_bg);
            }
            MdSpan::Mention(s) => {
                line.text.push_str(s);
                style.color = Some(t.link_blue);
                style.background_color = Some(t.mention_pill_bg);
            }
            MdSpan::Link { label, url } => {
                // A bare address reads without its scheme.
                let copy = if label == url {
                    let short = url.split_once("://").map_or(url.as_str(), |(_, r)| r);
                    line.text.push_str(selectable::LINK_ROOM);
                    line.text.push_str(short.trim_end_matches('/'));
                    url.clone()
                } else {
                    line.text.push_str(label);
                    label.clone()
                };
                line.links.push(selectable::Link {
                    range: start..line.text.len(),
                    url: url.clone(),
                    copy,
                });
                style.color = Some(t.link_blue);
                style.background_color = Some(gpui::rgba(0x1D9BD126).into());
            }
        }
        if start < line.text.len() {
            styles.push((start..line.text.len(), style));
        }
    }
    (line, styles)
}

/// A line holding custom emojis: images, so laid piece by piece.
fn pictured_line(spans: Vec<MdSpan>, t: SlackTheme) -> AnyElement {
            let mut children: Vec<AnyElement> = Vec::with_capacity(spans.len());
            for span in spans {
                match span {
                    MdSpan::Text(s) => {
                        for part in split_custom_emojis(&s) {
                            match part {
                                Ok(path) => children.push(
                                    img(path).size(px(20.0)).mx(px(1.0)).into_any_element(),
                                ),
                                Err(plain) => {
                                    for chunk in plain.split_inclusive(' ') {
                                        children.push(
                                            div().child(chunk.to_string()).into_any_element(),
                                        );
                                    }
                                }
                            }
                        }
                    }
                    MdSpan::Bold(s) => children.push(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child(s)
                            .into_any_element(),
                    ),
                    MdSpan::Code(s) => children.push(
                        div()
                            .mx(px(2.0))
                            .px(px(5.0))
                            .py(px(0.5))
                            .rounded(px(3.0))
                            .bg(t.code_bg)
                            .border_1()
                            .border_color(t.code_border)
                            .text_size(px(13.0))
                            .text_color(t.code_fg)
                            .child(s)
                            .into_any_element(),
                    ),
                    MdSpan::Link { label, url } => {
                        let id = gpui::SharedString::from(format!("link-{}-{url}", children.len()));
                        // A bare address reads without its scheme, after a chain.
                        let bare = label == url;
                        let shown = if bare {
                            let short = url.split_once("://").map_or(url.as_str(), |(_, r)| r);
                            short.trim_end_matches('/').to_string()
                        } else {
                            label
                        };
                        children.push(
                            div()
                                .id(id)
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_1()
                                .rounded(px(3.0))
                                .bg(gpui::rgba(0x1D9BD126))
                                .text_color(t.link_blue)
                                .cursor_pointer()
                                .hover(|s| s.underline())
                                .when(bare, |d| {
                                    d.child(crate::components::mono_icon("icons/link.svg", 14.0, t.link_blue))
                                })
                                .child(shown)
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    cx.open_url(&url)
                                })
                                .into_any_element(),
                        );
                    }
                    MdSpan::Mention(s) => children.push(
                        div()
                            .mx(px(1.0))
                            .px(px(4.0))
                            .rounded(px(4.0))
                            .bg(t.mention_pill_bg)
                            .text_color(t.link_blue)
                            .child(s)
                            .into_any_element(),
                    ),
                }
            }

            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_baseline()
                .text_size(px(15.0))
                .line_height(px(22.0))
                .text_color(t.text_primary)
                .children(children)
                .into_any_element()
}

/// Parse a single line of Slack message text into inline Markdown spans.
pub fn parse_inline_spans(line: &str) -> Vec<MdSpan> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some((start, end, label, url)) = find_link(rest) {
        if start > 0 {
            out.extend(parse_styles(&rest[..start]));
        }
        out.push(MdSpan::Link {
            label: label.to_string(),
            url: url.to_string(),
        });
        rest = &rest[end..];
    }
    if !rest.is_empty() || out.is_empty() {
        out.extend(parse_styles(rest));
    }
    out
}

/// First link outside code: `[label](url)` or a bare URL, as
/// (start, end, label, url).
fn find_link(text: &str) -> Option<(usize, usize, &str, &str)> {
    let web = |s: &str| s.starts_with("http://") || s.starts_with("https://");
    let mut in_code = false;
    for (i, c) in text.char_indices() {
        let tail = &text[i..];
        if c == '`' {
            in_code = !in_code;
        }
        if in_code {
            continue;
        }
        if c == '['
            && let Some(mid) = tail.find("](")
            && let Some(len) = tail[mid + 2..].find(')')
            && web(&tail[mid + 2..mid + 2 + len])
        {
            let (label, url) = (&tail[1..mid], &tail[mid + 2..mid + 2 + len]);
            return Some((i, i + mid + 2 + len + 1, label, url));
        }
        if c == 'h' && web(tail) && !text[..i].ends_with(char::is_alphanumeric) {
            let len = tail.find(char::is_whitespace).unwrap_or(tail.len());
            let url = tail[..len].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '*']);
            return Some((i, i + url.len(), url, url));
        }
    }
    None
}

/// Bold, code and mentions of a piece of line without links.
fn parse_styles(line: &str) -> Vec<MdSpan> {
    let mut out = Vec::new();
    let mut rest = line;

    while !rest.is_empty() {
        let bold = find_bold(rest);
        let next_bold = bold.map(|b| b.0);
        let next_code = rest.find('`');

        let earliest = match (next_bold, next_code) {
            (Some(b), Some(c)) => Some(if b <= c { (b, true) } else { (c, false) }),
            (Some(b), None) => Some((b, true)),
            (None, Some(c)) => Some((c, false)),
            (None, None) => None,
        };

        let Some((idx, is_bold)) = earliest else {
            push_text_with_mentions(rest, &mut out);
            break;
        };

        if idx > 0 {
            push_text_with_mentions(&rest[..idx], &mut out);
        }

        if let Some((_, marks, len)) = bold.filter(|_| is_bold) {
            out.push(MdSpan::Bold(rest[idx + marks..idx + marks + len].to_string()));
            rest = &rest[idx + 2 * marks + len..];
        } else {
            let after = &rest[idx + 1..];
            // A doubled backtick: the first one is literal, not an empty pill.
            if after.starts_with('`') {
                push_text(&mut out, "`");
                rest = after;
            } else if let Some(end) = after.find('`') {
                out.push(MdSpan::Code(after[..end].to_string()));
                rest = &after[end + 1..];
            } else {
                push_text_with_mentions(&rest[idx..], &mut out);
                break;
            }
        }
    }

    if out.is_empty() {
        out.push(MdSpan::Text(String::new()));
    }
    out
}

/// First `*bold*` (Slack) or `**bold**` span outside code, as
/// (start, marker length, inner length).
fn find_bold(text: &str) -> Option<(usize, usize, usize)> {
    let mut in_code = false;
    for (i, c) in text.char_indices() {
        if c == '`' {
            in_code = !in_code;
        }
        if c != '*' || in_code || text[..i].ends_with(|p: char| p.is_alphanumeric() || p == '*') {
            continue;
        }
        let mark = if text[i..].starts_with("**") { "**" } else { "*" };
        let after = &text[i + mark.len()..];
        if after.starts_with(|n: char| n.is_whitespace() || n == '*') {
            continue;
        }
        if let Some(end) = after.find(mark)
            && !after[..end].ends_with(char::is_whitespace)
            && !after[end + mark.len()..].starts_with(char::is_alphanumeric)
        {
            return Some((i, mark.len(), end));
        }
    }
    None
}

fn push_text(out: &mut Vec<MdSpan>, s: &str) {
    if let Some(MdSpan::Text(last)) = out.last_mut() {
        last.push_str(s);
    } else {
        out.push(MdSpan::Text(s.to_string()));
    }
}

fn push_text_with_mentions(chunk: &str, out: &mut Vec<MdSpan>) {
    let mut text_start = 0;
    let mut chars = chunk.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if (ch == '@' || ch == '#')
            && (i == 0 || chunk[..i].ends_with(|c: char| c.is_whitespace()))
        {
            let mut end = i + ch.len_utf8();
            while let Some(&(j, c2)) = chars.peek() {
                if c2.is_alphanumeric() || c2 == '-' || c2 == '_' {
                    end = j + c2.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            if end > i + 1 {
                if i > text_start {
                    push_text(out, &chunk[text_start..i]);
                }
                out.push(MdSpan::Mention(chunk[i..end].to_string()));
                text_start = end;
            }
        }
    }
    if text_start < chunk.len() {
        push_text(out, &chunk[text_start..]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_and_empty_line() {
        assert_eq!(parse_inline_spans(""), vec![MdSpan::Text(String::new())]);
        assert_eq!(
            parse_inline_spans("hello world"),
            vec![MdSpan::Text("hello world".into())]
        );
    }

    #[test]
    fn bold_spans() {
        assert_eq!(
            parse_inline_spans("Ship **fast_slack** today!"),
            vec![
                MdSpan::Text("Ship ".into()),
                MdSpan::Bold("fast_slack".into()),
                MdSpan::Text(" today!".into()),
            ]
        );
    }

    #[test]
    fn links_are_split_out() {
        assert_eq!(
            parse_inline_spans("voir [la doc](https://a.fr/x) et https://b.fr."),
            vec![
                MdSpan::Text("voir ".into()),
                MdSpan::Link {
                    label: "la doc".into(),
                    url: "https://a.fr/x".into()
                },
                MdSpan::Text(" et ".into()),
                MdSpan::Link {
                    label: "https://b.fr".into(),
                    url: "https://b.fr".into()
                },
                MdSpan::Text(".".into()),
            ]
        );
    }

    #[test]
    fn slack_bold() {
        assert_eq!(
            parse_inline_spans("*oui* 2*3*4"),
            vec![MdSpan::Bold("oui".into()), MdSpan::Text(" 2*3*4".into())]
        );
    }

    #[test]
    fn inline_code_spans() {
        assert_eq!(
            parse_inline_spans("Run `cargo test --workspace` cleanly"),
            vec![
                MdSpan::Text("Run ".into()),
                MdSpan::Code("cargo test --workspace".into()),
                MdSpan::Text(" cleanly".into()),
            ]
        );
    }

    #[test]
    fn doubled_backtick_keeps_the_code_span() {
        assert_eq!(
            parse_inline_spans("+ ``compute` ok"),
            vec![
                MdSpan::Text("+ `".into()),
                MdSpan::Code("compute".into()),
                MdSpan::Text(" ok".into()),
            ]
        );
    }

    #[test]
    fn mentions_and_channels() {
        assert_eq!(
            parse_inline_spans("@alice check #rust_core and #general-dev."),
            vec![
                MdSpan::Mention("@alice".into()),
                MdSpan::Text(" check ".into()),
                MdSpan::Mention("#rust_core".into()),
                MdSpan::Text(" and ".into()),
                MdSpan::Mention("#general-dev".into()),
                MdSpan::Text(".".into()),
            ]
        );
    }

    #[test]
    fn mentions_ignore_mid_word_and_bare_sigils() {
        assert_eq!(
            parse_inline_spans("email user@example.com issue#42 bare @ and #"),
            vec![MdSpan::Text(
                "email user@example.com issue#42 bare @ and #".into()
            )]
        );
    }

    #[test]
    fn mixed_bold_code_and_mentions() {
        assert_eq!(
            parse_inline_spans("Hey @bob, **release** via `cargo build --release` in #releases!"),
            vec![
                MdSpan::Text("Hey ".into()),
                MdSpan::Mention("@bob".into()),
                MdSpan::Text(", ".into()),
                MdSpan::Bold("release".into()),
                MdSpan::Text(" via ".into()),
                MdSpan::Code("cargo build --release".into()),
                MdSpan::Text(" in ".into()),
                MdSpan::Mention("#releases".into()),
                MdSpan::Text("!".into()),
            ]
        );
    }

    #[test]
    fn unclosed_delimiters_fall_back_gracefully() {
        assert_eq!(
            parse_inline_spans("This is **unclosed bold for @alice"),
            vec![
                MdSpan::Text("This is **unclosed bold for ".into()),
                MdSpan::Mention("@alice".into()),
            ]
        );
        assert_eq!(
            parse_inline_spans("This is `unclosed code in #general"),
            vec![
                MdSpan::Text("This is `unclosed code in ".into()),
                MdSpan::Mention("#general".into()),
            ]
        );
    }

    #[test]
    fn unicode_around_spans_is_safe() {
        assert_eq!(
            parse_inline_spans("🚀 **120fps** — `Metal` @alice"),
            vec![
                MdSpan::Text("🚀 ".into()),
                MdSpan::Bold("120fps".into()),
                MdSpan::Text(" — ".into()),
                MdSpan::Code("Metal".into()),
                MdSpan::Text(" ".into()),
                MdSpan::Mention("@alice".into()),
            ]
        );
    }
}
