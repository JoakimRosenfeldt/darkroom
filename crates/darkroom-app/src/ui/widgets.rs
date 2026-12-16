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
        .rounded(px(8.0))
        .px(px(12.0))
        .py(px(6.0))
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
        .border_color(Theme::border())
        .text_color(Theme::text_muted())
        .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
        .child(text)
}

#[allow(dead_code)]
pub fn outline_button(id: impl Into<ElementId>, label: impl Into<String>) -> Stateful<Div> {
    let text = label.into();
    button_base(id)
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
    let base = button_base(id).rounded(px(6.0)).px(px(8.0)).py(px(4.0));
    if active {
        base.bg(Theme::selection())
            .text_color(Theme::text())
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
        .bg(Theme::red_bg())
        .border_1()
        .border_color(Theme::red_border())
        .text_color(Theme::red_text())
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
        .font_family(Theme::mono_font())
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
        .child(checkbox_box(checked))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(Theme::text_muted())
                .child(label.into()),
        )
}

/// 2-line Preference row with title + description on the left and checkbox on the right (matching PreferencesDialog.tsx).
pub fn pref_toggle_row(
    id: impl Into<ElementId>,
    title: impl Into<String>,
    description: impl Into<String>,
    checked: bool,
    disabled: bool,
    on_toggle: impl Fn(bool, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Stateful<Div> {
    let next = !checked;
    let mut row = div()
        .id(id)
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .py(px(6.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(Theme::text())
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(Theme::text_dim())
                        .child(description.into()),
                ),
        )
        .child(checkbox_box(checked));

    if disabled {
        row = row.opacity(0.45);
    } else {
        row = row
            .cursor_pointer()
            .on_click(move |_, window, cx| on_toggle(next, window, cx));
    }
    row
}

fn checkbox_box(checked: bool) -> Div {
    div()
        .w(px(14.0))
        .h(px(14.0))
        .flex_shrink_0()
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
            Theme::panel()
        })
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(10.0))
        .text_color(Theme::accent_text())
        .child(if checked { "✓" } else { "" })
}

/// Centered modal backdrop matching Darkroom React modals (`bg-lr-panel-raised`, `rounded-xl`, `bg-[#0a0908]/65`).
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
        .on_click(move |_, window, cx| on_close(window, cx))
        .child(
            div()
                .w(px(max_width))
                .max_h(px(780.0))
                .rounded(px(12.0))
                .bg(Theme::panel_raised())
                .border_1()
                .border_color(Theme::border())
                .overflow_hidden()
                .flex()
                .flex_col()
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                })
                .child(content),
        )
}

/// Top-anchored spotlight popup backdrop matching `AlbumPickerPopup`, `RemovePhotosPopup`,
/// `DeleteAlbumConfirm`, and `DeleteFromDiskConfirm` (`pt-[18vh]`, `w-80`, `rounded-xl`, `bg-lr-panel-raised`).
pub fn top_modal_backdrop(
    id: impl Into<ElementId>,
    width: f32,
    danger_border: bool,
    on_close: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
    content: impl IntoElement,
) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .bg(Theme::backdrop_60())
        .flex()
        .items_start()
        .justify_center()
        .pt(px(130.0))
        .on_click(move |_, window, cx| on_close(window, cx))
        .child(
            div()
                .w(px(width))
                .rounded(px(12.0))
                .bg(Theme::panel_raised())
                .border_1()
                .border_color(if danger_border {
                    Theme::red_border()
                } else {
                    Theme::border()
                })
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
