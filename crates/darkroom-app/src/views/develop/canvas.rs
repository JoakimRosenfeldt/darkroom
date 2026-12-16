use std::sync::{Arc, Mutex};

use darkroom_engine::image_pipeline::DETAIL_TILE_EDGE;
use darkroom_engine::v3::document::{
    BrushAutoMask, BrushStroke, CleanupComponent, CleanupEllipse, LocalAdjustmentValues,
    LocalMaskV3, MaskExpression, MaskSource, Point2, PointColorAdjustment, RepairSource,
};
use darkroom_engine::v3::{
    CanonicalGeometry, cropped_output_dimensions, propose_neutral_white_balance,
};
use gpui::{
    Bounds, Context, Corners, Div, MouseButton, MouseDownEvent, MouseMoveEvent, PathBuilder,
    Pixels, Point, ScrollDelta, ScrollWheelEvent, Stateful, canvas, div, point, prelude::*, px,
    size,
};

use crate::state::app_state::{CanvasTool, DarkroomApp, DevelopPanelMode};
use crate::ui::theme::Theme;
use crate::ui::widgets::ghost_button;

fn compute_image_rect(
    viewport: Bounds<Pixels>,
    img_w: f32,
    img_h: f32,
    zoom: f32,
    pan: (f32, f32),
) -> Bounds<Pixels> {
    let vw: f32 = viewport.size.width.into();
    let vh: f32 = viewport.size.height.into();
    let vx: f32 = viewport.origin.x.into();
    let vy: f32 = viewport.origin.y.into();
    let aspect = (img_w / img_h.max(1.0)).max(0.05);
    let pad = 24.0f32;
    let avail_w = (vw - pad * 2.0).max(32.0);
    let avail_h = (vh - pad * 2.0).max(32.0);
    let (fit_w, fit_h) = if avail_w / avail_h > aspect {
        (avail_h * aspect, avail_h)
    } else {
        (avail_w, avail_w / aspect)
    };
    let draw_w = fit_w * zoom;
    let draw_h = fit_h * zoom;
    let cx = vx + vw * 0.5 + pan.0 * draw_w;
    let cy = vy + vh * 0.5 + pan.1 * draw_h;
    Bounds::new(
        point(px(cx - draw_w * 0.5), px(cy - draw_h * 0.5)),
        size(px(draw_w), px(draw_h)),
    )
}

