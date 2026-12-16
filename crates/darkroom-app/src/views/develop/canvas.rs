use darkroom_engine::image_pipeline::DETAIL_TILE_EDGE;
use darkroom_engine::v3::document::{
    BrushAutoMask, BrushStroke, CleanupComponent, CleanupEllipse, LocalAdjustmentValues,
    LocalMaskV3, MaskExpression, MaskSource, Point2, PointColorAdjustment, RepairSource,
};
use darkroom_engine::v3::propose_neutral_white_balance;
use gpui::{
    Bounds, Context, Corners, CursorStyle, Div, MouseButton, MouseDownEvent, MouseMoveEvent,
    PathBuilder, Pixels, ScrollWheelEvent, Stateful, Window, canvas, div, point, prelude::*, px,
    size,
};

use crate::state::app_state::{
    CanvasTool, CropDragHandle, DarkroomApp, DevelopDragMode, DevelopPanelMode,
    fit_image_in_viewport,
};
use crate::ui::theme::Theme;
use crate::ui::widgets::ghost_button;

fn fit_image_size(viewport: Bounds<Pixels>, img_w: f32, img_h: f32) -> (f32, f32) {
    fit_image_in_viewport(viewport, img_w, img_h, 24.0)
}

fn compute_image_rect(
    viewport: Bounds<Pixels>,
    img_w: f32,
    img_h: f32,
    zoom: f32,
    pan_px: (f32, f32),
) -> Bounds<Pixels> {
    let vw: f32 = viewport.size.width.into();
    let vh: f32 = viewport.size.height.into();
    let vx: f32 = viewport.origin.x.into();
    let vy: f32 = viewport.origin.y.into();
    let (fit_w, fit_h) = fit_image_size(viewport, img_w, img_h);
    let draw_w = fit_w * zoom;
    let draw_h = fit_h * zoom;
    let cx = vx + vw * 0.5 + pan_px.0;
    let cy = vy + vh * 0.5 + pan_px.1;
    Bounds::new(
        point(px(cx - draw_w * 0.5), px(cy - draw_h * 0.5)),
        size(px(draw_w), px(draw_h)),
    )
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

pub fn render_develop_canvas(
    app: &mut DarkroomApp,
    window: &mut Window,
    cx: &mut Context<DarkroomApp>,
) -> Stateful<Div> {
    app.develop.last_scale_factor = window.scale_factor();

    // Sample smooth 180ms cubic-bezier(0.22, 1, 0.36, 1) zoom animation at VSync
    let (zoom, pan) = if let Some(anim) = app.develop.zoom_anim {
        let (s, p, done) = anim.sample();
        if done {
            app.develop.zoom_anim = None;
            (app.develop.zoom, app.develop.pan)
        } else {
            window.request_animation_frame();
            (s, p)
        }
    } else {
        (app.develop.zoom, app.develop.pan)
    };

    let show_before = app.develop.show_before;
    let display_image = if show_before {
        app.develop
            .before_image
            .clone()
            .or_else(|| app.develop.preview_image.clone())
    } else {
        app.develop.preview_image.clone()
    };
    let detail_tiles = app.develop.detail_tiles.clone();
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
    let full_dims = app.develop_full_dims();
    let img_dims = app.develop_preview_dims();
    let actual_scale = app.develop_actual_scale();
    let is_zoomed = zoom > 1.01;
    let is_panning = app.develop.is_panning;

    let cursor_style = if panel_mode == DevelopPanelMode::Crop {
        let active_handle = match &app.develop.drag_mode {
            Some(DevelopDragMode::Crop { handle, .. }) => Some((*handle, true)),
            _ => app.develop.hovered_crop_handle.map(|h| (h, false)),
        };
        match active_handle {
            Some((CropDragHandle::NW | CropDragHandle::SE, _)) => {
                CursorStyle::ResizeUpLeftDownRight
            }
            Some((CropDragHandle::NE | CropDragHandle::SW, _)) => {
                CursorStyle::ResizeUpRightDownLeft
            }
            Some((CropDragHandle::N | CropDragHandle::S, _)) => CursorStyle::ResizeUpDown,
            Some((CropDragHandle::E | CropDragHandle::W, _)) => CursorStyle::ResizeLeftRight,
            Some((CropDragHandle::Move, true)) => CursorStyle::ClosedHand,
            Some((CropDragHandle::Move, false)) => CursorStyle::OpenHand,
            None => CursorStyle::Arrow,
        }
    } else if canvas_tool != CanvasTool::None
        || matches!(
            panel_mode,
            DevelopPanelMode::Masking | DevelopPanelMode::Cleanup
        )
    {
        CursorStyle::Crosshair
    } else if is_panning {
        CursorStyle::ClosedHand
    } else if is_zoomed {
        CursorStyle::OpenHand
    } else {
        CursorStyle::Arrow
    };

    let perf_label = if app.develop.last_render_ms > 0.0 {
        format!(
            "{} {:.1} ms",
            if app.develop.last_used_gpu { "GPU" } else { "CPU" },
            app.develop.last_render_ms
        )
    } else {
        String::new()
    };
    let zoom_pct_label = if is_zoomed {
        format!("{:.0}%", (zoom / actual_scale.max(0.01) * 100.0).round())
    } else {
        String::new()
    };

    let entity_vp = cx.entity().clone();

    div()
        .id("develop-canvas-viewport")
        .flex_1()
        .min_h_0()
        .w_full()
        .bg(Theme::bg())
        .relative()
        .overflow_hidden()
        .cursor(cursor_style)
        // Direct cursor-anchored exponential wheel zoom matching Tauri DevelopCanvas.tsx
        .on_scroll_wheel(cx.listener(move |this, ev: &ScrollWheelEvent, _window, cx| {
            if this.develop.panel_mode == DevelopPanelMode::Masking
                && this.develop.canvas_tool == CanvasTool::MaskBrush
            {
                return;
            }
            if this.develop.is_panning || this.develop.preview_image.is_none() {
                return;
            }
            let dy: f32 = ev.delta.pixel_delta(px(16.0)).y.into();
            if dy.abs() < 1e-4 {
                return;
            }
            // Take over seamlessly from any in-flight zoom animation
            let (cur_zoom, cur_pan) = this.develop_current_transform();
            this.develop.zoom_anim = None;

            let delta = dy.clamp(-100.0, 100.0);
            // In GPUI pixel_delta.y > 0 is scroll up (zoom in), < 0 is scroll down (zoom out)
            let factor = (delta * 0.002).exp();
            let max_s = this.develop_max_scale();
            let new_zoom = (cur_zoom * factor).clamp(1.0, max_s);

            if new_zoom <= 1.005 {
                this.develop.zoom = 1.0;
                this.develop.pan = (0.0, 0.0);
                this.develop.zoom_gen = this.develop.zoom_gen.wrapping_add(1);
            } else {
                let next_pan = if let Some(vp) = this.develop.last_viewport {
                    let vx: f32 = vp.origin.x.into();
                    let vy: f32 = vp.origin.y.into();
                    let vw: f32 = vp.size.width.into();
                    let vh: f32 = vp.size.height.into();
                    let mx: f32 = ev.position.x.into();
                    let my: f32 = ev.position.y.into();
                    let px_rel = mx - (vx + vw * 0.5);
                    let py_rel = my - (vy + vh * 0.5);
                    let ratio = new_zoom / cur_zoom.max(1e-4);
                    let ox = px_rel - (px_rel - cur_pan.0) * ratio;
                    let oy = py_rel - (py_rel - cur_pan.1) * ratio;
                    this.clamp_develop_pan((ox, oy), new_zoom)
                } else {
                    cur_pan
                };
                this.develop.zoom = new_zoom;
                this.develop.pan = next_pan;
                this.schedule_detail_tiles_debounced(120, cx);
            }
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _window, cx| {
                this.clipboard_popover = None;
                let Some(vp) = this.develop.last_viewport else {
                    return;
                };
                let (cur_zoom, cur_pan) = this.develop_current_transform();
                let cur_img_dims = this.develop_preview_dims();
                let rect = compute_image_rect(vp, cur_img_dims.0, cur_img_dims.1, cur_zoom, cur_pan);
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
                        this.develop.drag_mode = Some(DevelopDragMode::Crop {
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
                        this.develop.drag_mode = Some(DevelopDragMode::BrushStroke { mask_id: mid });
                        return;
                    }
                    CanvasTool::MaskLinear => {
                        let mid = start_linear_gradient_mask(this, nx, 1.0 - ny, cx);
                        this.develop.drag_mode =
                            Some(DevelopDragMode::LinearGradient { mask_id: mid });
                        return;
                    }
                    CanvasTool::MaskRadial => {
                        let mid = start_radial_gradient_mask(this, nx, 1.0 - ny, cx);
                        this.develop.drag_mode = Some(DevelopDragMode::RadialGradient {
                            mask_id: mid,
                            center: (nx, 1.0 - ny),
                        });
                        return;
                    }
                    CanvasTool::CleanupTarget | CanvasTool::CleanupSource => {
                        let is_src = this.develop.canvas_tool == CanvasTool::CleanupSource;
                        if let Some(cid) = place_cleanup_point(this, nx, 1.0 - ny, cx) {
                            this.develop.drag_mode = Some(DevelopDragMode::CleanupDrag {
                                comp_id: cid,
                                is_source: is_src,
                                center: (nx, 1.0 - ny),
                            });
                        }
                        return;
                    }
                    CanvasTool::None => {}
                }

                // Ignore clicks outside the displayed photo bounds (matching DevelopCanvas.tsx)
                if px_x < rx || px_x > rx + rw || px_y < ry || px_y > ry + rh {
                    return;
                }
                if is_tool_mode || this.develop.preview_image.is_none() {
                    return;
                }

                // Tauri single-click zoom behavior:
                // - From Fit: immediately animate 180ms to 100% centered on the clicked point;
                //   dragging > 4px seamlessly transitions into live panning.
                // - While zoomed: dragging > 4px pans live; releasing without drag animates back to Fit.
                let started_at_fit = cur_zoom <= 1.01;
                if started_at_fit {
                    let target_scale = this.develop_actual_scale();
                    let (fit_w, fit_h) = fit_image_size(vp, cur_img_dims.0, cur_img_dims.1);
                    let pos_x = ((px_x - rx) / rw.max(1.0)).clamp(0.0, 1.0);
                    let pos_y = ((px_y - ry) / rh.max(1.0)).clamp(0.0, 1.0);
                    let raw_pan = (
                        -(pos_x - 0.5) * fit_w * target_scale,
                        -(pos_y - 0.5) * fit_h * target_scale,
                    );
                    let target_pan = this.clamp_develop_pan(raw_pan, target_scale);
                    this.start_develop_zoom_anim(target_scale, target_pan, cx);
                    this.develop.is_panning = false;
                    this.develop.drag_mode = Some(DevelopDragMode::ZoomOrPan {
                        start: ev.position,
                        base_pan: target_pan,
                        scale: target_scale,
                        started_at_fit: true,
                        moved: false,
                    });
                } else {
                    this.develop.zoom = cur_zoom;
                    this.develop.pan = cur_pan;
                    this.develop.zoom_anim = None;
                    this.develop.is_panning = true;
                    this.develop.drag_mode = Some(DevelopDragMode::ZoomOrPan {
                        start: ev.position,
                        base_pan: cur_pan,
                        scale: cur_zoom,
                        started_at_fit: false,
                        moved: false,
                    });
                    cx.notify();
                }
            }),
        )
        .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _window, cx| {
            let Some(vp) = this.develop.last_viewport else {
                return;
            };
            let cur_img_dims = this.develop_preview_dims();
            let (cur_zoom, cur_pan) = this.develop_current_transform();
            let rect = compute_image_rect(vp, cur_img_dims.0, cur_img_dims.1, cur_zoom, cur_pan);
            let rx: f32 = rect.origin.x.into();
            let ry: f32 = rect.origin.y.into();
            let rw: f32 = rect.size.width.into();
            let rh: f32 = rect.size.height.into();
            let px_x: f32 = ev.position.x.into();
            let px_y: f32 = ev.position.y.into();
            let nx = ((px_x - rx) / rw.max(1.0)).clamp(0.0, 1.0) as f64;
            let ny = ((px_y - ry) / rh.max(1.0)).clamp(0.0, 1.0) as f64;

            let Some(mode) = this.develop.drag_mode.clone() else {
                // Track hovered Crop handle for Lightroom-style directional resize/hand cursors
                if this.develop.panel_mode == DevelopPanelMode::Crop {
                    let c = &this.develop.doc.geometry.crop;
                    let inside_img = px_x >= rx && px_x <= rx + rw && px_y >= ry && px_y <= ry + rh;
                    let next_hover = if inside_img {
                        hit_test_crop_handle(nx, ny, c.x, c.y, c.width, c.height)
                    } else {
                        None
                    };
                    if this.develop.hovered_crop_handle != next_hover {
                        this.develop.hovered_crop_handle = next_hover;
                        cx.notify();
                    }
                }
                return;
            };
            if !ev.dragging() {
                if let Some(m) = this.develop.drag_mode.take() {
                    this.develop.is_panning = false;
                    finish_canvas_drag(this, m, cx);
                }
                return;
            }

            match mode {
                DevelopDragMode::ZoomOrPan {
                    start,
                    base_pan,
                    scale,
                    started_at_fit,
                    mut moved,
                } => {
                    let dx: f32 = (ev.position.x - start.x).into();
                    let dy: f32 = (ev.position.y - start.y).into();
                    if !moved && dx.hypot(dy) > 4.0 {
                        moved = true;
                        this.develop.zoom_anim = None;
                        this.develop.is_panning = true;
                        this.develop.drag_mode = Some(DevelopDragMode::ZoomOrPan {
                            start,
                            base_pan,
                            scale,
                            started_at_fit,
                            moved: true,
                        });
                    }
                    if !moved {
                        return;
                    }
                    this.develop.zoom = scale;
                    this.develop.pan =
                        this.clamp_develop_pan((base_pan.0 + dx, base_pan.1 + dy), scale);
                    cx.notify();
                }
                DevelopDragMode::Crop {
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
                        && let Some(target_ar) = target_crop_aspect(this, cur_img_dims)
                    {
                        let img_ar = (cur_img_dims.0 / cur_img_dims.1.max(1.0)) as f64;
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
                DevelopDragMode::BrushStroke { mask_id } => {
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
                DevelopDragMode::LinearGradient { mask_id } => {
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
                DevelopDragMode::RadialGradient { mask_id, center } => {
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
                DevelopDragMode::CleanupDrag {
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
                                    CleanupComponent::RedEye { bounds: eb, .. } => {
                                        eb.radius_x = rx_n.max(0.015);
                                        eb.radius_y = ry_n.max(0.015);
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
                this.develop.is_panning = false;
                if let Some(mode) = this.develop.drag_mode.take() {
                    finish_canvas_drag(this, mode, cx);
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.develop.is_panning = false;
                if let Some(mode) = this.develop.drag_mode.take() {
                    finish_canvas_drag(this, mode, cx);
                }
            }),
        )
        // GPU Image + 1:1 Detail Tiles + Interactive Overlay Canvas
        .child(
            canvas(
                move |bounds, _window, cx| {
                    entity_vp.update(cx, |this, _| {
                        this.develop.last_viewport = Some(bounds);
                    });
                },
                move |bounds, _, window, _cx| {
                    let rect = compute_image_rect(bounds, img_dims.0, img_dims.1, zoom, pan);
                    if let Some(ri) = &display_image {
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
                    // Sharp 1:1 full-resolution detail tiles over preview when zoomed (hidden during Before)
                    if zoom > 1.05
                        && !show_before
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
            let at_actual = is_zoomed && (zoom - actual_scale).abs() / actual_scale.max(1.0) < 0.08;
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
                    .cursor_default()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
                                this.step_develop_zoom(-1.0, cx);
                            },
                        )),
                    )
                    .child(
                        ghost_button("zoom-fit-btn", "Fit", !is_zoomed).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.fit_develop_zoom(cx);
                            },
                        )),
                    )
                    .when(!zoom_pct_label.is_empty(), |el| {
                        el.child(
                            div()
                                .px(px(4.0))
                                .text_size(px(10.5))
                                .font_family(Theme::mono_font())
                                .text_color(Theme::text_muted())
                                .child(zoom_pct_label),
                        )
                    })
                    .child(
                        ghost_button("zoom-in-btn", "+", false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.step_develop_zoom(1.0, cx);
                            },
                        )),
                    )
                    .child(
                        ghost_button("zoom-100-btn", "100%", at_actual).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.actual_develop_zoom(cx);
                            },
                        )),
                    )
                    .child(
                        ghost_button("before-btn", "Before · \\", show_before)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.develop.show_before = true;
                                    if this.develop.before_image.is_none() {
                                        this.schedule_before_preview_render(cx);
                                    }
                                    cx.notify();
                                }),
                            )
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    if this.develop.show_before {
                                        this.develop.show_before = false;
                                        cx.notify();
                                    }
                                }),
                            )
                            .on_mouse_up_out(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    if this.develop.show_before {
                                        this.develop.show_before = false;
                                        cx.notify();
                                    }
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
                            .cursor_default()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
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
    mode: DevelopDragMode,
    cx: &mut Context<DarkroomApp>,
) {
    match mode {
        DevelopDragMode::ZoomOrPan {
            started_at_fit,
            moved,
            ..
        } => {
            if !started_at_fit && !moved {
                // Single-click while zoomed: animate smoothly back to Fit
                app.fit_develop_zoom(cx);
            } else if moved {
                app.schedule_detail_tiles_debounced(80, cx);
                cx.notify();
            } else {
                cx.notify();
            }
        }
        DevelopDragMode::Crop { .. } => {
            app.update_develop_doc(true, |_| {}, cx);
        }
        DevelopDragMode::BrushStroke { .. } => {
            app.update_develop_doc(true, |_| {}, cx);
        }
        DevelopDragMode::LinearGradient { .. } | DevelopDragMode::RadialGradient { .. } => {
            app.develop.canvas_tool = CanvasTool::None;
            app.update_develop_doc(true, |_| {}, cx);
        }
        DevelopDragMode::CleanupDrag { .. } => {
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
