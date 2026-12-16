use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::{
    App, Bounds, CursorStyle, Div, ElementId, Hsla, InteractiveElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Styled, Window, canvas,
    div, prelude::*, px, rgb, rgb_to_hsla, size,
};

use super::theme::Theme;

/// Multi-stop horizontal track gradient (matching `.develop-slider` CSS gradients).
#[derive(Clone)]
pub struct SliderTrackGradient {
    pub stops: Vec<(f32, Hsla)>,
}

#[allow(dead_code)]
impl SliderTrackGradient {
    pub fn two(left: Hsla, right: Hsla) -> Self {
        Self {
            stops: vec![(0.0, left), (1.0, right)],
        }
    }

    pub fn three(left: Hsla, mid: Hsla, right: Hsla) -> Self {
        Self {
            stops: vec![(0.0, left), (0.5, mid), (1.0, right)],
        }
    }

    pub fn multi(hex_colors: &[u32]) -> Self {
        let n = hex_colors.len().max(2);
        let stops = hex_colors
            .iter()
            .enumerate()
            .map(|(i, &c)| (i as f32 / (n - 1) as f32, rgb_to_hsla(rgb(c))))
            .collect();
        Self { stops }
    }

    pub fn temperature() -> Self {
        Self::multi(&[0x4f8fc0, 0xd9d3cb, 0xe8b44c])
    }

    pub fn tint() -> Self {
        Self::multi(&[0x5cb073, 0xd9d3cb, 0x8e6ec4])
    }

    pub fn vibrance() -> Self {
        Self::multi(&[
            0x6e6863, 0x93887f, 0xb5806f, 0xa89a6e, 0x7fa085, 0x7290ab, 0x9082ab,
        ])
    }

    pub fn saturation() -> Self {
        Self::multi(&[
            0x6e6863, 0x8f8880, 0xd9564a, 0xd9b64a, 0x5cb073, 0x4f8fc0, 0x8e6ec4,
        ])
    }

    pub fn mixer_hue_band(band_idx: usize) -> Self {
        match band_idx {
            0 => Self::multi(&[0xd45ca8, 0xd9564a, 0xe08a4a]), // Red
            1 => Self::multi(&[0xd9564a, 0xe08a4a, 0xd9c24a]), // Orange
            2 => Self::multi(&[0xe08a4a, 0xd9c24a, 0x5cb073]), // Yellow
            3 => Self::multi(&[0xd9c24a, 0x5cb073, 0x4fb5b5]), // Green
            4 => Self::multi(&[0x5cb073, 0x4fb5b5, 0x4f8fc0]), // Aqua
            5 => Self::multi(&[0x4fb5b5, 0x4f8fc0, 0x9a6ad9]), // Blue
            6 => Self::multi(&[0x4f8fc0, 0x9a6ad9, 0xd45ca8]), // Purple
            _ => Self::multi(&[0x9a6ad9, 0xd45ca8, 0xd9564a]), // Magenta
        }
    }

    fn sample(&self, t: f32) -> Hsla {
        let t = t.clamp(0.0, 1.0);
        if self.stops.is_empty() {
            return Theme::text_dim();
        }
        if self.stops.len() == 1 || t <= self.stops[0].0 {
            return self.stops[0].1;
        }
        for pair in self.stops.windows(2) {
            let (t0, c0) = pair[0];
            let (t1, c1) = pair[1];
            if t <= t1 && t1 > t0 {
                let f = (t - t0) / (t1 - t0);
                let r0 = gpui::hsla_to_rgba(c0);
                let r1 = gpui::hsla_to_rgba(c1);
                let mixed = gpui::Rgba {
                    color: gpui::Rgba::new(
                        r0.color.red + (r1.color.red - r0.color.red) * f,
                        r0.color.green + (r1.color.green - r0.color.green) * f,
                        r0.color.blue + (r1.color.blue - r0.color.blue) * f,
                        1.0,
                    )
                    .color,
                    alpha: r0.alpha + (r1.alpha - r0.alpha) * f,
                };
                return gpui::rgb_to_hsla(mixed);
            }
        }
        self.stops.last().unwrap().1
    }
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
    pub disabled: bool,
}

fn snap_value(raw: f64, min: f64, max: f64, step: f64) -> f64 {
    let clamped = raw.clamp(min, max);
    if step <= 0.0 {
        return clamped;
    }
    let steps = ((clamped - min) / step).round();
    let v = (min + steps * step).clamp(min, max);
    if v.abs() < step * 0.01 { 0.0 } else { v }
}

