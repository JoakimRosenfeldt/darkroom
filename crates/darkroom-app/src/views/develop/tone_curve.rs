use std::sync::{Arc, Mutex};

use darkroom_engine::v3::curves::sample_curve;
use darkroom_engine::v3::document::CurvePoint;
use gpui::{
    Bounds, Context, Div, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder,
    Pixels, canvas, div, point, prelude::*, px,
};

use crate::state::app_state::{CurveChannel, DarkroomApp};
use crate::ui::theme::Theme;
use crate::ui::widgets::ghost_button;

const CURVE_PAD: f32 = 8.0;

fn channel_points(app: &DarkroomApp, ch: CurveChannel) -> &[CurvePoint] {
    match ch {
        CurveChannel::Rgb => &app.develop.doc.tone.curves.rgb,
        CurveChannel::Red => &app.develop.doc.tone.curves.red,
        CurveChannel::Green => &app.develop.doc.tone.curves.green,
        CurveChannel::Blue => &app.develop.doc.tone.curves.blue,
    }
}

fn channel_color(ch: CurveChannel) -> gpui::Hsla {
    match ch {
        CurveChannel::Rgb => Theme::curve_rgb(),
        CurveChannel::Red => Theme::curve_red(),
        CurveChannel::Green => Theme::curve_green(),
        CurveChannel::Blue => Theme::curve_blue(),
    }
}