pub fn render_develop_canvas(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Stateful<Div> {
    let preview = app.develop.preview_image.clone();
    let detail_tiles = app.develop.detail_tiles.clone();
    let zoom = app.develop.zoom;
    let pan = app.develop.pan;
    let show_before = app.develop.show_before;
    let panel_mode = app.develop.panel_mode;
    let canvas_tool = app.develop.canvas_tool;
    let mask_overlay = app.develop.mask_overlay_visible;
    let crop = app.develop.doc.geometry.crop.clone();
    let doc_clone = app.develop.doc.clone();
    let full_dims = app.develop.full_source.as_ref().map(|s| {
        let g = CanonicalGeometry::from_doc(
            s.width,
            s.height,
            s.exif_orientation,
            doc_clone.optics.manual_distortion,
            &doc_clone.geometry,
        );
        cropped_output_dimensions(&g)
    });
    let img_dims = preview
        .as_ref()
        .map(|ri| {
            let sz = ri.size(0);
            (sz.width.0 as f32, sz.height.0 as f32)
        })
        .unwrap_or((1600.0, 1067.0));

    let vp_bounds: Arc<Mutex<Option<Bounds<Pixels>>>> = Arc::new(Mutex::new(None));
    let drag_start: Arc<Mutex<Option<(Point<Pixels>, (f32, f32))>>> = Arc::new(Mutex::new(None));

    let vp_paint = vp_bounds.clone();
    let vp_down = vp_bounds.clone();
    let vp_move = vp_bounds.clone();
    let ds_down = drag_start.clone();
    let ds_move = drag_start.clone();
    let ds_up = drag_start.clone();

    let perf_label = if app.develop.last_render_ms > 0.0 {
        format!(
            "{} {:.1} ms",
            if app.develop.last_used_gpu { "GPU" } else { "CPU" },
            app.develop.last_render_ms
        )
    } else {
        String::new()
    };

    div()
        .id("develop-canvas-viewport")
        .flex_1()
        .min_h_0()
        .w_full()
        .bg(Theme::bg())
        .relative()
        .overflow_hidden()
        .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, _window, cx| {
            let dy: f32 = match ev.delta {
                ScrollDelta::Pixels(p) => p.y.into(),
                ScrollDelta::Lines(l) => l.y * 24.0,
            };
            let factor = if dy < 0.0 { 1.12 } else { 1.0 / 1.12 };
            this.develop.zoom = (this.develop.zoom * factor).clamp(1.0, 8.0);
            if this.develop.zoom <= 1.01 {
                this.develop.zoom = 1.0;
                this.develop.pan = (0.0, 0.0);
            } else {
                this.schedule_detail_tiles(cx);
            }
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _window, cx| {
                let Some(vp) = *vp_down.lock().unwrap() else {
                    return;
                };
                let rect = compute_image_rect(
                    vp,
                    img_dims.0,
                    img_dims.1,
                    this.develop.zoom,
                    this.develop.pan,
                );
                let rx: f32 = rect.origin.x.into();
                let ry: f32 = rect.origin.y.into();
                let rw: f32 = rect.size.width.into();
                let rh: f32 = rect.size.height.into();
                let px_x: f32 = ev.position.x.into();
                let px_y: f32 = ev.position.y.into();
                let nx = ((px_x - rx) / rw.max(1.0)).clamp(0.0, 1.0) as f64;
                let ny = ((px_y - ry) / rh.max(1.0)).clamp(0.0, 1.0) as f64;

                match this.develop.canvas_tool {
                    CanvasTool::WhiteBalance => {
                        sample_wb_at(this, nx, ny, cx);
                        this.develop.canvas_tool = CanvasTool::None;
                        cx.notify();
                        return;
                    }
                    CanvasTool::PointColor => {
                        sample_point_color_at(this, nx, ny, cx);
                        this.develop.canvas_tool = CanvasTool::None;
                        cx.notify();
                        return;
                    }
                    CanvasTool::MaskBrush => {
                        add_brush_dab(this, nx, 1.0 - ny, cx);
                        return;
                    }
                    CanvasTool::MaskLinear => {
                        add_linear_gradient_mask(this, nx, 1.0 - ny, cx);
                        this.develop.canvas_tool = CanvasTool::None;
                        return;
                    }
                    CanvasTool::MaskRadial => {
                        add_radial_gradient_mask(this, nx, 1.0 - ny, cx);
                        this.develop.canvas_tool = CanvasTool::None;
                        return;
                    }
                    CanvasTool::CleanupTarget | CanvasTool::CleanupSource => {
                        place_cleanup_point(this, nx, 1.0 - ny, cx);
                        this.develop.canvas_tool = CanvasTool::None;
                        return;
                    }
                    CanvasTool::None => {}
                }

                if ev.click_count >= 2 {
                    if this.develop.zoom <= 1.05 {
                        this.develop.zoom = 2.5;
                        this.develop.pan = ((0.5 - nx as f32) * 0.8, (0.5 - ny as f32) * 0.8);
                        this.schedule_detail_tiles(cx);
                    } else {
                        this.develop.zoom = 1.0;
                        this.develop.pan = (0.0, 0.0);
                    }
                    cx.notify();
                    return;
                }
                *ds_down.lock().unwrap() = Some((ev.position, this.develop.pan));
            }),
        )
        .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _window, cx| {
            let Some((start, orig_pan)) = *ds_move.lock().unwrap() else {
                return;
            };
            if !ev.dragging() || this.develop.zoom <= 1.02 {
                return;
            }
            let Some(vp) = *vp_move.lock().unwrap() else {
                return;
            };
            let rect = compute_image_rect(
                vp,
                img_dims.0,
                img_dims.1,
                this.develop.zoom,
                orig_pan,
            );
            let rw: f32 = rect.size.width.into();
            let rh: f32 = rect.size.height.into();
            let dx: f32 = (ev.position.x - start.x).into();
            let dy: f32 = (ev.position.y - start.y).into();
            this.develop.pan = (
                (orig_pan.0 + dx / rw.max(1.0)).clamp(-0.48, 0.48),
                (orig_pan.1 + dy / rh.max(1.0)).clamp(-0.48, 0.48),
            );
            this.schedule_detail_tiles(cx);
            cx.notify();
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |_, _, _, _| {
                *ds_up.lock().unwrap() = None;
            }),
        )
        // GPU Image + 1:1 Detail Tiles + Interactive Overlay Canvas
        .child(
            canvas(
                move |bounds, _window, _cx| {
                    *vp_paint.lock().unwrap() = Some(bounds);
                },
                move |bounds, _, window, _cx| {
                    let rect = compute_image_rect(bounds, img_dims.0, img_dims.1, zoom, pan);
                    if let Some(ri) = &preview {
                        let _ = window.paint_image(
                            bounds,
                            rect,
                            Corners::default(),
                            0.0,
                            ri.clone(),
                            0,
                            false,
                        );
                    }
                    // Paint sharp 1:1 full-resolution detail tiles over the preview when zoomed!
                    if zoom > 1.05
                        && let Some((fw, fh)) = full_dims
                    {
                        let rx: f32 = rect.origin.x.into();
                        let ry: f32 = rect.origin.y.into();
                        let rw: f32 = rect.size.width.into();
                        let rh: f32 = rect.size.height.into();
                        for (&(tx, ty), tile_img) in &detail_tiles {
                            let sx = (tx * DETAIL_TILE_EDGE) as f32 / fw as f32;
                            let sy = (ty * DETAIL_TILE_EDGE) as f32 / fh as f32;
                            let tile_sz = tile_img.size(0);
                            let sw = tile_sz.width.0 as f32 / fw as f32;
                            let sh = tile_sz.height.0 as f32 / fh as f32;
                            let tile_rect = Bounds::new(
                                point(px(rx + sx * rw), px(ry + sy * rh)),
                                size(px(sw * rw), px(sh * rh)),
                            );
                            let _ = window.paint_image(
                                bounds,
                                tile_rect,
                                Corners::default(),
                                0.0,
                                tile_img.clone(),
                                0,
                                false,
                            );
                        }
                    }

                    // Crop overlay (rule-of-thirds + frame) when in Crop mode
                    if panel_mode == DevelopPanelMode::Crop {
                        let rx: f32 = rect.origin.x.into();
                        let ry: f32 = rect.origin.y.into();
                        let rw: f32 = rect.size.width.into();
                        let rh: f32 = rect.size.height.into();
                        let cx0 = rx + (crop.x as f32) * rw;
                        let cy0 = ry + (crop.y as f32) * rh;
                        let cw = (crop.width as f32) * rw;
                        let ch = (crop.height as f32) * rh;
                        let mut grid = PathBuilder::stroke(px(1.5));
                        grid.move_to(point(px(cx0), px(cy0)));
                        grid.line_to(point(px(cx0 + cw), px(cy0)));
                        grid.line_to(point(px(cx0 + cw), px(cy0 + ch)));
                        grid.line_to(point(px(cx0), px(cy0 + ch)));
                        grid.line_to(point(px(cx0), px(cy0)));
                        for i in 1..3 {
                            let t = i as f32 / 3.0;
                            grid.move_to(point(px(cx0 + cw * t), px(cy0)));
                            grid.line_to(point(px(cx0 + cw * t), px(cy0 + ch)));
                            grid.move_to(point(px(cx0), px(cy0 + ch * t)));
                            grid.line_to(point(px(cx0 + cw), px(cy0 + ch * t)));
                        }
                        if let Ok(path) = grid.build() {
                            window.paint_path(path, Theme::accent());
                        }
                    }

                    // Mask overlay indicator when in Masking mode
                    if panel_mode == DevelopPanelMode::Masking && mask_overlay {
                        let rx: f32 = rect.origin.x.into();
                        let ry: f32 = rect.origin.y.into();
                        let rw: f32 = rect.size.width.into();
                        let rh: f32 = rect.size.height.into();
                        for mask in &doc_clone.local.masks {
                            if !mask.enabled {
                                continue;
                            }
                            paint_mask_overlay_node(&mask.expression, rx, ry, rw, rh, window);
                        }
                    }

                    // Cleanup target/source ellipse indicators
                    if panel_mode == DevelopPanelMode::Cleanup {
                        let rx: f32 = rect.origin.x.into();
                        let ry: f32 = rect.origin.y.into();
                        let rw: f32 = rect.size.width.into();
                        let rh: f32 = rect.size.height.into();
                        for comp in &doc_clone.cleanup.components {
                            if !comp.enabled() {
                                continue;
                            }
                            if let CleanupComponent::Repair { target, .. } = comp {
                                paint_ellipse_outline(target, rx, ry, rw, rh, Theme::danger(), window);
                            }
                        }
                    }
                },
            )
            .size_full(),
        )
        // Loading / Error overlay
        .when_some(app.develop.loading_message.clone(), |el, msg| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(Theme::text_muted())
                    .child(msg),
            )
        })
        .when_some(app.develop.error_message.clone(), |el, err| {
            el.child(
                div()
                    .absolute()
                    .bottom(px(14.0))
                    .left(px(14.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(Theme::reject_bg())
                    .text_size(px(11.5))
                    .text_color(Theme::danger())
                    .child(err),
            )
        })
        // Floating top-right Zoom / Before / Perf pill
        .child(
            div()
                .absolute()
                .top(px(12.0))
                .right(px(12.0))
                .px(px(6.0))
                .py(px(4.0))
                .rounded(px(8.0))
                .bg(gpui::rgba(0x191614e6))
                .border_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .gap(px(4.0))
                .when(!perf_label.is_empty(), |el| {
                    el.child(
                        div()
                            .px(px(6.0))
                            .text_size(px(10.5))
                            .text_color(Theme::text_faint())
                            .child(perf_label),
                    )
                })
                .child(
                    ghost_button("zoom-out-btn", "−", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.develop.zoom = (this.develop.zoom / 1.25).max(1.0);
                            if this.develop.zoom <= 1.01 {
                                this.develop.zoom = 1.0;
                                this.develop.pan = (0.0, 0.0);
                            }
                            cx.notify();
                        },
                    )),
                )
                .child(
                    ghost_button("zoom-fit-btn", "Fit", zoom <= 1.02).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.develop.zoom = 1.0;
                            this.develop.pan = (0.0, 0.0);
                            cx.notify();
                        },
                    )),
                )
                .child(
                    div()
                        .px(px(4.0))
                        .text_size(px(11.0))
                        .text_color(Theme::text_muted())
                        .child(format!("{:.0}%", zoom * 100.0)),
                )
                .child(
                    ghost_button("zoom-in-btn", "+", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.develop.zoom = (this.develop.zoom * 1.25).min(8.0);
                            this.schedule_detail_tiles(cx);
                            cx.notify();
                        },
                    )),
                )
                .child(
                    ghost_button("zoom-100-btn", "100%", zoom > 1.8).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.develop.zoom = 2.5;
                            this.schedule_detail_tiles(cx);
                            cx.notify();
                        },
                    )),
                )
                .child(
                    ghost_button("before-btn", "Before · \\", show_before).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.develop.show_before = !this.develop.show_before;
                            this.develop.detail_tiles.clear();
                            this.schedule_develop_render(false, cx);
                            cx.notify();
                        },
                    )),
                ),
        )
        // Active tool hint banner
        .when(canvas_tool != CanvasTool::None, |el| {
            let hint = match canvas_tool {
                CanvasTool::WhiteBalance => "Click a neutral gray area on the photo to sample White Balance (Esc to cancel)",
                CanvasTool::PointColor => "Click a color on the photo to create a Point Color sample (Esc to cancel)",
                CanvasTool::MaskBrush => "Click on the photo to paint brush mask strokes (Esc to finish)",
                CanvasTool::MaskLinear => "Click on the photo to place a Linear Gradient mask (Esc to cancel)",
                CanvasTool::MaskRadial => "Click on the photo to place a Radial Gradient mask (Esc to cancel)",
                CanvasTool::CleanupTarget => "Click on the photo to place Cleanup target area (Esc to cancel)",
                CanvasTool::CleanupSource => "Click on the photo to place Cleanup sample source (Esc to cancel)",
                CanvasTool::None => "",
            };
            el.child(
                div()
                    .absolute()
                    .top(px(12.0))
                    .left(px(12.0))
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(Theme::selection())
                    .border_1()
                    .border_color(Theme::accent())
                    .text_size(px(11.0))
                    .text_color(Theme::accent())
                    .child(hint),
            )
        })
}