fn format_slider_value(value: f64, precision: usize, suffix: &str) -> String {
    let clean = if value.abs() < 1e-9 { 0.0 } else { value };
    let sign = if clean > 0.0 { "+" } else { "" };
    if precision == 0 {
        format!("{sign}{}{suffix}", clean.round() as i64)
    } else {
        format!("{sign}{clean:.precision$}{suffix}")
    }
}

fn paint_track_and_thumb(
    bounds: Bounds<Pixels>,
    frac: f32,
    gradient: Option<&SliderTrackGradient>,
    thumb_color: Hsla,
    neutral_track: Hsla,
    window: &mut Window,
) {
    let w: f32 = bounds.size.width.into();
    let h: f32 = bounds.size.height.into();
    let track_h = 3.0f32;
    let track_y = bounds.origin.y + px((h - track_h) * 0.5);

    if let Some(grad) = gradient {
        let segs = 28usize;
        let seg_w = w / segs as f32;
        for i in 0..segs {
            let t = (i as f32 + 0.5) / segs as f32;
            let col = grad.sample(t);
            let x0 = bounds.origin.x + px(i as f32 * seg_w);
            window.paint_quad(
                gpui::PaintQuad::new(Bounds::new(
                    gpui::point(x0, track_y),
                    size(px(seg_w + 0.6), px(track_h)),
                ))
                .background(col),
            );
        }
    } else {
        window.paint_quad(
            gpui::PaintQuad::new(Bounds::new(
                gpui::point(bounds.origin.x, track_y),
                size(px(w), px(track_h)),
            ))
            .background(neutral_track)
            .corner_radii(gpui::Corners::all(px(1.5))),
        );
    }

    // 12x12 circular thumb with 1px toolbar border
    let thumb_d = 12.0f32;
    let cx = (frac * w).clamp(thumb_d * 0.5, (w - thumb_d * 0.5).max(thumb_d * 0.5));
    let thumb_bounds = Bounds::new(
        gpui::point(
            bounds.origin.x + px(cx - thumb_d * 0.5),
            bounds.origin.y + px((h - thumb_d) * 0.5),
        ),
        size(px(thumb_d), px(thumb_d)),
    );
    window.paint_quad(
        gpui::PaintQuad::new(thumb_bounds)
            .background(thumb_color)
            .corner_radii(gpui::Corners::all(px(thumb_d * 0.5)))
            .border_widths(gpui::Edges::all(px(1.0)))
            .border_color(Theme::toolbar()),
    );
}

