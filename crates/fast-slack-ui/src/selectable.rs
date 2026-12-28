//! Selecting the text of a sent message with the mouse. One selection at a
//! time, inside one message body.

use crate::text_input::word_at;
use gpui::{TextLayout, Bounds, TransformationMatrix, canvas, point, px, size, 
    AnyElement, App, FocusHandle, Global, HighlightStyle, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, SharedString, StyledText, div, prelude::*,
};
use std::ops::Range;
use std::rc::Rc;

/// A link in a line: where it shows, where it leads, what copying it gives.
#[derive(Clone, Debug)]
pub struct Link {
    pub range: Range<usize>,
    pub url: String,
    pub copy: String,
}

#[derive(Clone, Debug, Default)]
pub struct Line {
    pub text: String,
    pub links: Vec<Link>,
}

/// (line, byte)
type Spot = (usize, usize);

#[derive(Default)]
pub struct Selection {
    /// Where the keyboard goes while text is selected, for Cmd+C.
    pub home: Option<FocusHandle>,
    key: String,
    lines: Rc<Vec<Line>>,
    anchor: Spot,
    head: Spot,
}

impl Global for Selection {}

/// The part of line `n` between the two spots.
fn part(a: Spot, b: Spot, n: usize, len: usize) -> Option<Range<usize>> {
    let (start, end) = if a <= b { (a, b) } else { (b, a) };
    if n < start.0 || n > end.0 {
        return None;
    }
    let from = if n == start.0 { start.1.min(len) } else { 0 };
    let to = if n == end.0 { end.1.min(len) } else { len };
    (from < to).then_some(from..to)
}

/// What copying gives: a whole link gives its address, not its short form.
fn copied(lines: &[Line], a: Spot, b: Spot) -> Option<String> {
    let (start, end) = if a <= b { (a, b) } else { (b, a) };
    let out: Vec<String> = (start.0..=end.0.min(lines.len().saturating_sub(1)))
        .filter_map(|n| {
            let line = lines.get(n)?;
            let Some(range) = part(a, b, n, line.text.len()) else {
                return Some(String::new());
            };
            let mut text = String::new();
            let mut at = range.start;
            for link in &line.links {
                if link.range.start >= at && link.range.end <= range.end {
                    text.push_str(&line.text[at..link.range.start]);
                    text.push_str(&link.copy);
                    at = link.range.end;
                }
            }
            text.push_str(&line.text[at..range.end]);
            Some(text)
        })
        .collect();
    Some(out.join("\n")).filter(|t| !t.is_empty())
}

pub fn selected_text(cx: &App) -> Option<String> {
    let s = cx.try_global::<Selection>()?;
    copied(&s.lines, s.anchor, s.head)
}

pub fn clear(cx: &mut App) {
    if selected_text(cx).is_some() {
        let s = cx.default_global::<Selection>();
        s.head = s.anchor;
        cx.refresh_windows();
    }
}

/// Left empty before a bare address, for the chain drawn there.
pub const LINK_ROOM: &str = "\u{2003}\u{2009}";
const CHAIN: f32 = 14.0;

/// The chains in the room kept before addresses; drawn over the text, after it.
pub fn chains(layout: TextLayout, at: Vec<(usize, Option<gpui::Hsla>)>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, cx| {
            for (index, color) in at {
                let Some(at) = layout.position_for_index(index) else {
                    continue;
                };
                let top = at.y + (layout.line_height() - px(CHAIN)) / 2.0;
                let bounds = Bounds::new(point(at.x + px(1.0), top), size(px(CHAIN), px(CHAIN)));
                let color = color.unwrap_or_else(|| window.text_style().color);
                // A missing icon only leaves the room empty.
                let _ = window.paint_svg(
                    bounds,
                    "icons/link.svg".into(),
                    TransformationMatrix::unit(),
                    color,
                    cx,
                );
            }
        },
    )
    .absolute()
    .size_full()
}

