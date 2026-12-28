use gpui::{
    ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, HighlightStyle, Hsla,
    KeyDownEvent, Pixels, Point, ScrollHandle, SharedString, StyledText, TextLayout, Window, canvas, div, fill,
    point, prelude::*, px, rgb, size,
};

/// Event emitted by `SlackTextInput` when the user edits text or presses Enter.
#[derive(Debug, Clone)]
pub enum TextInputEvent {
    Changed(String),
    Submitted(String),
    Escape,
}

/// Lightweight, 100% pure-native GPUI text input with theme-aware colors,
/// cursor navigation, clipboard copy/paste, Shift+Enter newlines, and zero bloat.
pub struct SlackTextInput {
    focus_handle: FocusHandle,
    value: String,
    cursor_byte: usize,
    /// Other end of the selection, when there is one.
    anchor: Option<usize>,
    placeholder: SharedString,
    multiline: bool,
    /// Enter submits even with nothing written (files are waiting).
    pub submit_empty: bool,
    text_color: Hsla,
    placeholder_color: Hsla,
    caret_color: Hsla,
    /// Where the text was last drawn, to find what the mouse points at.
    drawn: Option<(TextLayout, Shown)>,
    /// A long text scrolls inside its box.
    scroll: ScrollHandle,
    /// Where the cursor was last brought into view: the wheel is then free.
    followed: usize,
}