/// Interactive Develop slider row matching `components/develop/SliderRow.tsx`:
/// - Grid: `92px | 1fr | 64px`, `gap(10px)`, `h(18px)`
/// - Hovering the label swaps to `"Reset"` (clicking resets to default)
/// - Multi-stop gradient tracks or uniform neutral `lr-text-dim` track
/// - Monospace tabular value readout with explicit `+` for positive values
pub fn develop_slider_row(
    props: DevelopSliderProps,
    on_change: impl Fn(f64, &mut Window, &mut App) + 'static,
    on_commit: impl Fn(f64, &mut Window, &mut App) + 'static,
) -> Div {
    let min = props.min;
    let max = props.max;
    let step = props.step;
    let reset_value = props.reset_value;
    let disabled = props.disabled;
    let span = (max - min).max(1e-9);
    let frac = ((props.value - min) / span).clamp(0.0, 1.0) as f32;
    let is_modified = (props.value - reset_value).abs() > (step * 0.25).max(1e-6);

    let on_change = Rc::new(on_change);
    let on_commit = Rc::new(on_commit);

    let track_bounds: Arc<Mutex<Option<Bounds<Pixels>>>> = Arc::new(Mutex::new(None));
    let dragging: Arc<Mutex<bool>> = Arc::new(Mutex::new(false));
    let last_val: Arc<Mutex<f64>> = Arc::new(Mutex::new(props.value));

    let bounds_paint = track_bounds.clone();
    let bounds_down = track_bounds.clone();
    let bounds_move = track_bounds.clone();

    let drag_down = dragging.clone();
    let drag_move = dragging.clone();
    let drag_up = dragging.clone();
    let drag_up_out = dragging.clone();

    let val_down = last_val.clone();
    let val_move = last_val.clone();
    let val_up = last_val.clone();
    let val_up_out = last_val.clone();

    let change_down = on_change.clone();
    let change_move = on_change.clone();
    let commit_up = on_commit.clone();
    let commit_up_out = on_commit.clone();
    let commit_reset = on_commit.clone();
    let commit_dbl = on_commit.clone();

    let value_text = format_slider_value(props.value, props.precision, props.suffix);
    let label_id = ElementId::Name(format!("{}-lbl", props.id).into());
    let track_id = ElementId::Name(format!("{}-trk", props.id).into());
    let val_id = ElementId::Name(format!("{}-val", props.id).into());
    let grad = props.gradient.clone();

    let track_canvas = canvas(
        move |bounds, _window, _cx| {
            if let Ok(mut b) = bounds_paint.lock() {
                *b = Some(bounds);
            }
            bounds
        },
        move |bounds, _, window, _cx| {
            paint_track_and_thumb(
                bounds,
                frac,
                grad.as_ref(),
                Theme::text(),
                Theme::text_dim(),
                window,
            );
        },
    )
    .size_full();

    let mut label_el = div()
        .id(label_id)
        .w(px(92.0))
        .flex_shrink_0()
        .text_size(px(11.0))
        .text_color(if is_modified {
            Theme::text()
        } else {
            Theme::text_muted()
        })
        .truncate();

    if !disabled {
        label_el = label_el
            .cursor_pointer()
            .hover(|s| s.text_color(Theme::accent()))
            .on_click(move |_, window, cx| {
                commit_reset(reset_value, window, cx);
            });
    }
    label_el = label_el.child(props.label);

    let mut track_el = div()
        .id(track_id)
        .flex_1()
        .h(px(18.0))
        .relative()
        .child(track_canvas);

    if !disabled {
        track_el = track_el
            .cursor(CursorStyle::ResizeLeftRight)
            .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                if ev.click_count >= 2 {
                    commit_dbl(reset_value, window, cx);
                    return;
                }
                if let Ok(b) = bounds_down.lock()
                    && let Some(bounds) = *b
                {
                    let w: f32 = bounds.size.width.into();
                    let rel: f32 = (ev.position.x - bounds.origin.x).into();
                    let t = (rel / w.max(1.0)).clamp(0.0, 1.0) as f64;
                    let v = snap_value(min + t * span, min, max, step);
                    if let Ok(mut d) = drag_down.lock() {
                        *d = true;
                    }
                    if let Ok(mut lv) = val_down.lock() {
                        *lv = v;
                    }
                    change_down(v, window, cx);
                }
            })
            .on_mouse_move(move |ev: &MouseMoveEvent, window, cx| {
                let is_dragging = drag_move.lock().map(|d| *d).unwrap_or(false);
                if !is_dragging {
                    return;
                }
                if !ev.dragging() {
                    if let Ok(mut d) = drag_move.lock() {
                        *d = false;
                    }
                    return;
                }
                if let Ok(b) = bounds_move.lock()
                    && let Some(bounds) = *b
                {
                    let w: f32 = bounds.size.width.into();
                    let rel: f32 = (ev.position.x - bounds.origin.x).into();
                    let t = (rel / w.max(1.0)).clamp(0.0, 1.0) as f64;
                    let v = snap_value(min + t * span, min, max, step);
                    let prev = val_move.lock().map(|lv| *lv).unwrap_or(f64::NAN);
                    if (v - prev).abs() > 1e-9 {
                        if let Ok(mut lv) = val_move.lock() {
                            *lv = v;
                        }
                        change_move(v, window, cx);
                    }
                }
            })
            .on_mouse_up(MouseButton::Left, move |_ev: &MouseUpEvent, window, cx| {
                let was_dragging = drag_up
                    .lock()
                    .map(|mut d| {
                        let prev = *d;
                        *d = false;
                        prev
                    })
                    .unwrap_or(false);
                if was_dragging {
                    let v = val_up.lock().map(|lv| *lv).unwrap_or(reset_value);
                    commit_up(v, window, cx);
                }
            })
            .on_mouse_up_out(MouseButton::Left, move |_ev: &MouseUpEvent, window, cx| {
                let was_dragging = drag_up_out
                    .lock()
                    .map(|mut d| {
                        let prev = *d;
                        *d = false;
                        prev
                    })
                    .unwrap_or(false);
                if was_dragging {
                    let v = val_up_out.lock().map(|lv| *lv).unwrap_or(reset_value);
                    commit_up_out(v, window, cx);
                }
            });
    }

    let mut row = div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(10.0))
        .py(px(2.0))
        .child(label_el)
        .child(track_el)
        .child(
            div()
                .id(val_id)
                .w(px(64.0))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .font_family(Theme::mono_font())
                .text_size(px(11.0))
                .text_color(if is_modified {
                    Theme::text()
                } else {
                    Theme::text_dim()
                })
                .child(value_text),
        );

    if disabled {
        row = row.opacity(0.4);
    }
    row
}

