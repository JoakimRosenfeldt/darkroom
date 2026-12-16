use gpui::{
    Div, ElementId, InteractiveElement, IntoElement, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, div, px,
};

use super::theme::Theme;

pub fn button_base(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.0))
        .px(px(10.0))
        .py(px(5.0))
        .text_size(px(12.0))
        .cursor_pointer()
}

pub fn primary_button(id: impl Into<ElementId>, label: impl Into<String>) -> Stateful<Div> {
    let text = label.into();
    button_base(id)
        .bg(Theme::accent())
        .text_color(Theme::accent_text())
        .hover(|s| s.bg(Theme::accent_hover()))
        .child(text)
}

pub fn secondary_button(id: impl Into<ElementId>, label: impl Into<String>) -> Stateful<Div> {
    let text = label.into();
    button_base(id)
        .bg(Theme::panel_raised())
        .border_1()
        .border_color(Theme::border_subtle())
        .text_color(Theme::text_muted())
        .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
        .child(text)
}

pub fn ghost_button(
    id: impl Into<ElementId>,
    label: impl Into<String>,
    active: bool,
) -> Stateful<Div> {
    let text = label.into();
    let base = button_base(id).px(px(8.0)).py(px(4.0));
    if active {
        base.bg(Theme::selection())
            .text_color(Theme::accent())
            .hover(|s| s.bg(Theme::selection()))
            .child(text)
    } else {
        base.text_color(Theme::text_muted())
            .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
            .child(text)
    }
}

pub fn danger_button(id: impl Into<ElementId>, label: impl Into<String>) -> Stateful<Div> {
    let text = label.into();
    button_base(id)
        .bg(Theme::reject_bg())
        .border_1()
        .border_color(Theme::danger())
        .text_color(Theme::danger())
        .hover(|s| s.opacity(0.9))
        .child(text)
}

pub fn pill_badge(label: impl Into<String>) -> Div {
    div()
        .rounded(px(4.0))
        .bg(Theme::panel_raised())
        .border_1()
        .border_color(Theme::border_subtle())
        .px(px(6.0))
        .py(px(2.0))
        .text_size(px(10.0))
        .text_color(Theme::text_muted())
        .child(label.into())
}

#[allow(dead_code)]
pub fn section_header(
    id: impl Into<ElementId>,
    title: &str,
    reset_label: Option<&str>,
    on_reset: Option<Box<dyn Fn(&mut gpui::Window, &mut gpui::App)>>,
) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .justify_between()
        .pt(px(8.0))
        .pb(px(4.0))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(Theme::text_dim())
                .child(title.to_uppercase()),
        );
    if let (Some(lbl), Some(cb)) = (reset_label, on_reset) {
        row = row.child(
            div()
                .id(id)
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(4.0))
                .text_size(px(11.0))
                .text_color(Theme::text_faint())
                .cursor_pointer()
                .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                .on_click(move |_, window, cx| cb(window, cx))
                .child(lbl.to_owned()),
        );
    }
    row
}

pub fn divider_h() -> Div {
    div().w_full().h(px(1.0)).bg(Theme::border_subtle())
}

pub fn divider_v() -> Div {
    div().h(px(20.0)).w(px(1.0)).bg(Theme::border_subtle())
}

pub fn checkbox_row(
    id: impl Into<ElementId>,
    label: impl Into<String>,
    checked: bool,
    on_toggle: impl Fn(bool, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let next = !checked;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.0))
        .py(px(3.0))
        .cursor_pointer()
        .on_click(move |_, window, cx| on_toggle(next, window, cx))
        .child(
            div()
                .w(px(14.0))
                .h(px(14.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(if checked {
                    Theme::accent()
                } else {
                    Theme::border()
                })
                .bg(if checked {
                    Theme::accent()
                } else {
                    Theme::panel_raised()
                })
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.0))
                .text_color(Theme::accent_text())
                .child(if checked { "✓" } else { "" }),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(Theme::text_muted())
                .child(label.into()),
        )
}

pub fn modal_backdrop(
    id: impl Into<ElementId>,
    max_width: f32,
    on_close: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    content: impl IntoElement,
) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .bg(Theme::overlay_backdrop())
        .flex()
        .items_center()
        .justify_center()
        .p(px(24.0))
        .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
            on_close(window, cx);
        })
        .child(
            div()
                .w(px(max_width))
                .max_w_full()
                .max_h_full()
                .rounded(px(10.0))
                .bg(Theme::panel())
                .border_1()
                .border_color(Theme::border())
                .shadow_lg()
                .overflow_hidden()
                .flex()
                .flex_col()
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(content),
        )
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}