fn paint_ellipse_outline(
    e: &CleanupEllipse,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
    color: gpui::Hsla,
    window: &mut gpui::Window,
) {
    let mut pb = PathBuilder::stroke(px(1.5));
    let steps = 28;
    for i in 0..=steps {
        let a = (i as f64 / steps as f64) * std::f64::consts::TAU;
        let x = rx + ((e.center.x + a.cos() * e.radius_x) as f32) * rw;
        let y = ry + ((1.0 - (e.center.y + a.sin() * e.radius_y)) as f32) * rh;
        if i == 0 {
            pb.move_to(point(px(x), px(y)));
        } else {
            pb.line_to(point(px(x), px(y)));
        }
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}

fn paint_mask_overlay_node(
    expr: &MaskExpression,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
    window: &mut gpui::Window,
) {
    match expr {
        MaskExpression::Source { enabled: true, source, .. } => match source {
            MaskSource::LinearGradient { start, end } => {
                let mut pb = PathBuilder::stroke(px(2.0));
                pb.move_to(point(
                    px(rx + start.x as f32 * rw),
                    px(ry + (1.0 - start.y as f32) * rh),
                ));
                pb.line_to(point(
                    px(rx + end.x as f32 * rw),
                    px(ry + (1.0 - end.y as f32) * rh),
                ));
                if let Ok(path) = pb.build() {
                    window.paint_path(path, Theme::mask_cyan());
                }
            }
            MaskSource::RadialGradient {
                center,
                radius_x,
                radius_y,
                ..
            } => {
                let e = CleanupEllipse {
                    center: *center,
                    radius_x: *radius_x,
                    radius_y: *radius_y,
                    rotation_degrees: 0.0,
                };
                paint_ellipse_outline(&e, rx, ry, rw, rh, Theme::mask_cyan(), window);
            }
            MaskSource::Brush { strokes, .. } => {
                for st in strokes {
                    if st.points.is_empty() {
                        continue;
                    }
                    let mut pb = PathBuilder::stroke(px((st.size as f32 * rw.max(rh) * 0.5).max(4.0)));
                    for (i, pt) in st.points.iter().enumerate() {
                        let x = rx + pt.x as f32 * rw;
                        let y = ry + (1.0 - pt.y as f32) * rh;
                        if i == 0 {
                            pb.move_to(point(px(x), px(y)));
                        } else {
                            pb.line_to(point(px(x), px(y)));
                        }
                    }
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, Theme::mask_cyan());
                    }
                }
            }
            _ => {}
        },
        MaskExpression::Combine { left, right, .. } => {
            paint_mask_overlay_node(left, rx, ry, rw, rh, window);
            paint_mask_overlay_node(right, rx, ry, rw, rh, window);
        }
        MaskExpression::Invert { child, .. } => {
            paint_mask_overlay_node(child, rx, ry, rw, rh, window);
        }
        _ => {}
    }
}