impl SlackTextInput {
    pub fn new(
        placeholder: impl Into<SharedString>,
        multiline: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            value: String::new(),
            cursor_byte: 0,
            anchor: None,
            placeholder: placeholder.into(),
            multiline,
            submit_empty: false,
            text_color: rgb(0xD1D2D3).into(),
            placeholder_color: rgb(0x9A9B9E).into(),
            caret_color: rgb(0x1D9BD1).into(),
            drawn: None,
            scroll: ScrollHandle::new(),
            followed: 0,
        }
    }

    pub fn set_colors(&mut self, text: Hsla, placeholder: Hsla, caret: Hsla, cx: &mut Context<Self>) {
        self.text_color = text;
        self.placeholder_color = placeholder;
        self.caret_color = caret;
        cx.notify();
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    fn selection(&self) -> Option<std::ops::Range<usize>> {
        let anchor = self.anchor?.min(self.value.len());
        let cursor = self.cursor_byte.min(self.value.len());
        (anchor != cursor).then(|| anchor.min(cursor)..anchor.max(cursor))
    }

    /// The byte of the text under `at`, or the closest one.
    fn index_at(&self, at: Point<Pixels>) -> Option<usize> {
        let (layout, shown) = self.drawn.as_ref()?;
        let index = layout.index_for_position(at).unwrap_or_else(|closest| closest);
        Some(boundary(&self.value, shown.source(index)))
    }

    /// The same column one drawn line above or below, when there is one.
    fn line_move(&self, down: bool) -> Option<usize> {
        let (layout, shown) = self.drawn.as_ref()?;
        let here = layout.position_for_index(shown.shown(self.cursor_byte))?;
        let line = layout.line_height();
        let y = if down { here.y + line * 1.5 } else { here.y - line * 0.5 };
        let bounds = layout.bounds();
        if y < bounds.top() || y > bounds.bottom() {
            return None;
        }
        self.index_at(point(here.x, y))
    }

    fn mouse_down(&mut self, at: Point<Pixels>, clicks: usize, shift: bool, cx: &mut Context<Self>) {
        let Some(index) = self.index_at(at) else {
            return;
        };
        match clicks {
            0 | 1 => {
                if shift {
                    self.anchor.get_or_insert(self.cursor_byte);
                } else {
                    self.anchor = Some(index);
                }
                self.cursor_byte = index;
            }
            // A double click takes the word, a triple one everything.
            2 => {
                let word = word_at(&self.value, index);
                self.anchor = Some(word.start);
                self.cursor_byte = word.end;
            }
            _ => {
                self.anchor = Some(0);
                self.cursor_byte = self.value.len();
            }
        }
        cx.notify();
    }

    fn drag_to(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.anchor.is_some()
            && let Some(index) = self.index_at(at)
            && index != self.cursor_byte
        {
            self.cursor_byte = index;
            cx.notify();
        }
    }

    /// Removes the selected text; false when nothing was selected.
    fn delete_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let range = self.selection();
        self.anchor = None;
        let Some(range) = range else {
            return false;
        };
        self.cursor_byte = range.start;
        self.value.drain(range);
        cx.emit(TextInputEvent::Changed(self.value.clone()));
        cx.notify();
        true
    }

    fn move_cursor(&mut self, to: usize, extend: bool, cx: &mut Context<Self>) {
        if extend {
            self.anchor.get_or_insert(self.cursor_byte);
        } else {
            self.anchor = None;
        }
        self.cursor_byte = to;
        cx.notify();
    }

    /// Replaces the last `len` bytes, which must end on a character boundary.
    pub fn replace_tail(&mut self, len: usize, with: &str, cx: &mut Context<Self>) {
        self.anchor = None;
        self.value.truncate(self.value.len() - len);
        self.cursor_byte = self.value.len();
        self.insert_str(with, cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.anchor = None;
        self.value.clear();
        self.cursor_byte = 0;
        cx.notify();
    }

    /// Puts back a text written earlier: not typing, so nobody is told.
    pub fn set_value(&mut self, value: &str, cx: &mut Context<Self>) {
        self.anchor = None;
        self.value = value.to_string();
        self.cursor_byte = self.value.len();
        cx.notify();
    }

    pub fn insert_str(&mut self, s: &str, cx: &mut Context<Self>) {
        self.delete_selection(cx);
        let idx = self.cursor_byte.min(self.value.len());
        self.value.insert_str(idx, s);
        self.cursor_byte = idx + s.len();
        let text = self.value.clone();
        cx.emit(TextInputEvent::Changed(text));
        cx.notify();
    }

    pub fn wrap_selection(&mut self, prefix: &str, suffix: &str, cx: &mut Context<Self>) {
        let selected = self
            .selection()
            .map(|r| self.value[r].to_string())
            .unwrap_or_default();
        let empty = selected.is_empty();
        self.insert_str(&format!("{prefix}{selected}{suffix}"), cx);
        // Nothing selected: leave the cursor between the two markers.
        if empty {
            self.cursor_byte -= suffix.len();
        }
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;

        if mods.platform {
            match key {
                "v" => {
                    if let Some(item) = cx.read_from_clipboard()
                        && let Some(text) = item.text()
                    {
                        self.insert_str(&text, cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                "c" | "x" => {
                    let selected = self.selection();
                    let text = selected
                        .clone()
                        .map_or(self.value.as_str(), |r| &self.value[r]);
                    if !text.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
                    }
                    if key == "x" {
                        self.delete_selection(cx);
                    }
                    cx.stop_propagation();
                    return;
                }
                "a" => {
                    self.anchor = Some(0);
                    self.cursor_byte = self.value.len();
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "left" => {
                    self.move_cursor(0, mods.shift, cx);
                    cx.stop_propagation();
                    return;
                }
                "right" => {
                    self.move_cursor(self.value.len(), mods.shift, cx);
                    cx.stop_propagation();
                    return;
                }
                "backspace" => {
                    self.anchor = None;
                    self.value.clear();
                    self.cursor_byte = 0;
                    cx.emit(TextInputEvent::Changed(String::new()));
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                _ => return,
            }
        }

        match key {
            "escape" => {
                cx.emit(TextInputEvent::Escape);
                cx.stop_propagation();
            }
            "enter" => {
                if self.multiline && mods.shift {
                    self.insert_str("\n", cx);
                } else {
                    let submitted = self.value.trim().to_string();
                    if !submitted.is_empty() || self.submit_empty {
                        self.anchor = None;
                        self.value.clear();
                        self.cursor_byte = 0;
                        cx.emit(TextInputEvent::Submitted(submitted));
                        cx.notify();
                    }
                }
                cx.stop_propagation();
            }
            "backspace" => {
                if !self.delete_selection(cx) && self.cursor_byte > 0 {
                    let prev = prev_char_boundary(&self.value, self.cursor_byte);
                    self.value.drain(prev..self.cursor_byte);
                    self.cursor_byte = prev;
                    let text = self.value.clone();
                    cx.emit(TextInputEvent::Changed(text));
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "delete" => {
                if !self.delete_selection(cx) && self.cursor_byte < self.value.len() {
                    let next = next_char_boundary(&self.value, self.cursor_byte);
                    self.value.drain(self.cursor_byte..next);
                    let text = self.value.clone();
                    cx.emit(TextInputEvent::Changed(text));
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "left" => {
                let to = match self.selection() {
                    Some(r) if !mods.shift => r.start,
                    _ if self.cursor_byte == 0 => 0,
                    _ => prev_char_boundary(&self.value, self.cursor_byte),
                };
                self.move_cursor(to, mods.shift, cx);
                cx.stop_propagation();
            }
            "right" => {
                let to = match self.selection() {
                    Some(r) if !mods.shift => r.end,
                    _ => next_char_boundary(&self.value, self.cursor_byte),
                };
                self.move_cursor(to, mods.shift, cx);
                cx.stop_propagation();
            }
            "up" | "down" => {
                // On the first or last line, the arrow is for someone else.
                if let Some(to) = self.line_move(key == "down") {
                    self.move_cursor(to, mods.shift, cx);
                    cx.stop_propagation();
                }
            }
            "home" => {
                self.move_cursor(0, mods.shift, cx);
                cx.stop_propagation();
            }
            "end" => {
                self.move_cursor(self.value.len(), mods.shift, cx);
                cx.stop_propagation();
            }
            "space" => {
                self.insert_str(" ", cx);
                cx.stop_propagation();
            }
            _ => {
                if let Some(ch) = &event.keystroke.key_char
                    && !ch.is_empty()
                    && !mods.control
                {
                    self.insert_str(ch, cx);
                    cx.stop_propagation();
                }
            }
        }
    }
}

impl EventEmitter<TextInputEvent> for SlackTextInput {}

impl Focusable for SlackTextInput {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SlackTextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_focused = self.focus_handle.is_focused(window);
        let focus = self.focus_handle.clone();
        let cursor = self.cursor_byte.min(self.value.len());
        let selection = self.selection();
        let is_empty = self.value.is_empty();
        let placeholder = self.placeholder.clone();
        let text_col = self.text_color;
        let ph_col = self.placeholder_color;
        let caret_col = self.caret_color;

        self.drawn = None;
        let follow = cursor != std::mem::replace(&mut self.followed, cursor);
        let scroll = self.scroll.clone();
        // Never taller than this, so that the box stays on screen.
        let tallest = (window.viewport_size().height * 0.4).max(px(110.0));
        let body = (!is_empty).then(|| {
            // Only where messages are written is the markup shown as it will read.
            let shown = Shown::new(&self.value, self.multiline, Some(cursor));
            let text = StyledText::new(SharedString::from(shown.text.clone()))
                .with_highlights(shown.highlights(selection.clone()));
            let layout = text.layout().clone();
            let index = shown.shown(cursor);
            let chains: Vec<(usize, Option<Hsla>)> = shown
                .marks
                .iter()
                .filter(|m| m.1 == Mark::Link)
                .map(|m| (m.0.start, Some(rgb(0x1D9BD1).into())))
                .collect();
            let chained = layout.clone();
            let caret = is_focused && selection.is_none();
            self.drawn = Some((layout.clone(), shown));
            div()
                .relative()
                .flex_none()
                .w_full()
                .min_w_0()
                .child(text)
                .child(crate::selectable::chains(chained, chains))
                // Drawn after the text, which has its layout by then.
                .child(
                    canvas(
                        |_, _, _| {},
                        move |_, _, window, _| {
                            let Some(at) = layout.position_for_index(index) else {
                                return;
                            };
                            if follow {
                                let view = scroll.bounds();
                                let line = layout.line_height();
                                let by = if at.y < view.top() {
                                    view.top() - at.y
                                } else if at.y + line > view.bottom() {
                                    view.bottom() - at.y - line
                                } else {
                                    px(0.0)
                                };
                                if by != px(0.0) {
                                    let offset = scroll.offset();
                                    scroll.set_offset(point(offset.x, offset.y + by));
                                    window.request_animation_frame();
                                }
                            }
                            if caret {
                                let top = at + point(px(0.0), px(2.0));
                                let bar = gpui::Bounds::new(top, size(px(1.5), px(18.0)));
                                window.paint_quad(fill(bar, caret_col));
                            }
                        },
                    )
                    .absolute()
                    .size_full(),
                )
        });

        div()
            .id("slack-text-input")
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .max_h(tallest)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    window.focus(&focus);
                    crate::selectable::clear(cx);
                    this.mouse_down(event.position, event.click_count, event.modifiers.shift, cx);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(gpui::MouseButton::Left) {
                    this.drag_to(event.position, cx);
                }
            }))
            .w_full()
            .min_w_0()
            .min_h(px(22.0))
            // A column, not centred: the top of a long text must stay reachable.
            .flex()
            .flex_col()
            .cursor_text()
            .text_size(px(15.0))
            .line_height(px(22.0))
            .text_color(text_col)
            .when(is_empty && !is_focused, |d| {
                d.text_color(ph_col).child(placeholder.clone())
            })
            .when(is_empty && is_focused, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .child(div().w(px(1.5)).h(px(18.0)).bg(caret_col))
                        .child(div().ml(px(2.0)).text_color(ph_col).child(placeholder)),
                )
            })
            .children(body)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mark {
    Link,
    Code,
    Bold,
    Italic,
    Strike,
}

/// The styled stretches of a line, markers included, in order.
fn marked_spans(line: &str) -> Vec<(std::ops::Range<usize>, Mark)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(c) = line[from..].chars().next() {
        let open = from;
        from += c.len_utf8();
        let mark = match c {
            '`' => Mark::Code,
            '*' => Mark::Bold,
            '_' => Mark::Italic,
            '~' => Mark::Strike,
            _ => continue,
        };
        // As in Slack: not inside a word, and no space against a marker.
        let inside_word = line[..open].chars().next_back().is_some_and(char::is_alphanumeric);
        if mark != Mark::Code && inside_word {
            continue;
        }
        let Some(len) = line[from..].find(c) else {
            continue;
        };
        let body = &line[from..from + len];
        if body.is_empty()
            || (mark != Mark::Code
                && (body.starts_with(char::is_whitespace)
                    || body.ends_with(char::is_whitespace)
                    || line[from + len + 1..].starts_with(char::is_alphanumeric)))
        {
            continue;
        }
        out.push((open..from + len + 1, mark));
        from += len + 1;
    }
    out
}

const SCHEMES: [&str; 2] = ["https://", "http://"];

/// The web addresses written in `text`.
pub(crate) fn links_in(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        let kept = word.trim_end().trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
        let host = SCHEMES.iter().find_map(|s| kept.strip_prefix(s));
        let dotted = |h: &str| h.split('/').next().is_some_and(|h| h.trim_end_matches('.').contains('.'));
        if host.is_some_and(dotted) {
            out.push(at..at + kept.len());
        }
        at += word.len();
    }
    out
}

/// The text as drawn, its markers hidden, and how it maps to what was typed.
struct Shown {
    text: String,
    /// (start in `text`, start in the typed text, length)
    pieces: Vec<(usize, usize, usize)>,
    /// Styled stretches of `text`.
    marks: Vec<(std::ops::Range<usize>, Mark)>,
}

impl Shown {
    fn new(value: &str, marked: bool, cursor: Option<usize>) -> Self {
        let mut out = Self {
            text: String::new(),
            pieces: Vec::new(),
            marks: Vec::new(),
        };
        let mut at = 0;
        for (n, line) in value.split('\n').enumerate() {
            if n > 0 {
                out.push(value, at - 1, at);
            }
            let spans = if marked { marked_spans(line) } else { Vec::new() };
            let mut from = 0;
            for (span, mark) in spans {
                out.push_linked(value, at + from, at + span.start, cursor);
                let start = out.text.len();
                out.push(value, at + span.start + 1, at + span.end - 1);
                out.marks.push((start..out.text.len(), mark));
                from = span.end;
            }
            if marked {
                out.push_linked(value, at + from, at + line.len(), cursor);
            } else {
                out.push(value, at + from, at + line.len());
            }
            at += line.len() + 1;
        }
        out
    }

    /// Like `push`, addresses reading as Slack shows them: a chain and no
    /// scheme. The one the cursor is inside stays whole, to be corrected.
    fn push_linked(&mut self, value: &str, from: usize, to: usize, cursor: Option<usize>) {
        if from >= to {
            return;
        }
        let mut done = from;
        for link in links_in(&value[from..to]) {
            let (start, end) = (from + link.start, from + link.end);
            if cursor.is_some_and(|c| c > start && c < end) {
                continue;
            }
            let scheme = SCHEMES
                .iter()
                .find(|s| value[start..].starts_with(**s))
                .map_or(0, |s| s.len());
            self.push(value, done, start);
            let chip = self.text.len();
            self.text.push_str(crate::selectable::LINK_ROOM);
            self.push(value, start + scheme, end);
            self.marks.push((chip..self.text.len(), Mark::Link));
            done = end;
        }
        self.push(value, done, to);
    }

    fn push(&mut self, value: &str, from: usize, to: usize) {
        if from < to {
            self.pieces.push((self.text.len(), from, to - from));
            self.text.push_str(&value[from..to]);
        }
    }

    /// Where a byte of the typed text is drawn.
    fn shown(&self, source: usize) -> usize {
        for &(shown, from, len) in &self.pieces {
            if source <= from + len {
                return shown + source.saturating_sub(from);
            }
        }
        self.text.len()
    }

    /// The byte of the typed text drawn at `shown`.
    fn source(&self, shown: usize) -> usize {
        let mut last = 0;
        for &(start, from, len) in &self.pieces {
            if shown <= start + len {
                return from + shown.saturating_sub(start);
            }
            last = from + len;
        }
        last
    }

    /// Marks and selection (given in typed bytes) as stretches not overlapping.
    fn highlights(
        &self,
        selection: Option<std::ops::Range<usize>>,
    ) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
        let selection = selection.map(|r| self.shown(r.start)..self.shown(r.end));
        let mut cuts: Vec<usize> = self
            .marks
            .iter()
            .flat_map(|(r, _)| [r.start, r.end])
            .chain(selection.iter().flat_map(|r| [r.start, r.end]))
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        cuts.windows(2)
            .filter_map(|pair| {
                let (from, to) = (pair[0], pair[1]);
                let mark = self.marks.iter().find(|(r, _)| r.start <= from && to <= r.end);
                let selected = selection
                    .as_ref()
                    .is_some_and(|r| r.start <= from && to <= r.end);
                let mut style = HighlightStyle::default();
                match mark.map(|m| m.1) {
                    Some(Mark::Code) => {
                        style.color = Some(rgb(0xE8912D).into());
                        style.background_color = Some(gpui::rgba(0x88888822).into());
                    }
                    Some(Mark::Bold) => style.font_weight = Some(gpui::FontWeight::BOLD),
                    Some(Mark::Italic) => style.font_style = Some(gpui::FontStyle::Italic),
                    Some(Mark::Strike) => {
                        style.strikethrough = Some(gpui::StrikethroughStyle {
                            thickness: px(1.0),
                            color: None,
                        })
                    }
                    Some(Mark::Link) => {
                        style.color = Some(rgb(0x1D9BD1).into());
                        style.background_color = Some(gpui::rgba(0x1D9BD126).into());
                    }
                    None => {}
                }
                if selected {
                    style.background_color = Some(gpui::rgba(0x1D9BD155).into());
                }
                (mark.is_some() || selected).then_some((from..to, style))
            })
            .collect()
    }
}

/// The closest character boundary at or before `index`.
fn boundary(s: &str, index: usize) -> usize {
    let mut i = index.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The word around `index`; empty when there is none.
pub(crate) fn word_at(s: &str, index: usize) -> std::ops::Range<usize> {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    let start = s[..index]
        .char_indices()
        .rev()
        .take_while(|(_, c)| part(*c))
        .last()
        .map_or(index, |(i, _)| i);
    let end = s[index..]
        .char_indices()
        .find(|(_, c)| !part(*c))
        .map_or(s.len(), |(i, _)| index + i);
    start..end
}

#[cfg(test)]
mod mark_tests {
    use super::*;

    #[test]
    fn marks_follow_slack_rules() {
        assert_eq!(marked_spans("`hhh`"), vec![(0..5, Mark::Code)]);
        assert_eq!(
            marked_spans("a *b* _c_ ~d~"),
            vec![(2..5, Mark::Bold), (6..9, Mark::Italic), (10..13, Mark::Strike)]
        );
        assert!(marked_spans("snake_case_name 2 * 3 * 4 ``").is_empty());
    }

    #[test]
    fn addresses_read_as_chips_unless_the_cursor_is_inside() {
        let value = "voir https://a.fr/x. ok";
        assert_eq!(links_in(value), vec![5..19]);
        assert!(links_in("https://rien http:// a.fr").is_empty());
        let chip = Shown::new(value, true, Some(value.len()));
        assert_eq!(chip.text, format!("voir {}a.fr/x. ok", crate::selectable::LINK_ROOM));
        assert_eq!(chip.source(chip.shown(19)), 19);
        assert_eq!(chip.source(chip.text.len()), value.len());
        assert_eq!(Shown::new(value, true, Some(9)).text, value);
    }

    #[test]
    fn hidden_markers_keep_positions_right() {
        let shown = Shown::new("a *é* b\nfin", true, None);
        assert_eq!(shown.text, "a é b\nfin");
        // After the hidden markers, both ways.
        assert_eq!(shown.source(shown.shown(8)), 8);
        assert_eq!(shown.shown(3), 2);
        assert_eq!(shown.source(shown.text.len()), "a *é* b\nfin".len());
        assert_eq!(Shown::new("*a*", false, None).text, "*a*");
        assert_eq!(word_at("un été là", 5), 3..8);
    }
}

fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.saturating_sub(1);
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = (idx + 1).min(s.len());
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}