pub fn render_tone_curve_editor(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let ch = app.develop.curve_channel;
    let pts = channel_points(app, ch).to_vec();
    let stroke_color = channel_color(ch);
    let selected_pt = app
        .develop
        .selected_curve_point
        .filter(|&i| i < pts.len());
    let selected_coords = selected_pt.map(|i| {
        let p = &pts[i];
        ((p.x * 255.0).round() as i32, (p.y * 255.0).round() as i32)
    });
    let can_delete_selected =
        selected_pt.is_some_and(|i| i > 0 && i + 1 < pts.len());

    let bounds_cell: Arc<Mutex<Option<Bounds<Pixels>>>> = Arc::new(Mutex::new(None));
    let active_idx: Arc<Mutex<Option<usize>>> = Arc::new(Mutex::new(None));

    let b_paint = bounds_cell.clone();
    let b_down = bounds_cell.clone();
    let b_move = bounds_cell.clone();
    let b_up = bounds_cell.clone();
    let idx_down = active_idx.clone();
    let idx_move = active_idx.clone();
    let idx_up = active_idx.clone();
    let pts_paint = pts.clone();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.0))
        // Channel tabs with channel-colored active labels + Delete / Reset
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .gap(px(3.0))
                        .children(
                            [
                                (CurveChannel::Rgb, "RGB"),
                                (CurveChannel::Red, "R"),
                                (CurveChannel::Green, "G"),
                                (CurveChannel::Blue, "B"),
                            ]
                            .into_iter()
                            .map(|(c, lbl)| {
                                let active = ch == c;
                                div()
                                    .id(gpui::ElementId::Name(format!("curve-ch-{lbl}").into()))
                                    .px(px(7.0))
                                    .py(px(3.0))
                                    .rounded(px(5.0))
                                    .bg(if active {
                                        Theme::selection()
                                    } else {
                                        Theme::panel()
                                    })
                                    .hover(|s| s.bg(Theme::panel_hover()))
                                    .text_size(px(11.0))
                                    .font_weight(if active {
                                        gpui::FontWeight::SEMIBOLD
                                    } else {
                                        gpui::FontWeight::NORMAL
                                    })
                                    .text_color(if active {
                                        channel_color(c)
                                    } else {
                                        Theme::text_muted()
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.develop.curve_channel = c;
                                        this.develop.selected_curve_point = None;
                                        cx.notify();
                                    }))
                                    .child(lbl)
                            }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(4.0))
                        .when(can_delete_selected, |el| {
                            let del_i = selected_pt.unwrap_or(0);
                            el.child(
                                ghost_button("curve-del-pt", "Delete", false)
                                    .text_color(Theme::red_text())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.develop.selected_curve_point = None;
                                        this.update_develop_doc(
                                            true,
                                            |doc| {
                                                let list = match ch {
                                                    CurveChannel::Rgb => &mut doc.tone.curves.rgb,
                                                    CurveChannel::Red => &mut doc.tone.curves.red,
                                                    CurveChannel::Green => &mut doc.tone.curves.green,
                                                    CurveChannel::Blue => &mut doc.tone.curves.blue,
                                                };
                                                if del_i > 0 && del_i + 1 < list.len() {
                                                    list.remove(del_i);
                                                }
                                            },
                                            cx,
                                        );
                                    })),
                            )
                        })
                        .child(
                            ghost_button("curve-reset-ch", "Reset", false).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.develop.selected_curve_point = None;
                                    this.update_develop_doc(
                                        true,
                                        |doc| {
                                            let linear = vec![
                                                CurvePoint { x: 0.0, y: 0.0 },
                                                CurvePoint { x: 1.0, y: 1.0 },
                                            ];
                                            match ch {
                                                CurveChannel::Rgb => doc.tone.curves.rgb = linear,
                                                CurveChannel::Red => doc.tone.curves.red = linear,
                                                CurveChannel::Green => doc.tone.curves.green = linear,
                                                CurveChannel::Blue => doc.tone.curves.blue = linear,
                                            }
                                        },
                                        cx,
                                    );
                                },
                            )),
                        ),
                ),
        )
        // Square-proportioned interactive GPU-painted curve canvas with 8px inset
        .child(
            div()
                .id("tone-curve-canvas")
                .w_full()
                .h(px(236.0))
                .rounded(px(6.0))
                .bg(Theme::bg())
                .border_1()
                .border_color(Theme::border_subtle())
                .relative()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _window, cx| {
                        let Some(bounds) = *b_down.lock().unwrap() else {
                            return;
                        };
                        let (nx, ny) = point_in_curve(ev.position, bounds);
                        let pts = channel_points(this, ch);
                        let hit = pts.iter().enumerate().find(|(_, p)| {
                            (p.x - nx).hypot(p.y - ny) < 0.06
                        });
                        if let Some((i, _)) = hit {
                            if ev.click_count >= 2 && i > 0 && i + 1 < pts.len() {
                                this.develop.selected_curve_point = None;
                                this.update_develop_doc(
                                    true,
                                    |doc| {
                                        let list = match ch {
                                            CurveChannel::Rgb => &mut doc.tone.curves.rgb,
                                            CurveChannel::Red => &mut doc.tone.curves.red,
                                            CurveChannel::Green => &mut doc.tone.curves.green,
                                            CurveChannel::Blue => &mut doc.tone.curves.blue,
                                        };
                                        if i > 0 && i + 1 < list.len() {
                                            list.remove(i);
                                        }
                                    },
                                    cx,
                                );
                                *idx_down.lock().unwrap() = None;
                                return;
                            }
                            this.develop.selected_curve_point = Some(i);
                            *idx_down.lock().unwrap() = Some(i);
                            cx.notify();
                        } else if pts.len() < 16 {
                            let mut insert_at = pts.len();
                            for (i, p) in pts.iter().enumerate() {
                                if nx < p.x {
                                    insert_at = i;
                                    break;
                                }
                            }
                            let new_pt = CurvePoint { x: nx, y: ny };
                            this.develop.selected_curve_point = Some(insert_at);
                            this.update_develop_doc(
                                false,
                                |doc| {
                                    let list = match ch {
                                        CurveChannel::Rgb => &mut doc.tone.curves.rgb,
                                        CurveChannel::Red => &mut doc.tone.curves.red,
                                        CurveChannel::Green => &mut doc.tone.curves.green,
                                        CurveChannel::Blue => &mut doc.tone.curves.blue,
                                    };
                                    list.insert(insert_at, new_pt);
                                },
                                cx,
                            );
                            *idx_down.lock().unwrap() = Some(insert_at);
                        }
                    }),
                )
                .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _window, cx| {
                    let Some(idx) = *idx_move.lock().unwrap() else {
                        return;
                    };
                    if !ev.dragging() {
                        *idx_move.lock().unwrap() = None;
                        return;
                    }
                    let Some(bounds) = *b_move.lock().unwrap() else {
                        return;
                    };
                    let (nx, ny) = point_in_curve(ev.position, bounds);
                    this.update_develop_doc(
                        false,
                        |doc| {
                            let list = match ch {
                                CurveChannel::Rgb => &mut doc.tone.curves.rgb,
                                CurveChannel::Red => &mut doc.tone.curves.red,
                                CurveChannel::Green => &mut doc.tone.curves.green,
                                CurveChannel::Blue => &mut doc.tone.curves.blue,
                            };
                            if idx < list.len() {
                                let last = list.len() - 1;
                                if idx == 0 {
                                    list[0].x = 0.0;
                                    list[0].y = ny;
                                } else if idx == last {
                                    list[last].x = 1.0;
                                    list[last].y = ny;
                                } else {
                                    let min_x = list[idx - 1].x + 0.02;
                                    let max_x = list[idx + 1].x - 0.02;
                                    list[idx].x = nx.clamp(min_x, max_x);
                                    list[idx].y = ny;
                                }
                            }
                        },
                        cx,
                    );
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseUpEvent, _window, cx| {
                        let Some(idx) = idx_up.lock().unwrap().take() else {
                            return;
                        };
                        let Some(bounds) = *b_up.lock().unwrap() else {
                            return;
                        };
                        let (nx, ny) = point_in_curve(ev.position, bounds);
                        this.update_develop_doc(
                            true,
                            |doc| {
                                let list = match ch {
                                    CurveChannel::Rgb => &mut doc.tone.curves.rgb,
                                    CurveChannel::Red => &mut doc.tone.curves.red,
                                    CurveChannel::Green => &mut doc.tone.curves.green,
                                    CurveChannel::Blue => &mut doc.tone.curves.blue,
                                };
                                if idx < list.len() {
                                    let last = list.len() - 1;
                                    if idx == 0 {
                                        list[0].x = 0.0;
                                        list[0].y = ny;
                                    } else if idx == last {
                                        list[last].x = 1.0;
                                        list[last].y = ny;
                                    } else {
                                        let min_x = list[idx - 1].x + 0.02;
                                        let max_x = list[idx + 1].x - 0.02;
                                        list[idx].x = nx.clamp(min_x, max_x);
                                        list[idx].y = ny;
                                    }
                                }
                            },
                            cx,
                        );
                    }),
                )
                .child(
                    canvas(
                        move |bounds, _window, _cx| {
                            *b_paint.lock().unwrap() = Some(bounds);
                        },
                        move |bounds, _, window, _cx| {
                            let ox: f32 = f32::from(bounds.origin.x) + CURVE_PAD;
                            let oy: f32 = f32::from(bounds.origin.y) + CURVE_PAD;
                            let w: f32 = (f32::from(bounds.size.width) - CURVE_PAD * 2.0).max(16.0);
                            let h: f32 = (f32::from(bounds.size.height) - CURVE_PAD * 2.0).max(16.0);

                            // Subtle 4x4 grid + diagonal identity reference
                            let mut grid = PathBuilder::stroke(px(1.0));
                            for i in 1..4 {
                                let t = i as f32 / 4.0;
                                grid.move_to(point(px(ox + w * t), px(oy)));
                                grid.line_to(point(px(ox + w * t), px(oy + h)));
                                grid.move_to(point(px(ox), px(oy + h * t)));
                                grid.line_to(point(px(ox + w), px(oy + h * t)));
                            }
                            grid.move_to(point(px(ox), px(oy + h)));
                            grid.line_to(point(px(ox + w), px(oy)));
                            if let Ok(path) = grid.build() {
                                window.paint_path(path, Theme::border_subtle());
                            }

                            // Smooth sampled monotone spline
                            let mut curve = PathBuilder::stroke(px(2.0));
                            let steps = 96usize;
                            for s in 0..=steps {
                                let x_norm = s as f64 / steps as f64;
                                let y_norm = sample_curve(&pts_paint, x_norm);
                                let sx = ox + (x_norm as f32) * w;
                                let sy = oy + (1.0 - y_norm as f32) * h;
                                if s == 0 {
                                    curve.move_to(point(px(sx), px(sy)));
                                } else {
                                    curve.line_to(point(px(sx), px(sy)));
                                }
                            }
                            if let Ok(path) = curve.build() {
                                window.paint_path(path, stroke_color);
                            }

                            // Hollow circular control points with selected ring
                            for (i, pt) in pts_paint.iter().enumerate() {
                                let cx_p = ox + (pt.x as f32) * w;
                                let cy_p = oy + (1.0 - pt.y as f32) * h;
                                let is_sel = selected_pt == Some(i);
                                let r = if is_sel { 5.5 } else { 4.2 };
                                let quad_bounds = Bounds::new(
                                    point(px(cx_p - r), px(cy_p - r)),
                                    gpui::size(px(r * 2.0), px(r * 2.0)),
                                );
                                window.paint_quad(
                                    gpui::PaintQuad::new(quad_bounds)
                                        .background(Theme::bg())
                                        .corner_radii(gpui::Corners::all(px(r)))
                                        .border_widths(gpui::Edges::all(px(if is_sel { 2.0 } else { 1.5 })))
                                        .border_color(if is_sel {
                                            Theme::accent()
                                        } else {
                                            stroke_color
                                        }),
                                );
                            }
                        },
                    )
                    .size_full(),
                )
                // Bottom-right In/Out monospace readout
                .when_some(selected_coords, |el, (in_v, out_v)| {
                    el.child(
                        div()
                            .absolute()
                            .right(px(8.0))
                            .bottom(px(6.0))
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(4.0))
                            .bg(Theme::badge_scrim())
                            .text_size(px(10.0))
                            .font_family(Theme::mono_font())
                            .text_color(Theme::text_muted())
                            .child(format!("In {in_v} · Out {out_v}")),
                    )
                }),
        )
        .child(
            div()
                .text_size(px(10.0))
                .text_color(Theme::text_faint())
                .child("Click to add · Drag to adjust · Double-click interior point to remove"),
        )
}

fn point_in_curve(pos: gpui::Point<Pixels>, bounds: Bounds<Pixels>) -> (f64, f64) {
    let ox: f32 = f32::from(bounds.origin.x) + CURVE_PAD;
    let oy: f32 = f32::from(bounds.origin.y) + CURVE_PAD;
    let w: f32 = (f32::from(bounds.size.width) - CURVE_PAD * 2.0).max(16.0);
    let h: f32 = (f32::from(bounds.size.height) - CURVE_PAD * 2.0).max(16.0);
    let px_x: f32 = pos.x.into();
    let px_y: f32 = pos.y.into();
    let nx = ((px_x - ox) / w).clamp(0.0, 1.0) as f64;
    let ny = (1.0 - (px_y - oy) / h).clamp(0.0, 1.0) as f64;
    (nx, ny)
}