/// One line of a message body, `styles` being its own marks, in order.
pub fn line(
    key: SharedString,
    n: usize,
    lines: Rc<Vec<Line>>,
    styles: Vec<(Range<usize>, HighlightStyle)>,
    selection_color: gpui::Hsla,
    cx: &App,
) -> AnyElement {
    let text = lines[n].text.clone();
    let selected = cx
        .try_global::<Selection>()
        .filter(|s| s.key == key.as_ref())
        .and_then(|s| part(s.anchor, s.head, n, text.len()));
    let colors: Vec<(Range<usize>, Option<gpui::Hsla>)> =
        styles.iter().map(|(r, s)| (r.clone(), s.color)).collect();
    let color_at = |i: usize| colors.iter().find(|(r, _)| r.contains(&i)).and_then(|(_, c)| *c);
    let styled = StyledText::new(SharedString::from(text.clone()))
        .with_highlights(overlay(styles, selected, selection_color));
    let layout = styled.layout().clone();
    let (down, moved, up) = (layout.clone(), layout.clone(), layout);
    let (down_key, move_key, up_key) = (key.clone(), key.clone(), key);
    let links = lines[n].links.clone();
    let chains: Vec<(usize, Option<gpui::Hsla>)> = links
        .iter()
        .filter(|l| lines[n].text[l.range.clone()].starts_with(LINK_ROOM))
        .map(|l| (l.range.start, color_at(l.range.start)))
        .collect();
    let chains = self::chains(styled.layout().clone(), chains);
    div()
        .relative()
        .w_full()
        .min_w_0()
        .min_h(px(22.0))
        .cursor_text()
        .child(styled)
        .child(chains)
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, window, cx| {
            let index = down
                .index_for_position(event.position)
                .unwrap_or_else(|closest| closest)
                .min(text.len());
            let (from, to) = match event.click_count {
                0 | 1 => (index, index),
                2 => {
                    let word = word_at(&text, index);
                    (word.start, word.end)
                }
                _ => (0, text.len()),
            };
            let selection = cx.default_global::<Selection>();
            selection.key = down_key.to_string();
            selection.lines = lines.clone();
            selection.anchor = (n, from);
            selection.head = (n, to);
            if let Some(home) = selection.home.clone() {
                window.focus(&home);
            }
            cx.refresh_windows();
        })
        .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
            if event.pressed_button != Some(MouseButton::Left) {
                return;
            }
            let index = moved
                .index_for_position(event.position)
                .unwrap_or_else(|closest| closest);
            let same = cx
                .try_global::<Selection>()
                .is_some_and(|s| s.key == move_key.as_ref() && s.head != (n, index));
            if same {
                cx.default_global::<Selection>().head = (n, index);
                cx.refresh_windows();
            }
        })
        // A click, not a drag, on a link opens it.
        .on_mouse_up(MouseButton::Left, move |event: &MouseUpEvent, _, cx| {
            let Ok(index) = up.index_for_position(event.position) else {
                return;
            };
            let dragged = cx
                .try_global::<Selection>()
                .is_some_and(|s| s.key == up_key.as_ref() && s.anchor != s.head);
            if !dragged && let Some(link) = links.iter().find(|l| l.range.contains(&index)) {
                cx.open_url(&link.url);
            }
        })
        .into_any_element()
}

/// The marks with the selection laid over them, as stretches not overlapping.
fn overlay(
    styles: Vec<(Range<usize>, HighlightStyle)>,
    selected: Option<Range<usize>>,
    color: gpui::Hsla,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let Some(selected) = selected else {
        return styles;
    };
    let mut cuts: Vec<usize> = styles
        .iter()
        .flat_map(|(r, _)| [r.start, r.end])
        .chain([selected.start, selected.end])
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .filter_map(|pair| {
            let (from, to) = (pair[0], pair[1]);
            let mark = styles.iter().find(|(r, _)| r.start <= from && to <= r.end);
            let inside = selected.start <= from && to <= selected.end;
            let mut style = mark.map(|m| m.1).unwrap_or_default();
            if inside {
                style.background_color = Some(color);
            }
            (mark.is_some() || inside).then_some((from..to, style))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_spans_lines_and_gives_links_whole() {
        let lines = [
            Line {
                text: "voir 🔗 a.fr ici".into(),
                links: vec![Link {
                    range: 5..14,
                    url: "https://a.fr".into(),
                    copy: "https://a.fr".into(),
                }],
            },
            Line::default(),
            Line {
                text: "fin".into(),
                links: Vec::new(),
            },
        ];
        let all = copied(&lines, (2, 3), (0, 0)).unwrap();
        assert_eq!(all, "voir https://a.fr ici\n\nfin");
        assert_eq!(copied(&lines, (0, 0), (0, 4)).unwrap(), "voir");
        assert_eq!(copied(&lines, (0, 2), (0, 2)), None);
    }
}
