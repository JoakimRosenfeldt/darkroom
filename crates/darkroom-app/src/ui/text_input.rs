use std::ops::Range;

use gpui::{
    App, ClipboardItem, Context, CursorStyle, EventEmitter, FocusHandle, Focusable, KeyDownEvent,
    MouseButton, SharedString, Window, div, prelude::*, px,
};

use super::theme::Theme;

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub enum TextInputEvent {
    Changed(String),
    Submit(String),
    Cancel,
}

pub struct TextInput {
    focus_handle: FocusHandle,
    value: String,
    placeholder: SharedString,
    cursor: usize,
    selection: Option<Range<usize>>,
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextInput {
    pub fn new(placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            value: String::new(),
            placeholder: placeholder.into(),
            cursor: 0,
            selection: None,
        }
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    #[allow(dead_code)]
    pub fn set_value(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        self.value = value.into();
        self.cursor = self.value.len();
        self.selection = None;
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.value.clear();
        self.cursor = 0;
        self.selection = None;
        cx.emit(TextInputEvent::Changed(String::new()));
        cx.notify();
    }

    fn delete_selection(&mut self) -> bool {
        if let Some(range) = self.selection.take() {
            let start = range.start.min(self.value.len());
            let end = range.end.min(self.value.len());
            if start < end {
                self.value.replace_range(start..end, "");
                self.cursor = start;
                return true;
            }
        }
        false
    }

    fn prev_char_boundary(&self, idx: usize) -> usize {
        let mut i = idx.min(self.value.len());
        if i == 0 {
            return 0;
        }
        i -= 1;
        while i > 0 && !self.value.is_char_boundary(i) {
            i -= 1;
        }
        i
    }

    fn next_char_boundary(&self, idx: usize) -> usize {
        let mut i = idx.min(self.value.len());
        if i >= self.value.len() {
            return self.value.len();
        }
        i += 1;
        while i < self.value.len() && !self.value.is_char_boundary(i) {
            i += 1;
        }
        i
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        let cmd = ks.modifiers.platform || ks.modifiers.control;

        if cmd {
            match ks.key.as_str() {
                "a" => {
                    self.selection = Some(0..self.value.len());
                    self.cursor = self.value.len();
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "c" => {
                    let text = if let Some(r) = &self.selection {
                        self.value[r.start.min(self.value.len())..r.end.min(self.value.len())]
                            .to_owned()
                    } else {
                        self.value.clone()
                    };
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    cx.stop_propagation();
                    return;
                }
                "x" => {
                    let text = if let Some(r) = &self.selection {
                        self.value[r.start.min(self.value.len())..r.end.min(self.value.len())]
                            .to_owned()
                    } else {
                        self.value.clone()
                    };
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    if !self.delete_selection() {
                        self.value.clear();
                        self.cursor = 0;
                    }
                    cx.emit(TextInputEvent::Changed(self.value.clone()));
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "v" => {
                    if let Some(item) = cx.read_from_clipboard()
                        && let Some(text) = item.text()
                    {
                        let clean: String = text.chars().filter(|c| *c != '\n' && *c != '\r').collect();
                        self.delete_selection();
                        let pos = self.cursor.min(self.value.len());
                        self.value.insert_str(pos, &clean);
                        self.cursor = pos + clean.len();
                        cx.emit(TextInputEvent::Changed(self.value.clone()));
                        cx.notify();
                    }
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }

        match ks.key.as_str() {
            "backspace" => {
                if !self.delete_selection() && self.cursor > 0 {
                    let prev = self.prev_char_boundary(self.cursor);
                    self.value.replace_range(prev..self.cursor, "");
                    self.cursor = prev;
                }
                cx.emit(TextInputEvent::Changed(self.value.clone()));
                cx.notify();
                cx.stop_propagation();
            }
            "delete" => {
                if !self.delete_selection() && self.cursor < self.value.len() {
                    let next = self.next_char_boundary(self.cursor);
                    self.value.replace_range(self.cursor..next, "");
                }
                cx.emit(TextInputEvent::Changed(self.value.clone()));
                cx.notify();
                cx.stop_propagation();
            }
            "left" => {
                self.selection = None;
                self.cursor = self.prev_char_boundary(self.cursor);
                cx.notify();
                cx.stop_propagation();
            }
            "right" => {
                self.selection = None;
                self.cursor = self.next_char_boundary(self.cursor);
                cx.notify();
                cx.stop_propagation();
            }
            "home" => {
                self.selection = None;
                self.cursor = 0;
                cx.notify();
                cx.stop_propagation();
            }
            "end" => {
                self.selection = None;
                self.cursor = self.value.len();
                cx.notify();
                cx.stop_propagation();
            }
            "enter" => {
                cx.emit(TextInputEvent::Submit(self.value.clone()));
                cx.stop_propagation();
            }
            "escape" => {
                cx.emit(TextInputEvent::Cancel);
                cx.stop_propagation();
            }
            _ => {
                if !cmd
                    && let Some(ch) = &ks.key_char
                    && !ch.is_empty()
                    && !ch.chars().all(char::is_control)
                {
                    self.delete_selection();
                    let pos = self.cursor.min(self.value.len());
                    self.value.insert_str(pos, ch);
                    self.cursor = pos + ch.len();
                    cx.emit(TextInputEvent::Changed(self.value.clone()));
                    cx.notify();
                    cx.stop_propagation();
                }
            }
        }
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        let empty = self.value.is_empty();
        let pos = self.cursor.min(self.value.len());
        let before = self.value[..pos].to_owned();
        let after = self.value[pos..].to_owned();
        let has_sel = self.selection.is_some();

        div()
            .id("text-input")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.focus_handle.focus(window, cx);
                    this.cursor = this.value.len();
                    this.selection = None;
                    cx.notify();
                }),
            )
            .w_full()
            .h(px(30.0))
            .px(px(8.0))
            .rounded(px(6.0))
            .bg(Theme::panel_raised())
            .border_1()
            .border_color(if focused {
                Theme::accent()
            } else {
                Theme::border_subtle()
            })
            .flex()
            .items_center()
            .overflow_hidden()
            .cursor(CursorStyle::IBeam)
            .text_size(px(12.0))
            .child(if empty && !focused {
                div()
                    .text_color(Theme::text_faint())
                    .child(self.placeholder.clone())
            } else if has_sel {
                div()
                    .bg(Theme::selection())
                    .text_color(Theme::text())
                    .px(px(2.0))
                    .child(self.value.clone())
            } else {
                div()
                    .flex()
                    .items_center()
                    .text_color(Theme::text())
                    .child(before)
                    .when(focused, |el| {
                        el.child(div().w(px(1.5)).h(px(14.0)).bg(Theme::accent()))
                    })
                    .child(after)
            })
    }
}