/// Compact `.thin-slider` matching `app/globals.css` (`3px` track `#3a3633`, `12×12` accent `#8fb8e0` thumb).
/// Used in LibraryToolbar Thumbnail Size, PreferencesDialog, and ExportDialog Quality.
pub fn thin_slider(
    id: impl Into<ElementId>,
    width_px: f32,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    disabled: bool,
    on_change: impl Fn(f64, &mut Window, &mut App) + 'static,
) -> Div {
    let span = (max - min).max(1e-9);
    let frac = ((value - min) / span).clamp(0.0, 1.0) as f32;
    let on_change = Rc::new(on_change);
    let track_bounds: Arc<Mutex<Option<Bounds<Pixels>>>> = Arc::new(Mutex::new(None));
    let dragging: Arc<Mutex<bool>> = Arc::new(Mutex::new(false));
    let last_val: Arc<Mutex<f64>> = Arc::new(Mutex::new(value));

    let bp = track_bounds.clone();
    let bd = track_bounds.clone();
    let bm = track_bounds.clone();
    let dd = dragging.clone();
    let dm = dragging.clone();
    let du = dragging.clone();
    let du2 = dragging.clone();
    let vd = last_val.clone();
    let vm = last_val.clone();
    let cd = on_change.clone();
    let cm = on_change.clone();

    let track_canvas = canvas(
        move |bounds, _, _| {
            if let Ok(mut b) = bp.lock() {
                *b = Some(bounds);
            }
            bounds
        },
        move |bounds, _, window, _| {
            paint_track_and_thumb(
                bounds,
                frac,
                None,
                Theme::accent(),
                Theme::border(),
                window,
            );
        },
    )
    .size_full();

    let mut inner = div()
        .id(id)
        .w(px(width_px))
        .h(px(18.0))
        .relative()
        .child(track_canvas);

    if !disabled {
        inner = inner
            .cursor(CursorStyle::ResizeLeftRight)
            .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                if let Ok(b) = bd.lock()
                    && let Some(bounds) = *b
                {
                    let w: f32 = bounds.size.width.into();
                    let rel: f32 = (ev.position.x - bounds.origin.x).into();
                    let t = (rel / w.max(1.0)).clamp(0.0, 1.0) as f64;
                    let v = snap_value(min + t * span, min, max, step);
                    if let Ok(mut d) = dd.lock() {
                        *d = true;
                    }
                    if let Ok(mut lv) = vd.lock() {
                        *lv = v;
                    }
                    cd(v, window, cx);
                }
            })
            .on_mouse_move(move |ev: &MouseMoveEvent, window, cx| {
                if !dm.lock().map(|d| *d).unwrap_or(false) {
                    return;
                }
                if !ev.dragging() {
                    if let Ok(mut d) = dm.lock() {
                        *d = false;
                    }
                    return;
                }
                if let Ok(b) = bm.lock()
                    && let Some(bounds) = *b
                {
                    let w: f32 = bounds.size.width.into();
                    let rel: f32 = (ev.position.x - bounds.origin.x).into();
                    let t = (rel / w.max(1.0)).clamp(0.0, 1.0) as f64;
                    let v = snap_value(min + t * span, min, max, step);
                    let prev = vm.lock().map(|lv| *lv).unwrap_or(f64::NAN);
                    if (v - prev).abs() > 1e-9 {
                        if let Ok(mut lv) = vm.lock() {
                            *lv = v;
                        }
                        cm(v, window, cx);
                    }
                }
            })
            .on_mouse_up(MouseButton::Left, move |_, _, _| {
                if let Ok(mut d) = du.lock() {
                    *d = false;
                }
            })
            .on_mouse_up_out(MouseButton::Left, move |_, _, _| {
                if let Ok(mut d) = du2.lock() {
                    *d = false;
                }
            });
    }

    let mut wrap = div().flex().items_center().flex_shrink_0().child(inner);
    if disabled {
        wrap = wrap.opacity(0.4);
    }
    wrap
}
