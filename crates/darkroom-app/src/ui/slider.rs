use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};

use gpui::{
    App, Bounds, DispatchPhase, Div, ElementId, Hsla, InteractiveElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Styled, Window, canvas,
    div, prelude::*, px, rgb, rgb_to_hsla, size,
};

#[derive(Default)]
struct SliderRegistry {
    bounds: HashMap<String, Bounds<Pixels>>,
    active_id: Option<String>,
    last_val: f64,
}

fn slider_registry() -> &'static Mutex<SliderRegistry> {
    static REG: OnceLock<Mutex<SliderRegistry>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(SliderRegistry::default()))
}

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

    let key = format!("dev-{}", props.id);
    let key_paint = key.clone();
    let key_down = key.clone();
    let key_move = key.clone();
    let key_up = key.clone();

    let change_down = on_change.clone();
    let change_move = on_change.clone();
    let commit_up = on_commit.clone();
    let commit_reset = on_commit.clone();
    let commit_dbl = on_commit.clone();

    let value_text = format_slider_value(props.value, props.precision, props.suffix);
    let label_id = ElementId::Name(format!("{}-lbl", props.id).into());
    let track_id = ElementId::Name(format!("{}-trk", props.id).into());
    let val_id = ElementId::Name(format!("{}-val", props.id).into());
    let grad = props.gradient.clone();

    let track_canvas = canvas(
        move |bounds, _window, _cx| {
            if let Ok(mut reg) = slider_registry().lock() {
                reg.bounds.insert(key_paint.clone(), bounds);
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
            if !disabled {
                let km = key_move.clone();
                let cm = change_move.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let next = {
                        let Ok(mut reg) = slider_registry().lock() else {
                            return;
                        };
                        if reg.active_id.as_deref() != Some(km.as_str()) {
                            return;
                        }
                        if !ev.dragging() {
                            reg.active_id = None;
                            return;
                        }
                        let Some(&b) = reg.bounds.get(&km) else {
                            return;
                        };
                        let w: f32 = b.size.width.into();
                        let rel: f32 = (ev.position.x - b.origin.x).into();
                        let t = (rel / w.max(1.0)).clamp(0.0, 1.0) as f64;
                        let v = snap_value(min + t * span, min, max, step);
                        if (v - reg.last_val).abs() > 1e-9 {
                            reg.last_val = v;
                            Some(v)
                        } else {
                            None
                        }
                    };
                    if let Some(v) = next {
                        cm(v, window, cx);
                    }
                });

                let ku = key_up.clone();
                let cu = commit_up.clone();
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
                        return;
                    }
                    let committed = {
                        let Ok(mut reg) = slider_registry().lock() else {
                            return;
                        };
                        if reg.active_id.as_deref() != Some(ku.as_str()) {
                            return;
                        }
                        reg.active_id = None;
                        Some(reg.last_val)
                    };
                    if let Some(v) = committed {
                        cu(v, window, cx);
                    }
                });
            }
        },
    )
    .size_full();

    let label_group: gpui::SharedString = format!("sld-lbl-{}", props.id).into();
    let mut label_el = div()
        .id(label_id)
        .group(label_group.clone())
        .w(px(92.0))
        .h(px(18.0))
        .flex_shrink_0()
        .relative()
        .text_size(px(11.0))
        .text_color(if is_modified {
            Theme::text()
        } else {
            Theme::text_muted()
        });

    if !disabled {
        label_el = label_el
            .on_click(move |_, window, cx| {
                commit_reset(reset_value, window, cx);
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .group_hover(label_group.clone(), |s| s.opacity(0.0))
                    .child(div().truncate().child(props.label)),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .opacity(0.0)
                    .text_color(Theme::text())
                    .group_hover(label_group, |s| s.opacity(1.0))
                    .child("Reset"),
            );
    } else {
        label_el = label_el
            .flex()
            .items_center()
            .truncate()
            .child(props.label);
    }

    let mut track_el = div()
        .id(track_id)
        .flex_1()
        .h(px(18.0))
        .relative()
        .child(track_canvas);

    if !disabled {
        track_el = track_el
            .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                if ev.click_count >= 2 {
                    if let Ok(mut reg) = slider_registry().lock() {
                        reg.active_id = None;
                    }
                    commit_dbl(reset_value, window, cx);
                    return;
                }
                let clicked = {
                    let Ok(mut reg) = slider_registry().lock() else {
                        return;
                    };
                    let Some(&b) = reg.bounds.get(&key_down) else {
                        return;
                    };
                    let w: f32 = b.size.width.into();
                    let rel: f32 = (ev.position.x - b.origin.x).into();
                    let t = (rel / w.max(1.0)).clamp(0.0, 1.0) as f64;
                    let v = snap_value(min + t * span, min, max, step);
                    reg.active_id = Some(key_down.clone());
                    reg.last_val = v;
                    Some(v)
                };
                if let Some(v) = clicked {
                    change_down(v, window, cx);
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
    let id_el: ElementId = id.into();
    let span = (max - min).max(1e-9);
    let frac = ((value - min) / span).clamp(0.0, 1.0) as f32;
    let on_change = Rc::new(on_change);
    let key = format!("thin-{id_el}");
    let key_paint = key.clone();
    let key_down = key.clone();
    let key_move = key.clone();
    let key_up = key.clone();

    let cd = on_change.clone();
    let cm = on_change.clone();

    let track_canvas = canvas(
        move |bounds, _, _| {
            if let Ok(mut reg) = slider_registry().lock() {
                reg.bounds.insert(key_paint.clone(), bounds);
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
            if !disabled {
                let km = key_move.clone();
                let cm = cm.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let next = {
                        let Ok(mut reg) = slider_registry().lock() else {
                            return;
                        };
                        if reg.active_id.as_deref() != Some(km.as_str()) {
                            return;
                        }
                        if !ev.dragging() {
                            reg.active_id = None;
                            return;
                        }
                        let Some(&b) = reg.bounds.get(&km) else {
                            return;
                        };
                        let w: f32 = b.size.width.into();
                        let rel: f32 = (ev.position.x - b.origin.x).into();
                        let t = (rel / w.max(1.0)).clamp(0.0, 1.0) as f64;
                        let v = snap_value(min + t * span, min, max, step);
                        if (v - reg.last_val).abs() > 1e-9 {
                            reg.last_val = v;
                            Some(v)
                        } else {
                            None
                        }
                    };
                    if let Some(v) = next {
                        cm(v, window, cx);
                    }
                });

                let ku = key_up.clone();
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, _| {
                    if phase != DispatchPhase::Bubble || ev.button != MouseButton::Left {
                        return;
                    }
                    if let Ok(mut reg) = slider_registry().lock()
                        && reg.active_id.as_deref() == Some(ku.as_str())
                    {
                        reg.active_id = None;
                    }
                });
            }
        },
    )
    .size_full();

    let mut inner = div()
        .id(id_el)
        .w(px(width_px))
        .h(px(18.0))
        .relative()
        .child(track_canvas);

    if !disabled {
        inner = inner
            .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let clicked = {
                    let Ok(mut reg) = slider_registry().lock() else {
                        return;
                    };
                    let Some(&b) = reg.bounds.get(&key_down) else {
                        return;
                    };
                    let w: f32 = b.size.width.into();
                    let rel: f32 = (ev.position.x - b.origin.x).into();
                    let t = (rel / w.max(1.0)).clamp(0.0, 1.0) as f64;
                    let v = snap_value(min + t * span, min, max, step);
                    reg.active_id = Some(key_down.clone());
                    reg.last_val = v;
                    Some(v)
                };
                if let Some(v) = clicked {
                    cd(v, window, cx);
                }
            });
    }

    let mut wrap = div().flex().items_center().flex_shrink_0().child(inner);
    if disabled {
        wrap = wrap.opacity(0.4);
    }
    wrap
}
