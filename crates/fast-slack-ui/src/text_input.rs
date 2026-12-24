use gpui::{
    ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, Hsla, KeyDownEvent, SharedString,
    Window, div, prelude::*, px, rgb,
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
        let selection = self.selection().map(|r| (r.start, r.end));
        // Only where messages are written is the markup shown as it will read.
        let marks = self.multiline;
        let lines: Vec<gpui::Div> = if self.value.is_empty() {
            Vec::new()
        } else {
            let mut at = 0;
            self.value
                .split('\n')
                .map(|line| {
                    let row = line_row(
                        line,
                        at,
                        cursor,
                        selection,
                        is_focused,
                        marks,
                        self.caret_color,
                    );
                    at += line.len() + 1;
                    row
                })
                .collect()
        };
        let is_empty = self.value.is_empty();
        let placeholder = self.placeholder.clone();
        let text_col = self.text_color;
        let ph_col = self.placeholder_color;
        let caret_col = self.caret_color;

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    window.focus(&focus);
                    // A double click selects everything, a single one deselects.
                    this.anchor = (event.click_count > 1).then_some(0);
                    if this.anchor.is_some() {
                        this.cursor_byte = this.value.len();
                    }
                    cx.notify();
                }),
            )
            .w_full()
            .min_h(px(22.0))
            .flex()
            .items_center()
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
            .when(!is_empty, |d| {
                d.child(div().flex().flex_col().w_full().children(lines))
            })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Mark {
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

/// One line of the box: its pieces, the selection and the caret.
fn line_row(
    line: &str,
    at: usize,
    cursor: usize,
    selection: Option<(usize, usize)>,
    focused: bool,
    marks: bool,
    caret_color: Hsla,
) -> gpui::Div {
    let spans = if marks { marked_spans(line) } else { Vec::new() };
    let here = |byte: usize| byte.checked_sub(at).filter(|b| *b <= line.len());
    let caret = here(cursor).filter(|_| focused && selection.is_none());
    let mut cuts = vec![0, line.len()];
    for (span, _) in &spans {
        cuts.extend([span.start, span.start + 1, span.end - 1, span.end]);
    }
    if let Some((start, end)) = selection {
        cuts.extend([here(start), here(end)].into_iter().flatten());
    }
    cuts.extend(caret);
    cuts.sort_unstable();
    cuts.dedup();
    let bar = || div().w(px(1.5)).h(px(18.0)).bg(caret_color).into_any_element();
    let mut row: Vec<gpui::AnyElement> = Vec::new();
    for pair in cuts.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        if caret == Some(from) {
            row.push(bar());
        }
        let span = spans.iter().find(|(s, _)| s.start <= from && to <= s.end);
        // The markers themselves are not shown.
        if span.is_some_and(|(s, _)| from == s.start || to == s.end) {
            continue;
        }
        let selected = selection.is_some_and(|(s, e)| s <= at + from && at + to <= e);
        row.push(
            div()
                .when_some(span.map(|(_, mark)| *mark), |d, mark| match mark {
                    Mark::Code => d
                        .px_1()
                        .rounded(px(4.0))
                        .border_1()
                        .border_color(gpui::rgba(0x8888884D))
                        .bg(gpui::rgba(0x88888822))
                        .text_color(rgb(0xE8912D)),
                    Mark::Bold => d.font_weight(gpui::FontWeight::BOLD),
                    Mark::Italic => d.italic(),
                    Mark::Strike => d.line_through(),
                })
                .when(selected, |d| d.bg(gpui::rgba(0x1D9BD155)))
                .child(line[from..to].to_string())
                .into_any_element(),
        );
    }
    if caret == Some(line.len()) {
        row.push(bar());
    }
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .w_full()
        .min_h(px(22.0))
        .children(row)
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