fn sample_wb_at(app: &mut DarkroomApp, nx: f64, ny: f64, cx: &mut Context<DarkroomApp>) {
    let Some(preview) = &app.develop.preview_image else {
        return;
    };
    let sz = preview.size(0);
    let w = sz.width.0 as usize;
    let h = sz.height.0 as usize;
    let Some(tone) = &app.develop.tone_input_rgba32f else {
        return;
    };
    if tone.len() < w * h * 4 {
        return;
    }
    let cx_p = (nx * (w.saturating_sub(1)) as f64) as usize;
    let cy_p = ((1.0 - ny) * (h.saturating_sub(1)) as f64) as usize;
    let mut samples = Vec::new();
    for dy in -2isize..=2 {
        for dx in -2isize..=2 {
            let x = (cx_p as isize + dx).clamp(0, w as isize - 1) as usize;
            let y = (cy_p as isize + dy).clamp(0, h as isize - 1) as usize;
            let off = (y * w + x) * 4;
            samples.push([tone[off] as f64, tone[off + 1] as f64, tone[off + 2] as f64]);
        }
    }
    if let Some(vals) = propose_neutral_white_balance(&samples) {
        app.update_develop_doc(
            true,
            |doc| {
                doc.color.white_balance.mode = "sampled".into();
                doc.color.white_balance.adjustment.temperature =
                    (vals.temperature_kelvin - 5500.0).clamp(-3000.0, 3000.0);
                doc.color.white_balance.adjustment.tint = vals.tint;
                doc.color.white_balance.resolved = vals;
            },
            cx,
        );
    }
}

