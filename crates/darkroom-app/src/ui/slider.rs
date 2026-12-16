use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::{
    App, Bounds, CursorStyle, Div, ElementId, Hsla, InteractiveElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Styled, Window, canvas,
    div, linear_color_stop, linear_gradient, prelude::*, px,
};

use super::theme::Theme;

#[derive(Clone)]
pub struct SliderTrackGradient {
    pub left: Hsla,
    pub right: Hsla,
}

pub struct DevelopSliderProps {
    pub id: ElementId,
    pub label: String,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub reset_value: f64,
    pub suffix: &'static str,
    pub precision: usize,
    pub gradient: Option<SliderTrackGradient>,
}

/// Interactive Lightroom-style slider row (`92px label | track | 58px readout`):
/// - Drag smoothly along the track (fires `on_change` live during drag, `on_commit` on release)
/// - Click the label or double-click the track to reset to `reset_value`
/// - Optional left-to-right gradient track (for Warmth, Tint, Vibrance, Saturation, HSL Hue)
pub fn develop_slider_row(
    props: DevelopSliderProps,
    on_change: impl Fn(f64, &mut Window, &mut App) + 'static,
    on_commit: impl Fn(f64, &mut Window, &mut App) + 'static,
) -> Div {
    let bounds_cell: Arc<Mutex<Option<Bounds<Pixels>>>> = Arc::new(Mutex::new(None));
    let dragging: Arc<Mutex<bool>> = Arc::new(Mutex::new(false));

    let min = props.min;
    let max = props.max;
    let step = props.step.max(1e-6);
    let reset_val = props.reset_value;
    let span = (max - min).max(1e-6);
    let frac = ((props.value - min) / span).clamp(0.0, 1.0) as f32;
    let is_modified = (props.value - reset_val).abs() > step * 0.25;

    let formatted = if props.precision == 0 {
        format!("{:.0}{}", props.value, props.suffix)
    } else {
        format!("{:+.*}", props.precision, props.value) + props.suffix
    };

    let on_change = Rc::new(on_change);
    let on_commit = Rc::new(on_commit);

    let compute_val = move |pos_x: Pixels, bounds: Bounds<Pixels>| -> f64 {
        let w: f32 = bounds.size.width.into();
        let ox: f32 = bounds.origin.x.into();
        let px_x: f32 = pos_x.into();
        let t = ((px_x - ox) / w.max(1.0)).clamp(0.0, 1.0) as f64;
        let raw = min + t * span;
        let snapped = (raw / step).round() * step;
        snapped.clamp(min, max)
    };

    let b_paint = bounds_cell.clone();
    let b_down = bounds_cell.clone();
    let b_move = bounds_cell.clone();
    let b_up = bounds_cell.clone();

    let d_down = dragging.clone();
    let d_move = dragging.clone();
    let d_up = dragging.clone();

    let oc_down = on_change.clone();
    let oc_move = on_change.clone();
    let ocm_down = on_commit.clone();
    let ocm_up = on_commit.clone();
    let ocm_reset = on_commit.clone();

    let track_bg = if let Some(grad) = props.gradient {
        div()
            .w_full()
            .h(px(3.0))
            .rounded(px(2.0))
            .bg(linear_gradient(
                90.0,
                linear_color_stop(grad.left, 0.0),
                linear_color_stop(grad.right, 1.0),
            ))
    } else {
        div()
            .w_full()
            .h(px(3.0))
            .rounded(px(2.0))
            .bg(Theme::border())
            .relative()
            .child(
                div()
                    .h_full()
                    .w(gpui::relative(frac))
                    .rounded(px(2.0))
                    .bg(if is_modified {
                        Theme::accent()
                    } else {
                        Theme::text_dim()
                    }),
            )
    };

    let label_id = ElementId::Name(format!("{:?}-reset", props.id).into());

    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.0))
        .py(px(2.0))
        .child(
            div()
                .id(label_id)
                .w(px(88.0))
                .flex_shrink_0()
                .text_size(px(11.5))
                .text_color(if is_modified {
                    Theme::text()
                } else {
                    Theme::text_muted()
                })
                .cursor_pointer()
                .hover(|s| s.text_color(Theme::accent()))
                .on_click(move |_, window, cx| {
                    ocm_reset(reset_val, window, cx);
                })
                .child(props.label),
        )
        .child(
            div()
                .id(props.id)
                .flex_1()
                .h(px(20.0))
                .relative()
                .flex()
                .items_center()
                .cursor(CursorStyle::ResizeLeftRight)
                .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                    if ev.click_count >= 2 {
                        ocm_down(reset_val, window, cx);
                        return;
                    }
                    *d_down.lock().unwrap() = true;
                    if let Some(bounds) = *b_down.lock().unwrap() {
                        let v = compute_val(ev.position.x, bounds);
                        oc_down(v, window, cx);
                    }
                })
                .on_mouse_move(move |ev: &MouseMoveEvent, window, cx| {
                    if !*d_move.lock().unwrap() {
                        return;
                    }
                    if !ev.dragging() {
                        *d_move.lock().unwrap() = false;
                        return;
                    }
                    if let Some(bounds) = *b_move.lock().unwrap() {
                        let v = compute_val(ev.position.x, bounds);
                        oc_move(v, window, cx);
                    }
                })
                .on_mouse_up(MouseButton::Left, move |ev: &MouseUpEvent, window, cx| {
                    let was = std::mem::replace(&mut *d_up.lock().unwrap(), false);
                    if was
                        && let Some(bounds) = *b_up.lock().unwrap()
                    {
                        let v = compute_val(ev.position.x, bounds);
                        ocm_up(v, window, cx);
                    }
                })
                .child(
                    canvas(
                        move |bounds, _window, _cx| {
                            *b_paint.lock().unwrap() = Some(bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(track_bg)
                .child(
                    div()
                        .absolute()
                        .left(gpui::relative(frac))
                        .ml(px(-6.0))
                        .w(px(12.0))
                        .h(px(12.0))
                        .rounded_full()
                        .bg(Theme::text())
                        .border_1()
                        .border_color(Theme::toolbar())
                        .shadow_sm(),
                ),
        )
        .child(
            div()
                .w(px(54.0))
                .flex_shrink_0()
                .text_right()
                .text_size(px(11.0))
                .text_color(if is_modified {
                    Theme::text()
                } else {
                    Theme::text_dim()
                })
                .child(formatted),
        )
}
