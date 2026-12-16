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

#[derive(Clone, Copy, PartialEq, Eq)]
enum CropDragHandle {
    Move,
    NW,
    N,
    NE,
    E,
    SE,
    S,
    SW,
    W,
}

#[derive(Clone)]
enum CanvasDragMode {
    Pan {
        start: Point<Pixels>,
        orig_pan: (f32, f32),
    },
    Crop {
        handle: CropDragHandle,
        start_norm: (f64, f64),
        orig_crop: (f64, f64, f64, f64),
    },
    BrushStroke {
        mask_id: String,
    },
    LinearGradient {
        mask_id: String,
    },
    RadialGradient {
        mask_id: String,
        center: (f64, f64),
    },
    CleanupDrag {
        comp_id: String,
        is_source: bool,
        center: (f64, f64),
    },
}

fn fit_image_size(viewport: Bounds<Pixels>, img_w: f32, img_h: f32) -> (f32, f32) {
    let vw: f32 = viewport.size.width.into();
    let vh: f32 = viewport.size.height.into();
    let aspect = (img_w / img_h.max(1.0)).max(0.05);
    let pad = 24.0f32;
    let avail_w = (vw - pad * 2.0).max(32.0);
    let avail_h = (vh - pad * 2.0).max(32.0);
    if avail_w / avail_h > aspect {
        (avail_h * aspect, avail_h)
    } else {
        (avail_w, avail_w / aspect)
    }
}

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
    let (fit_w, fit_h) = fit_image_size(viewport, img_w, img_h);
    let draw_w = fit_w * zoom;
    let draw_h = fit_h * zoom;
    let cx = vx + vw * 0.5 + pan.0 * draw_w;
    let cy = vy + vh * 0.5 + pan.1 * draw_h;
    Bounds::new(
        point(px(cx - draw_w * 0.5), px(cy - draw_h * 0.5)),
        size(px(draw_w), px(draw_h)),
    )
}

fn actual_100_scale(
    viewport: Option<Bounds<Pixels>>,
    img_dims: (f32, f32),
    full_dims: Option<(u32, u32)>,
) -> f32 {
    let (Some(vp), Some((fw, _))) = (viewport, full_dims) else {
        return 2.5;
    };
    let (fit_w, _) = fit_image_size(vp, img_dims.0, img_dims.1);
    (fw as f32 / fit_w.max(1.0)).clamp(1.25, 8.0)
}

fn hit_test_crop_handle(
    nx: f64,
    ny: f64,
    crop_x: f64,
    crop_y: f64,
    crop_w: f64,
    crop_h: f64,
) -> Option<CropDragHandle> {
    let tol = 0.035;
    let x0 = crop_x;
    let y0 = crop_y;
    let x1 = crop_x + crop_w;
    let y1 = crop_y + crop_h;
    let xm = (x0 + x1) * 0.5;
    let ym = (y0 + y1) * 0.5;
    let handles = [
        (x0, y0, CropDragHandle::NW),
        (x1, y0, CropDragHandle::NE),
        (x1, y1, CropDragHandle::SE),
        (x0, y1, CropDragHandle::SW),
        (xm, y0, CropDragHandle::N),
        (x1, ym, CropDragHandle::E),
        (xm, y1, CropDragHandle::S),
        (x0, ym, CropDragHandle::W),
    ];
    for (hx, hy, kind) in handles {
        if (nx - hx).hypot(ny - hy) < tol {
            return Some(kind);
        }
    }
    if nx >= x0 && nx <= x1 && ny >= y0 && ny <= y1 {
        Some(CropDragHandle::Move)
    } else {
        None
    }
}

fn target_crop_aspect(app: &DarkroomApp, img_dims: (f32, f32)) -> Option<f64> {
    let img_ar = (img_dims.0 / img_dims.1.max(1.0)) as f64;
    match app.develop.crop_aspect_preset.as_str() {
        "original" => Some(img_ar),
        "1:1" => Some(1.0),
        "4:3" => Some(4.0 / 3.0),
        "3:2" => Some(3.0 / 2.0),
        "16:9" => Some(16.0 / 9.0),
        "5:4" => Some(5.0 / 4.0),
        "2:3" => Some(2.0 / 3.0),
        "9:16" => Some(9.0 / 16.0),
        "custom" => Some((app.develop.crop_custom_w / app.develop.crop_custom_h.max(0.1)).clamp(0.1, 10.0)),
        _ => None,
    }
}