fn sample_point_color_at(app: &mut DarkroomApp, nx: f64, ny: f64, cx: &mut Context<DarkroomApp>) {
    let Some(preview) = &app.develop.preview_image else {
        return;
    };
    let Some(bytes) = preview.as_bytes(0) else {
        return;
    };
    let sz = preview.size(0);
    let w = sz.width.0 as usize;
    let h = sz.height.0 as usize;
    let x = (nx * (w.saturating_sub(1)) as f64) as usize;
    let y = (ny * (h.saturating_sub(1)) as f64) as usize;
    let off = (y * w + x) * 4;
    if off + 2 >= bytes.len() {
        return;
    }
    // RenderImage is BGRA
    let r = bytes[off + 2] as f64 / 255.0;
    let g = bytes[off + 1] as f64 / 255.0;
    let b = bytes[off] as f64 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let lum = (max + min) * 0.5;
    let delta = max - min;
    let sat = if delta == 0.0 {
        0.0
    } else {
        delta / (1.0 - (2.0 * lum - 1.0).abs()).max(1e-5)
    };
    let hue = if delta == 0.0 {
        0.0
    } else if (max - r).abs() < 1e-9 {
        (60.0 * (((g - b) / delta) % 6.0) + 360.0) % 360.0
    } else if (max - g).abs() < 1e-9 {
        (60.0 * ((b - r) / delta + 2.0) + 360.0) % 360.0
    } else {
        (60.0 * ((r - g) / delta + 4.0) + 360.0) % 360.0
    };
    app.update_develop_doc(
        true,
        |doc| {
            if doc.color.point_color.adjustments.len() < 8 {
                doc.color.point_color.adjustments.push(PointColorAdjustment {
                    id: format!("pc-{}", uuid::Uuid::new_v4()),
                    enabled: true,
                    source_hue_degrees: hue.round(),
                    source_saturation: (sat * 100.0).round() / 100.0,
                    source_luminance: (lum * 100.0).round() / 100.0,
                    hue_range_degrees: 30.0,
                    saturation_range: 0.35,
                    luminance_range: 0.35,
                    falloff: 0.5,
                    hue_shift_degrees: 0.0,
                    saturation_shift: 0.0,
                    luminance_shift: 0.0,
                });
            }
        },
        cx,
    );
}

