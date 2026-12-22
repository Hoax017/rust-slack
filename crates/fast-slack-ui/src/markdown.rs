use crate::theme::SlackTheme;
use gpui::{AnyElement, FontWeight, div, prelude::*, px};

/// Inline Slack Markdown token produced by [`parse_inline_spans`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdSpan {
    Text(String),
    Bold(String),
    Code(String),
    Mention(String),
}

/// Lightweight zero-bloat inline Slack Markdown renderer:
/// `**bold**`, `` `inline code` `` (coral bordered pill), `@mention`/`#channel` blue pills,
/// and multiline lines.
pub fn render_markdown_body(text: &str, t: SlackTheme) -> impl IntoElement {
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_0p5()
        .children(text.lines().map(|line| {
            let spans = parse_inline_spans(line);
            if spans.len() == 1
                && let MdSpan::Text(plain) = &spans[0]
            {
                return div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(15.0))
                    .line_height(px(22.0))
                    .text_color(t.text_primary)
                    .child(plain.clone())
                    .into_any_element();
            }

            let mut children: Vec<AnyElement> = Vec::with_capacity(spans.len());
            for span in spans {
                match span {
                    MdSpan::Text(s) => {
                        for chunk in s.split_inclusive(' ') {
                            children.push(div().child(chunk.to_string()).into_any_element());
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
        }))
}

/// Parse a single line of Slack message text into inline Markdown spans.
pub fn parse_inline_spans(line: &str) -> Vec<MdSpan> {
    let mut out = Vec::new();
    let mut rest = line;

    while !rest.is_empty() {
        let next_bold = rest.find("**");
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

        if is_bold {
            let after = &rest[idx + 2..];
            if let Some(end) = after.find("**") {
                out.push(MdSpan::Bold(after[..end].to_string()));
                rest = &after[end + 2..];
            } else {
                push_text_with_mentions(&rest[idx..], &mut out);
                break;
            }
        } else {
            let after = &rest[idx + 1..];
            if let Some(end) = after.find('`') {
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