pub fn render_develop_canvas(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Stateful<Div> {
    let preview = app.develop.preview_image.clone();
    let detail_tiles = app.develop.detail_tiles.clone();
    let zoom = app.develop.zoom;
    let pan = app.develop.pan;
    let show_before = app.develop.show_before;
    let panel_mode = app.develop.panel_mode;
    let is_tool_mode = matches!(
        panel_mode,
        DevelopPanelMode::Crop | DevelopPanelMode::Masking | DevelopPanelMode::Cleanup
    );
    let canvas_tool = app.develop.canvas_tool;
    let mask_overlay = app.develop.mask_overlay_visible;
    let crop = app.develop.doc.geometry.crop.clone();
    let doc_clone = app.develop.doc.clone();
    let mattes_clone = app.develop.mattes.clone();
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
    let drag_mode: Arc<Mutex<Option<CanvasDragMode>>> = Arc::new(Mutex::new(None));

    let vp_paint = vp_bounds.clone();
    let vp_wheel = vp_bounds.clone();
    let vp_down = vp_bounds.clone();
    let vp_move = vp_bounds.clone();
    let vp_100 = vp_bounds.clone();
    let dm_down = drag_mode.clone();
    let dm_move = drag_mode.clone();
    let dm_up = drag_mode.clone();
    let dm_up_out = drag_mode.clone();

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
        // Cursor-anchored smooth wheel zoom
        .on_scroll_wheel(cx.listener(move |this, ev: &ScrollWheelEvent, _window, cx| {
            let dy: f32 = match ev.delta {
                ScrollDelta::Pixels(p) => p.y.into(),
                ScrollDelta::Lines(l) => l.y * 24.0,
            };
            let factor = if dy < 0.0 { 1.12 } else { 1.0 / 1.12 };
            let old_zoom = this.develop.zoom;
            let new_zoom = (old_zoom * factor).clamp(1.0, 8.0);
            if new_zoom <= 1.01 {
                this.develop.zoom = 1.0;
                this.develop.pan = (0.0, 0.0);
            } else {
                if let Some(vp) = *vp_wheel.lock().unwrap() {
                    let old_rect = compute_image_rect(vp, img_dims.0, img_dims.1, old_zoom, this.develop.pan);
                    let rx: f32 = old_rect.origin.x.into();
                    let ry: f32 = old_rect.origin.y.into();
                    let rw: f32 = old_rect.size.width.into();
                    let rh: f32 = old_rect.size.height.into();
                    let mx: f32 = ev.position.x.into();
                    let my: f32 = ev.position.y.into();
                    // Keep cursor-relative offset anchored
                    let rel_x = ((mx - (rx + rw * 0.5)) / rw.max(1.0)).clamp(-0.5, 0.5);
                    let rel_y = ((my - (ry + rh * 0.5)) / rh.max(1.0)).clamp(-0.5, 0.5);
                    let ratio = 1.0 - (old_zoom / new_zoom);
                    this.develop.pan = (
                        (this.develop.pan.0 - rel_x * ratio).clamp(-0.48, 0.48),
                        (this.develop.pan.1 - rel_y * ratio).clamp(-0.48, 0.48),
                    );
                }
                this.develop.zoom = new_zoom;
                this.schedule_detail_tiles(cx);
            }
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _window, cx| {
                this.clipboard_popover = None;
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

                // Interactive Crop drag handles in Crop mode
                if this.develop.panel_mode == DevelopPanelMode::Crop {
                    let c = this.develop.doc.geometry.crop.clone();
                    if let Some(handle) = hit_test_crop_handle(nx, ny, c.x, c.y, c.width, c.height)
                    {
                        *dm_down.lock().unwrap() = Some(CanvasDragMode::Crop {
                            handle,
                            start_norm: (nx, ny),
                            orig_crop: (c.x, c.y, c.width, c.height),
                        });
                        return;
                    }
                }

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
                        let mid = start_brush_stroke(this, nx, 1.0 - ny, cx);
                        *dm_down.lock().unwrap() = Some(CanvasDragMode::BrushStroke { mask_id: mid });
                        return;
                    }
                    CanvasTool::MaskLinear => {
                        let mid = start_linear_gradient_mask(this, nx, 1.0 - ny, cx);
                        *dm_down.lock().unwrap() =
                            Some(CanvasDragMode::LinearGradient { mask_id: mid });
                        return;
                    }
                    CanvasTool::MaskRadial => {
                        let mid = start_radial_gradient_mask(this, nx, 1.0 - ny, cx);
                        *dm_down.lock().unwrap() = Some(CanvasDragMode::RadialGradient {
                            mask_id: mid,
                            center: (nx, 1.0 - ny),
                        });
                        return;
                    }
                    CanvasTool::CleanupTarget | CanvasTool::CleanupSource => {
                        let is_src = this.develop.canvas_tool == CanvasTool::CleanupSource;
                        if let Some(cid) = place_cleanup_point(this, nx, 1.0 - ny, cx) {
                            *dm_down.lock().unwrap() = Some(CanvasDragMode::CleanupDrag {
                                comp_id: cid,
                                is_source: is_src,
                                center: (nx, 1.0 - ny),
                            });
                        }
                        return;
                    }
                    CanvasTool::None => {}
                }

                if ev.click_count >= 2 && !is_tool_mode {
                    if this.develop.zoom <= 1.05 {
                        this.develop.zoom = actual_100_scale(Some(vp), img_dims, full_dims);
                        this.develop.pan = ((0.5 - nx as f32) * 0.75, (0.5 - ny as f32) * 0.75);
                        this.schedule_detail_tiles(cx);
                    } else {
                        this.develop.zoom = 1.0;
                        this.develop.pan = (0.0, 0.0);
                    }
                    cx.notify();
                    return;
                }
                *dm_down.lock().unwrap() = Some(CanvasDragMode::Pan {
                    start: ev.position,
                    orig_pan: this.develop.pan,
                });
            }),
        )
        .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _window, cx| {
            let mode = dm_move.lock().unwrap().clone();
            let Some(mode) = mode else {
                return;
            };
            if !ev.dragging() {
                *dm_move.lock().unwrap() = None;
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

            match mode {
                CanvasDragMode::Pan { start, orig_pan } => {
                    if this.develop.zoom <= 1.02 {
                        return;
                    }
                    let dx: f32 = (ev.position.x - start.x).into();
                    let dy: f32 = (ev.position.y - start.y).into();
                    this.develop.pan = (
                        (orig_pan.0 + dx / rw.max(1.0)).clamp(-0.48, 0.48),
                        (orig_pan.1 + dy / rh.max(1.0)).clamp(-0.48, 0.48),
                    );
                    this.schedule_detail_tiles(cx);
                    cx.notify();
                }
                CanvasDragMode::Crop {
                    handle,
                    start_norm,
                    orig_crop: (ox, oy, ow, oh),
                } => {
                    let dx = nx - start_norm.0;
                    let dy = ny - start_norm.1;
                    let min_sz = 0.05;
                    let (mut x, mut y, mut w, mut h) = (ox, oy, ow, oh);
                    match handle {
                        CropDragHandle::Move => {
                            x = (ox + dx).clamp(0.0, (1.0 - ow).max(0.0));
                            y = (oy + dy).clamp(0.0, (1.0 - oh).max(0.0));
                        }
                        CropDragHandle::NW => {
                            x = (ox + dx).clamp(0.0, ox + ow - min_sz);
                            y = (oy + dy).clamp(0.0, oy + oh - min_sz);
                            w = (ox + ow) - x;
                            h = (oy + oh) - y;
                        }
                        CropDragHandle::NE => {
                            y = (oy + dy).clamp(0.0, oy + oh - min_sz);
                            w = (ow + dx).clamp(min_sz, 1.0 - ox);
                            h = (oy + oh) - y;
                        }
                        CropDragHandle::SE => {
                            w = (ow + dx).clamp(min_sz, 1.0 - ox);
                            h = (oh + dy).clamp(min_sz, 1.0 - oy);
                        }
                        CropDragHandle::SW => {
                            x = (ox + dx).clamp(0.0, ox + ow - min_sz);
                            w = (ox + ow) - x;
                            h = (oh + dy).clamp(min_sz, 1.0 - oy);
                        }
                        CropDragHandle::N => {
                            y = (oy + dy).clamp(0.0, oy + oh - min_sz);
                            h = (oy + oh) - y;
                        }
                        CropDragHandle::S => {
                            h = (oh + dy).clamp(min_sz, 1.0 - oy);
                        }
                        CropDragHandle::W => {
                            x = (ox + dx).clamp(0.0, ox + ow - min_sz);
                            w = (ox + ow) - x;
                        }
                        CropDragHandle::E => {
                            w = (ow + dx).clamp(min_sz, 1.0 - ox);
                        }
                    }
                    // Apply aspect ratio lock when resizing
                    if handle != CropDragHandle::Move
                        && let Some(target_ar) = target_crop_aspect(this, img_dims)
                    {
                        let img_ar = (img_dims.0 / img_dims.1.max(1.0)) as f64;
                        let norm_ratio = target_ar / img_ar.max(0.05);
                        let desired_h = (w / norm_ratio).clamp(min_sz, 1.0 - y);
                        h = desired_h;
                        w = (h * norm_ratio).clamp(min_sz, 1.0 - x);
                    }
                    this.develop.doc.geometry.crop.enabled = true;
                    this.develop.doc.geometry.crop.x = x;
                    this.develop.doc.geometry.crop.y = y;
                    this.develop.doc.geometry.crop.width = w;
                    this.develop.doc.geometry.crop.height = h;
                    cx.notify();
                }
                CanvasDragMode::BrushStroke { mask_id } => {
                    let pt = Point2 { x: nx, y: 1.0 - ny };
                    this.update_develop_doc(
                        false,
                        |doc| {
                            if let Some(m) = doc.local.masks.iter_mut().find(|m| m.id == mask_id)
                                && let MaskExpression::Source {
                                    source: MaskSource::Brush { strokes, .. },
                                    ..
                                } = &mut m.expression
                                && let Some(st) = strokes.last_mut()
                            {
                                let far_enough = st
                                    .points
                                    .last()
                                    .is_none_or(|p| (p.x - pt.x).hypot(p.y - pt.y) > 0.008);
                                if far_enough {
                                    st.points.push(pt);
                                }
                            }
                        },
                        cx,
                    );
                }
                CanvasDragMode::LinearGradient { mask_id } => {
                    let pt = Point2 { x: nx, y: 1.0 - ny };
                    this.update_develop_doc(
                        false,
                        |doc| {
                            if let Some(m) = doc.local.masks.iter_mut().find(|m| m.id == mask_id)
                                && let MaskExpression::Source {
                                    source: MaskSource::LinearGradient { end, .. },
                                    ..
                                } = &mut m.expression
                            {
                                *end = pt;
                            }
                        },
                        cx,
                    );
                }
                CanvasDragMode::RadialGradient { mask_id, center } => {
                    let rx_n = (nx - center.0).abs().clamp(0.03, 0.95);
                    let ry_n = ((1.0 - ny) - center.1).abs().clamp(0.03, 0.95);
                    this.update_develop_doc(
                        false,
                        |doc| {
                            if let Some(m) = doc.local.masks.iter_mut().find(|m| m.id == mask_id)
                                && let MaskExpression::Source {
                                    source:
                                        MaskSource::RadialGradient {
                                            radius_x, radius_y, ..
                                        },
                                    ..
                                } = &mut m.expression
                            {
                                *radius_x = rx_n;
                                *radius_y = ry_n;
                            }
                        },
                        cx,
                    );
                }
                CanvasDragMode::CleanupDrag {
                    comp_id,
                    is_source,
                    center,
                } => {
                    let rx_n = (nx - center.0).abs().clamp(0.015, 0.45);
                    let ry_n = ((1.0 - ny) - center.1).abs().clamp(0.015, 0.45);
                    this.update_develop_doc(
                        false,
                        |doc| {
                            if let Some(comp) =
                                doc.cleanup.components.iter_mut().find(|c| c.id() == comp_id)
                            {
                                match comp {
                                    CleanupComponent::Repair { target, source, .. } => {
                                        if is_source {
                                            if let RepairSource::Sampled { region } = source {
                                                region.center = Point2 { x: nx, y: 1.0 - ny };
                                            }
                                        } else {
                                            target.radius_x = rx_n.max(0.02);
                                            target.radius_y = ry_n.max(0.02);
                                        }
                                    }
                                    CleanupComponent::RedEye { bounds, .. } => {
                                        bounds.radius_x = rx_n.max(0.015);
                                        bounds.radius_y = ry_n.max(0.015);
                                    }
                                }
                            }
                        },
                        cx,
                    );
                }
            }
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                if let Some(mode) = dm_up.lock().unwrap().take() {
                    finish_canvas_drag(this, mode, cx);
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                if let Some(mode) = dm_up_out.lock().unwrap().take() {
                    finish_canvas_drag(this, mode, cx);
                }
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
                    // Sharp 1:1 full-resolution detail tiles over preview when zoomed
                    if zoom > 1.05
                        && panel_mode != DevelopPanelMode::Crop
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

                    let rx: f32 = rect.origin.x.into();
                    let ry: f32 = rect.origin.y.into();
                    let rw: f32 = rect.size.width.into();
                    let rh: f32 = rect.size.height.into();

                    // Crop overlay: dark outer scrim + rule-of-thirds + crisp frame + 8 circular white handles
                    if panel_mode == DevelopPanelMode::Crop {
                        let cx0 = rx + (crop.x as f32) * rw;
                        let cy0 = ry + (crop.y as f32) * rh;
                        let cw = (crop.width as f32) * rw;
                        let ch = (crop.height as f32) * rh;
                        let scrim = gpui::rgba(0x00000099);

                        // Top scrim
                        if cy0 > ry {
                            window.paint_quad(
                                gpui::PaintQuad::new(Bounds::new(
                                    point(px(rx), px(ry)),
                                    size(px(rw), px(cy0 - ry)),
                                ))
                                .background(scrim),
                            );
                        }
                        // Bottom scrim
                        if cy0 + ch < ry + rh {
                            window.paint_quad(
                                gpui::PaintQuad::new(Bounds::new(
                                    point(px(rx), px(cy0 + ch)),
                                    size(px(rw), px((ry + rh) - (cy0 + ch))),
                                ))
                                .background(scrim),
                            );
                        }
                        // Left scrim
                        if cx0 > rx {
                            window.paint_quad(
                                gpui::PaintQuad::new(Bounds::new(
                                    point(px(rx), px(cy0)),
                                    size(px(cx0 - rx), px(ch)),
                                ))
                                .background(scrim),
                            );
                        }
                        // Right scrim
                        if cx0 + cw < rx + rw {
                            window.paint_quad(
                                gpui::PaintQuad::new(Bounds::new(
                                    point(px(cx0 + cw), px(cy0)),
                                    size(px((rx + rw) - (cx0 + cw)), px(ch)),
                                ))
                                .background(scrim),
                            );
                        }

                        // Rule of thirds interior lines
                        let mut thirds = PathBuilder::stroke(px(1.0));
                        for i in 1..3 {
                            let t = i as f32 / 3.0;
                            thirds.move_to(point(px(cx0 + cw * t), px(cy0)));
                            thirds.line_to(point(px(cx0 + cw * t), px(cy0 + ch)));
                            thirds.move_to(point(px(cx0), px(cy0 + ch * t)));
                            thirds.line_to(point(px(cx0 + cw), px(cy0 + ch * t)));
                        }
                        if let Ok(path) = thirds.build() {
                            window.paint_path(path, gpui::rgba(0xffffff66));
                        }

                        // Crisp white crop frame
                        let mut border = PathBuilder::stroke(px(1.5));
                        border.move_to(point(px(cx0), px(cy0)));
                        border.line_to(point(px(cx0 + cw), px(cy0)));
                        border.line_to(point(px(cx0 + cw), px(cy0 + ch)));
                        border.line_to(point(px(cx0), px(cy0 + ch)));
                        border.line_to(point(px(cx0), px(cy0)));
                        if let Ok(path) = border.build() {
                            window.paint_path(path, Theme::text());
                        }

                        // 8 circular white handles
                        let xm = cx0 + cw * 0.5;
                        let ym = cy0 + ch * 0.5;
                        for (hx, hy) in [
                            (cx0, cy0),
                            (xm, cy0),
                            (cx0 + cw, cy0),
                            (cx0 + cw, ym),
                            (cx0 + cw, cy0 + ch),
                            (xm, cy0 + ch),
                            (cx0, cy0 + ch),
                            (cx0, ym),
                        ] {
                            let r = 5.0f32;
                            window.paint_quad(
                                gpui::PaintQuad::new(Bounds::new(
                                    point(px(hx - r), px(hy - r)),
                                    size(px(r * 2.0), px(r * 2.0)),
                                ))
                                .background(Theme::text())
                                .corner_radii(Corners::all(px(r)))
                                .border_widths(gpui::Edges::all(px(1.5)))
                                .border_color(Theme::bg()),
                            );
                        }
                    }

                    // Mask overlay indicator (Brush, Linear, Radial + AI matte visualization)
                    if panel_mode == DevelopPanelMode::Masking && mask_overlay {
                        for mask in &doc_clone.local.masks {
                            if !mask.enabled {
                                continue;
                            }
                            paint_mask_overlay_node(
                                &mask.expression,
                                &mattes_clone,
                                rx,
                                ry,
                                rw,
                                rh,
                                window,
                            );
                        }
                    }

                    // Cleanup target + source + red-eye ellipses
                    if panel_mode == DevelopPanelMode::Cleanup {
                        for comp in &doc_clone.cleanup.components {
                            if !comp.enabled() {
                                continue;
                            }
                            match comp {
                                CleanupComponent::Repair { target, source, .. } => {
                                    paint_ellipse_outline(
                                        target,
                                        rx,
                                        ry,
                                        rw,
                                        rh,
                                        Theme::red_text(),
                                        window,
                                    );
                                    if let RepairSource::Sampled { region } = source {
                                        paint_ellipse_outline(
                                            region,
                                            rx,
                                            ry,
                                            rw,
                                            rh,
                                            Theme::accent(),
                                            window,
                                        );
                                        let mut conn = PathBuilder::stroke(px(1.0));
                                        conn.move_to(point(
                                            px(rx + target.center.x as f32 * rw),
                                            px(ry + (1.0 - target.center.y as f32) * rh),
                                        ));
                                        conn.line_to(point(
                                            px(rx + region.center.x as f32 * rw),
                                            px(ry + (1.0 - region.center.y as f32) * rh),
                                        ));
                                        if let Ok(path) = conn.build() {
                                            window.paint_path(path, gpui::rgba(0x8fb8e099));
                                        }
                                    }
                                }
                                CleanupComponent::RedEye { bounds: eb, .. } => {
                                    paint_ellipse_outline(
                                        eb,
                                        rx,
                                        ry,
                                        rw,
                                        rh,
                                        Theme::amber_text(),
                                        window,
                                    );
                                }
                            }
                        }
                    }
                },
            )
            .size_full(),
        )
        // Top-left "Before" badge when previewing original
        .when(show_before, |el| {
            el.child(
                div()
                    .absolute()
                    .top(px(12.0))
                    .left(px(12.0))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(Theme::badge_scrim())
                    .border_1()
                    .border_color(Theme::border())
                    .text_size(px(11.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(Theme::text())
                    .child("Before"),
            )
        })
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
                    .bg(Theme::red_soft_bg())
                    .border_1()
                    .border_color(Theme::red_border())
                    .text_size(px(11.5))
                    .text_color(Theme::red_text())
                    .child(err),
            )
        })
        // Floating top-right Zoom / Before / Perf pill (hidden in Crop/Masking/Cleanup modes)
        .when(!is_tool_mode, |el| {
            el.child(
                div()
                    .absolute()
                    .top(px(12.0))
                    .right(px(12.0))
                    .px(px(6.0))
                    .py(px(4.0))
                    .rounded(px(8.0))
                    .bg(Theme::badge_scrim())
                    .border_1()
                    .border_color(Theme::border_subtle())
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .when(!perf_label.is_empty(), |el| {
                        el.child(
                            div()
                                .px(px(6.0))
                                .text_size(px(10.0))
                                .font_family(Theme::mono_font())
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
                            .text_size(px(10.5))
                            .font_family(Theme::mono_font())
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
                        ghost_button("zoom-100-btn", "100%", zoom > 1.2).on_click(cx.listener(
                            move |this, _, _, cx| {
                                let vp = *vp_100.lock().unwrap();
                                this.develop.zoom = actual_100_scale(vp, img_dims, full_dims);
                                this.schedule_detail_tiles(cx);
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        ghost_button("before-btn", "Before · \\", show_before).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.develop.show_before = !this.develop.show_before;
                                this.develop.detail_tiles.clear();
                                this.schedule_develop_render(false, cx);
                                cx.notify();
                            }),
                        ),
                    ),
            )
        })
        // Bottom-center tool hint pill with inline Cancel button
        .when(canvas_tool != CanvasTool::None, |el| {
            let hint = match canvas_tool {
                CanvasTool::WhiteBalance => "Click a neutral gray area to sample White Balance",
                CanvasTool::PointColor => "Click a color on the photo to create a Point Color sample",
                CanvasTool::MaskBrush => "Click and drag on the photo to paint brush strokes",
                CanvasTool::MaskLinear => "Click and drag to draw a Linear Gradient mask",
                CanvasTool::MaskRadial => "Click and drag from center to draw a Radial Gradient mask",
                CanvasTool::CleanupTarget => "Click and drag to place and size the Cleanup target",
                CanvasTool::CleanupSource => "Click or drag to reposition the Cleanup sample source",
                CanvasTool::None => "",
            };
            el.child(
                div()
                    .absolute()
                    .bottom(px(14.0))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(8.0))
                            .bg(Theme::badge_scrim())
                            .border_1()
                            .border_color(Theme::accent())
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(Theme::text())
                                    .child(hint),
                            )
                            .child(
                                ghost_button("canvas-tool-cancel", "Cancel", false)
                                    .text_color(Theme::accent())
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.develop.canvas_tool = CanvasTool::None;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
        })
}

fn finish_canvas_drag(
    app: &mut DarkroomApp,
    mode: CanvasDragMode,
    cx: &mut Context<DarkroomApp>,
) {
    match mode {
        CanvasDragMode::Pan { .. } => {}
        CanvasDragMode::Crop { .. } => {
            app.update_develop_doc(true, |_| {}, cx);
        }
        CanvasDragMode::BrushStroke { .. } => {
            app.update_develop_doc(true, |_| {}, cx);
        }
        CanvasDragMode::LinearGradient { .. } | CanvasDragMode::RadialGradient { .. } => {
            app.develop.canvas_tool = CanvasTool::None;
            app.update_develop_doc(true, |_| {}, cx);
        }
        CanvasDragMode::CleanupDrag { .. } => {
            app.develop.canvas_tool = CanvasTool::None;
            app.update_develop_doc(true, |_| {}, cx);
        }
    }
}

fn paint_handle_circle(x: f32, y: f32, color: gpui::Hsla, window: &mut gpui::Window) {
    let r = 4.5f32;
    window.paint_quad(
        gpui::PaintQuad::new(Bounds::new(
            point(px(x - r), px(y - r)),
            size(px(r * 2.0), px(r * 2.0)),
        ))
        .background(Theme::bg())
        .corner_radii(Corners::all(px(r)))
        .border_widths(gpui::Edges::all(px(1.5)))
        .border_color(color),
    );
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
    let steps = 32;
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
    mattes: &std::collections::HashMap<String, darkroom_engine::v3::MaskRasterMatte>,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
    window: &mut gpui::Window,
) {
    match expr {
        MaskExpression::Source { enabled: true, source, .. } => match source {
            MaskSource::LinearGradient { start, end } => {
                let sx = rx + start.x as f32 * rw;
                let sy = ry + (1.0 - start.y as f32) * rh;
                let ex = rx + end.x as f32 * rw;
                let ey = ry + (1.0 - end.y as f32) * rh;
                let mut pb = PathBuilder::stroke(px(2.0));
                pb.move_to(point(px(sx), px(sy)));
                pb.line_to(point(px(ex), px(ey)));
                if let Ok(path) = pb.build() {
                    window.paint_path(path, Theme::mask_cyan());
                }
                paint_handle_circle(sx, sy, Theme::mask_cyan(), window);
                paint_handle_circle(ex, ey, Theme::mask_cyan(), window);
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
                let cx_p = rx + center.x as f32 * rw;
                let cy_p = ry + (1.0 - center.y as f32) * rh;
                paint_handle_circle(cx_p, cy_p, Theme::mask_cyan(), window);
            }
            MaskSource::Brush { strokes, .. } => {
                for st in strokes {
                    if st.points.is_empty() {
                        continue;
                    }
                    let mut pb = PathBuilder::stroke(px((st.size as f32 * rw.max(rh) * 0.45).max(4.0)));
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
                        window.paint_path(path, gpui::rgba(0x4fc3f74d));
                    }
                }
            }
            MaskSource::AiMatte { asset, .. } => {
                // Render coarse cyan cell grid visualization of the AI matte
                if let Some(matte) = mattes.get(&asset.asset_id) {
                    let mw = matte.width as usize;
                    let mh = matte.height as usize;
                    if mw > 0 && mh > 0 && matte.pixels.len() >= mw * mh {
                        let cols = 48usize;
                        let rows = 32usize;
                        let cw = rw / cols as f32;
                        let ch = rh / rows as f32;
                        for r in 0..rows {
                            let my = ((r as f32 + 0.5) / rows as f32 * mh as f32) as usize;
                            let my = my.min(mh - 1);
                            for c in 0..cols {
                                let mx = ((c as f32 + 0.5) / cols as f32 * mw as f32) as usize;
                                let mx = mx.min(mw - 1);
                                let a = matte.pixels[my * mw + mx];
                                if a > 64 {
                                    window.paint_quad(
                                        gpui::PaintQuad::new(Bounds::new(
                                            point(px(rx + c as f32 * cw), px(ry + r as f32 * ch)),
                                            size(px(cw + 0.5), px(ch + 0.5)),
                                        ))
                                        .background(gpui::rgba(0x4fc3f744)),
                                    );
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        },
        MaskExpression::Combine { left, right, .. } => {
            paint_mask_overlay_node(left, mattes, rx, ry, rw, rh, window);
            paint_mask_overlay_node(right, mattes, rx, ry, rw, rh, window);
        }
        MaskExpression::Invert { child, .. } => {
            paint_mask_overlay_node(child, mattes, rx, ry, rw, rh, window);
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

fn start_brush_stroke(app: &mut DarkroomApp, x: f64, y: f64, cx: &mut Context<DarkroomApp>) -> String {
    // If selected mask is already a Brush mask, append a new stroke to it!
    if let Some(sel_id) = app.develop.selected_mask_id.clone() {
        let is_brush = app.develop.doc.local.masks.iter().any(|m| {
            m.id == sel_id
                && matches!(
                    &m.expression,
                    MaskExpression::Source {
                        source: MaskSource::Brush { .. },
                        ..
                    }
                )
        });
        if is_brush {
            let sid = sel_id.clone();
            app.update_develop_doc(
                false,
                |doc| {
                    if let Some(m) = doc.local.masks.iter_mut().find(|m| m.id == sid)
                        && let MaskExpression::Source {
                            source: MaskSource::Brush { strokes, .. },
                            ..
                        } = &mut m.expression
                    {
                        strokes.push(BrushStroke {
                            points: vec![Point2 { x, y }],
                            size: 0.14,
                            feather: 0.6,
                            flow: 1.0,
                            density: 1.0,
                        });
                    }
                },
                cx,
            );
            return sel_id;
        }
    }

    let mid = format!("mask-{}", uuid::Uuid::new_v4());
    let stroke = BrushStroke {
        points: vec![Point2 { x, y }],
        size: 0.14,
        feather: 0.6,
        flow: 1.0,
        density: 1.0,
    };
    app.develop.selected_mask_id = Some(mid.clone());
    let mid_c = mid.clone();
    app.update_develop_doc(
        false,
        |doc| {
            let n = doc.local.masks.len() + 1;
            doc.local.masks.push(LocalMaskV3 {
                id: mid_c.clone(),
                name: format!("Brush {n}"),
                enabled: true,
                expression: MaskExpression::Source {
                    id: format!("{mid_c}:src"),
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
    mid
}

fn start_linear_gradient_mask(
    app: &mut DarkroomApp,
    x: f64,
    y: f64,
    cx: &mut Context<DarkroomApp>,
) -> String {
    let mid = format!("mask-{}", uuid::Uuid::new_v4());
    app.develop.selected_mask_id = Some(mid.clone());
    let mid_c = mid.clone();
    app.update_develop_doc(
        false,
        |doc| {
            let n = doc.local.masks.len() + 1;
            doc.local.masks.push(LocalMaskV3 {
                id: mid_c.clone(),
                name: format!("Linear {n}"),
                enabled: true,
                expression: MaskExpression::Source {
                    id: format!("{mid_c}:src"),
                    enabled: true,
                    source: MaskSource::LinearGradient {
                        start: Point2 { x, y },
                        end: Point2 {
                            x,
                            y: (y - 0.15).clamp(0.0, 1.0),
                        },
                    },
                },
                adjustments: LocalAdjustmentValues::default(),
            });
        },
        cx,
    );
    mid
}

fn start_radial_gradient_mask(
    app: &mut DarkroomApp,
    x: f64,
    y: f64,
    cx: &mut Context<DarkroomApp>,
) -> String {
    let mid = format!("mask-{}", uuid::Uuid::new_v4());
    app.develop.selected_mask_id = Some(mid.clone());
    let mid_c = mid.clone();
    app.update_develop_doc(
        false,
        |doc| {
            let n = doc.local.masks.len() + 1;
            doc.local.masks.push(LocalMaskV3 {
                id: mid_c.clone(),
                name: format!("Radial {n}"),
                enabled: true,
                expression: MaskExpression::Source {
                    id: format!("{mid_c}:src"),
                    enabled: true,
                    source: MaskSource::RadialGradient {
                        center: Point2 { x, y },
                        radius_x: 0.12,
                        radius_y: 0.12,
                        rotation: 0.0,
                        feather: 0.5,
                    },
                },
                adjustments: LocalAdjustmentValues::default(),
            });
        },
        cx,
    );
    mid
}

fn place_cleanup_point(
    app: &mut DarkroomApp,
    x: f64,
    y: f64,
    cx: &mut Context<DarkroomApp>,
) -> Option<String> {
    let tool = app.develop.canvas_tool;
    let sel_id = app
        .develop
        .selected_cleanup_id
        .clone()
        .or_else(|| app.develop.doc.cleanup.components.last().map(|c| c.id().to_owned()))?;
    let cid = sel_id.clone();
    app.update_develop_doc(
        false,
        |doc| {
            if let Some(comp) = doc.cleanup.components.iter_mut().find(|c| c.id() == cid) {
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
    Some(sel_id)
}