fn add_brush_dab(app: &mut DarkroomApp, x: f64, y: f64, cx: &mut Context<DarkroomApp>) {
    let mid = format!("mask-{}", uuid::Uuid::new_v4());
    let stroke = BrushStroke {
        points: vec![Point2 { x, y }],
        size: 0.14,
        feather: 0.6,
        flow: 1.0,
        density: 1.0,
    };
    app.develop.selected_mask_id = Some(mid.clone());
    app.update_develop_doc(
        true,
        |doc| {
            let n = doc.local.masks.len() + 1;
            doc.local.masks.push(LocalMaskV3 {
                id: mid.clone(),
                name: format!("Brush {n}"),
                enabled: true,
                expression: MaskExpression::Source {
                    id: format!("{mid}:src"),
                    enabled: true,
                    source: MaskSource::Brush {
                        strokes: vec![stroke],
                        auto_mask: BrushAutoMask::Off,
                    },
                },
                adjustments: LocalAdjustmentValues::default(),
            });
        },
        cx,
    );
}

fn add_linear_gradient_mask(app: &mut DarkroomApp, x: f64, y: f64, cx: &mut Context<DarkroomApp>) {
    let mid = format!("mask-{}", uuid::Uuid::new_v4());
    app.develop.selected_mask_id = Some(mid.clone());
    app.update_develop_doc(
        true,
        |doc| {
            let n = doc.local.masks.len() + 1;
            doc.local.masks.push(LocalMaskV3 {
                id: mid.clone(),
                name: format!("Linear {n}"),
                enabled: true,
                expression: MaskExpression::Source {
                    id: format!("{mid}:src"),
                    enabled: true,
                    source: MaskSource::LinearGradient {
                        start: Point2 { x, y },
                        end: Point2 {
                            x,
                            y: (y - 0.3).clamp(0.0, 1.0),
                        },
                    },
                },
                adjustments: LocalAdjustmentValues::default(),
            });
        },
        cx,
    );
}

fn add_radial_gradient_mask(app: &mut DarkroomApp, x: f64, y: f64, cx: &mut Context<DarkroomApp>) {
    let mid = format!("mask-{}", uuid::Uuid::new_v4());
    app.develop.selected_mask_id = Some(mid.clone());
    app.update_develop_doc(
        true,
        |doc| {
            let n = doc.local.masks.len() + 1;
            doc.local.masks.push(LocalMaskV3 {
                id: mid.clone(),
                name: format!("Radial {n}"),
                enabled: true,
                expression: MaskExpression::Source {
                    id: format!("{mid}:src"),
                    enabled: true,
                    source: MaskSource::RadialGradient {
                        center: Point2 { x, y },
                        radius_x: 0.25,
                        radius_y: 0.25,
                        rotation: 0.0,
                        feather: 0.5,
                    },
                },
                adjustments: LocalAdjustmentValues::default(),
            });
        },
        cx,
    );
}

fn place_cleanup_point(app: &mut DarkroomApp, x: f64, y: f64, cx: &mut Context<DarkroomApp>) {
    let tool = app.develop.canvas_tool;
    let sel_id = app.develop.selected_cleanup_id.clone();
    app.update_develop_doc(
        true,
        |doc| {
            if let Some(cid) = sel_id
                && let Some(comp) = doc.cleanup.components.iter_mut().find(|c| c.id() == cid)
            {
                match (comp, tool) {
                    (CleanupComponent::Repair { target, .. }, CanvasTool::CleanupTarget) => {
                        target.center = Point2 { x, y };
                    }
                    (
                        CleanupComponent::Repair {
                            source: RepairSource::Sampled { region },
                            ..
                        },
                        CanvasTool::CleanupSource,
                    ) => {
                        region.center = Point2 { x, y };
                    }
                    (CleanupComponent::RedEye { bounds, .. }, CanvasTool::CleanupTarget) => {
                        bounds.center = Point2 { x, y };
                    }
                    _ => {}
                }
            }
        },
        cx,
    );
}
