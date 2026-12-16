use gpui::{
    Bounds, Context, Corners, CursorStyle, Div, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, ScrollWheelEvent, Window, canvas, div, point, prelude::*, px, size,
};

use crate::state::app_state::{
    AppRoute, CompareDragState, ComparePane, DarkroomApp, ZoomAnimation, clamp_pan_px,
    fit_image_in_viewport,
};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{COLOR_LABELS, Theme};
use crate::ui::widgets::{divider_v, ghost_button, outline_button, secondary_button};

fn compute_pane_rect(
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
    let (fit_w, fit_h) = fit_image_in_viewport(viewport, img_w, img_h, 16.0);
    let draw_w = fit_w * zoom;
    let draw_h = fit_h * zoom;
    let cx = vx + vw * 0.5 + pan_px.0;
    let cy = vy + vh * 0.5 + pan_px.1;
    Bounds::new(
        point(px(cx - draw_w * 0.5), px(cy - draw_h * 0.5)),
        size(px(draw_w), px(draw_h)),
    )
}

fn clamp_compare_pane_pan(
    viewport: Option<Bounds<Pixels>>,
    img_dims: (f32, f32),
    pan: (f32, f32),
    scale: f32,
) -> (f32, f32) {
    let Some(vp) = viewport else {
        return if scale <= 1.001 { (0.0, 0.0) } else { pan };
    };
    let (fit_w, fit_h) = fit_image_in_viewport(vp, img_dims.0, img_dims.1, 16.0);
    let vw: f32 = vp.size.width.into();
    let vh: f32 = vp.size.height.into();
    clamp_pan_px(pan, scale, fit_w, fit_h, vw, vh)
}

fn animate_compare_zoom(
    app: &mut DarkroomApp,
    pane: ComparePane,
    to_scale: f32,
    to_pan: (f32, f32),
    img_dims: (f32, f32),
    cx: &mut Context<DarkroomApp>,
) {
    let linked = app.view_settings.linked_compare;
    let apply_one = |z: &mut f32,
                     p: &mut (f32, f32),
                     anim: &mut Option<ZoomAnimation>,
                     vp: Option<Bounds<Pixels>>,
                     dims: (f32, f32)| {
        let (from_s, from_p) = anim.map(|a| {
            let (s, pan, _) = a.sample();
            (s, pan)
        }).unwrap_or((*z, *p));
        let clamped_s = if to_scale <= 1.005 { 1.0 } else { to_scale.clamp(1.0, 8.0) };
        let clamped_p = clamp_compare_pane_pan(vp, dims, to_pan, clamped_s);
        *z = clamped_s;
        *p = clamped_p;
        *anim = Some(ZoomAnimation::new(from_s, from_p, clamped_s, clamped_p));
    };

    if linked {
        app.compare.zoom = if to_scale <= 1.005 { 1.0 } else { to_scale.clamp(1.0, 8.0) };
        let sel_dims = app
            .compare
            .select_image
            .as_ref()
            .map(|ri| {
                let sz = ri.size(0);
                (sz.width.0 as f32, sz.height.0 as f32)
            })
            .unwrap_or(img_dims);
        let cand_dims = app
            .compare
            .candidate_image
            .as_ref()
            .map(|ri| {
                let sz = ri.size(0);
                (sz.width.0 as f32, sz.height.0 as f32)
            })
            .unwrap_or(img_dims);
        let svp = app.compare.select_viewport;
        let cvp = app.compare.candidate_viewport;
        apply_one(
            &mut app.compare.select_zoom,
            &mut app.compare.pan_select,
            &mut app.compare.select_zoom_anim,
            svp,
            sel_dims,
        );
        apply_one(
            &mut app.compare.candidate_zoom,
            &mut app.compare.pan_candidate,
            &mut app.compare.candidate_zoom_anim,
            cvp,
            cand_dims,
        );
    } else {
        match pane {
            ComparePane::Select => {
                let svp = app.compare.select_viewport;
                apply_one(
                    &mut app.compare.select_zoom,
                    &mut app.compare.pan_select,
                    &mut app.compare.select_zoom_anim,
                    svp,
                    img_dims,
                );
            }
            ComparePane::Candidate => {
                let cvp = app.compare.candidate_viewport;
                apply_one(
                    &mut app.compare.candidate_zoom,
                    &mut app.compare.pan_candidate,
                    &mut app.compare.candidate_zoom_anim,
                    cvp,
                    img_dims,
                );
            }
        }
    }
    cx.notify();
}

pub fn render_compare_view(
    app: &mut DarkroomApp,
    window: &mut Window,
    cx: &mut Context<DarkroomApp>,
) -> Div {
    let (select_zoom, pan_select) = if let Some(anim) = app.compare.select_zoom_anim {
        let (s, p, done) = anim.sample();
        if done {
            app.compare.select_zoom_anim = None;
            (app.compare.select_zoom, app.compare.pan_select)
        } else {
            window.request_animation_frame();
            (s, p)
        }
    } else {
        (app.compare.select_zoom, app.compare.pan_select)
    };
    let (candidate_zoom, pan_candidate) = if let Some(anim) = app.compare.candidate_zoom_anim {
        let (s, p, done) = anim.sample();
        if done {
            app.compare.candidate_zoom_anim = None;
            (app.compare.candidate_zoom, app.compare.pan_candidate)
        } else {
            window.request_animation_frame();
            (s, p)
        }
    } else {
        (app.compare.candidate_zoom, app.compare.pan_candidate)
    };
    let (select_id, candidate_id, ordered_ids, active_pane) = match &app.route {
        AppRoute::Compare {
            select_id,
            candidate_id,
            ordered_ids,
            active_pane,
        } => (
            select_id.clone(),
            candidate_id.clone(),
            ordered_ids.clone(),
            *active_pane,
        ),
        _ => return div(),
    };

    let active_id = match active_pane {
        ComparePane::Select => select_id.clone(),
        ComparePane::Candidate => candidate_id.clone(),
    };
    let meta = app
        .entry_metadata
        .get(&active_id)
        .cloned()
        .unwrap_or_default();
    let linked = app.view_settings.linked_compare;
    let active_zoom = match active_pane {
        ComparePane::Select => select_zoom,
        ComparePane::Candidate => candidate_zoom,
    };

    let candidates: Vec<String> = ordered_ids
        .iter()
        .filter(|id| *id != &select_id)
        .cloned()
        .collect();
    let cand_pos = candidates
        .iter()
        .position(|id| id == &candidate_id)
        .unwrap_or(0);
    let cand_total = candidates.len();

    let sel_entry = app.entry_by_id(&select_id);
    let cand_entry = app.entry_by_id(&candidate_id);
    let missing_pair = sel_entry.is_none() || cand_entry.is_none();

    let sel_name = sel_entry
        .map(|e| e.label().to_owned())
        .unwrap_or_else(|| select_id.clone());
    let sel_rel = sel_entry
        .map(|e| e.relative_path.clone())
        .unwrap_or_default();
    let cand_name = cand_entry
        .map(|e| e.label().to_owned())
        .unwrap_or_else(|| candidate_id.clone());
    let cand_rel = cand_entry
        .map(|e| e.relative_path.clone())
        .unwrap_or_default();

    let act_p = active_id.clone();
    let act_x = active_id.clone();
    let cur_rating = meta.rating;

    let sel_prev = select_id.clone();
    let ord_prev = ordered_ids.clone();
    let cands_prev = candidates.clone();
    let sel_next = select_id.clone();
    let ord_next = ordered_ids.clone();
    let cands_next = candidates.clone();
    let return_dev = app.compare.return_to_develop_id.clone();

    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(Theme::toolbar())
        // 56px Header Bar
        .child(
            div()
                .h(px(56.0))
                .w_full()
                .flex_shrink_0()
                .px(px(16.0))
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .id("cmp-back")
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .hover(|s| s.bg(Theme::panel_hover()))
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .text_size(px(12.0))
                        .text_color(Theme::text_muted())
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(dev_id) = return_dev.clone() {
                                this.compare.return_to_develop_id = None;
                                this.open_in_develop(dev_id, None, cx);
                            } else {
                                this.route = AppRoute::Library;
                                cx.notify();
                            }
                        }))
                        .child(icon(IconName::ChevronLeft, 14.0, Theme::text_muted()))
                        .child(if app.compare.return_to_develop_id.is_some() {
                            "Develop"
                        } else {
                            "Library"
                        }),
                )
                .child(divider_v())
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text())
                        .child("Compare"),
                )
                .child(divider_v())
                // Active pane curation controls (Pick / Red Reject / Accent Blue Stars / Swatches)
                .child(
                    div()
                        .id("cmp-pick")
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .bg(if meta.pick == "pick" {
                            Theme::pick_bg()
                        } else {
                            Theme::toolbar()
                        })
                        .text_color(if meta.pick == "pick" {
                            Theme::pick_text()
                        } else {
                            Theme::text_muted()
                        })
                        .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                        .text_size(px(11.0))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.apply_curation_patch(vec![act_p.clone()], Some("pick"), None, None, cx);
                        }))
                        .child("Pick P"),
                )
                .child(
                    div()
                        .id("cmp-rej")
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .bg(if meta.pick == "reject" {
                            Theme::red_bg()
                        } else {
                            Theme::toolbar()
                        })
                        .text_color(if meta.pick == "reject" {
                            Theme::red_text()
                        } else {
                            Theme::text_muted()
                        })
                        .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                        .text_size(px(11.0))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.apply_curation_patch(vec![act_x.clone()], Some("reject"), None, None, cx);
                        }))
                        .child("Reject X"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .children((1u8..=5).map(|star| {
                            let a = active_id.clone();
                            let filled = cur_rating >= star;
                            div()
                                .id(gpui::ElementId::Name(format!("cmp-st-{star}").into()))
                                .px(px(2.0))
                                .text_size(px(14.0))
                                .text_color(if filled {
                                    Theme::accent()
                                } else {
                                    Theme::text_faint()
                                })
                                .hover(|s| s.text_color(Theme::accent()))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let next = if cur_rating == star { 0 } else { star };
                                    this.apply_curation_patch(vec![a.clone()], None, Some(next), None, cx);
                                }))
                                .child("★")
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .children(COLOR_LABELS.into_iter().map(|lbl| {
                            let active = meta.color_label.as_deref() == Some(lbl);
                            div()
                                .id(gpui::ElementId::Name(format!("cmp-lbl-{lbl}").into()))
                                .w(px(14.0))
                                .h(px(14.0))
                                .rounded(px(3.0))
                                .bg(Theme::color_label(lbl))
                                .border_2()
                                .border_color(if active { Theme::text() } else { Theme::toolbar() })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_color_label(lbl, cx);
                                }))
                        })),
                )
                .child(div().flex_1())
                // Right-aligned Link toggle + Fit | 100% segmented pill
                .child(
                    outline_button(
                        "cmp-link",
                        if linked { "Linked" } else { "Independent" },
                    )
                    .when(linked, |el| {
                        el.border_color(Theme::accent()).text_color(Theme::accent())
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.view_settings.linked_compare = !this.view_settings.linked_compare;
                        if this.view_settings.linked_compare {
                            let z = this.compare.select_zoom.max(this.compare.candidate_zoom);
                            this.compare.select_zoom = z;
                            this.compare.candidate_zoom = z;
                            this.compare.pan_candidate = this.compare.pan_select;
                        }
                        this.persist_view_settings();
                        cx.notify();
                    })),
                )
                .child(
                    div()
                        .flex()
                        .rounded(px(6.0))
                        .bg(Theme::panel_raised())
                        .border_1()
                        .border_color(Theme::border_subtle())
                        .p(px(2.0))
                        .gap(px(2.0))
                        .child(
                            ghost_button("cmp-fit", "Fit", active_zoom <= 1.05).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    animate_compare_zoom(
                                        this,
                                        active_pane,
                                        1.0,
                                        (0.0, 0.0),
                                        (1600.0, 1067.0),
                                        cx,
                                    );
                                }),
                            ),
                        )
                        .child(
                            ghost_button("cmp-100", "100%", active_zoom > 1.05).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    animate_compare_zoom(
                                        this,
                                        active_pane,
                                        2.5,
                                        (0.0, 0.0),
                                        (1600.0, 1067.0),
                                        cx,
                                    );
                                }),
                            ),
                        ),
                ),
        )
        // Main 2-Column Split Panes (or empty-pair guard)
        .child(if missing_pair {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .bg(Theme::bg())
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(Theme::text_muted())
                        .child("Select two photos in the Library to compare side by side."),
                )
                .child(
                    secondary_button("cmp-empty-back", "Return to Library").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.route = AppRoute::Library;
                            cx.notify();
                        },
                    )),
                )
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .gap(px(2.0))
                .bg(Theme::border_subtle())
                .child(render_compare_pane(
                    "Select",
                    sel_name,
                    sel_rel,
                    app.compare.select_image.clone(),
                    app.compare.select_error.clone(),
                    select_zoom,
                    pan_select,
                    app.compare.is_panning,
                    active_pane == ComparePane::Select,
                    ComparePane::Select,
                    cx,
                ))
                .child(render_compare_pane(
                    "Candidate",
                    cand_name,
                    cand_rel,
                    app.compare.candidate_image.clone(),
                    app.compare.candidate_error.clone(),
                    candidate_zoom,
                    pan_candidate,
                    app.compare.is_panning,
                    active_pane == ComparePane::Candidate,
                    ComparePane::Candidate,
                    cx,
                ))
                .into_any_element()
        })
        // 48px Centered Footer with wrapping candidate navigation
        .child(
            div()
                .h(px(48.0))
                .w_full()
                .flex_shrink_0()
                .px(px(16.0))
                .border_t_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .justify_center()
                .gap(px(14.0))
                .child(
                    outline_button("cmp-prev-cand", "← Previous candidate")
                        .when(cand_total <= 1, |el| el.opacity(0.4))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if cands_prev.len() > 1 {
                                let prev_idx = (cand_pos + cands_prev.len() - 1) % cands_prev.len();
                                let next_cand = cands_prev[prev_idx].clone();
                                this.open_compare(
                                    sel_prev.clone(),
                                    next_cand,
                                    ord_prev.clone(),
                                    active_pane,
                                    cx,
                                );
                            }
                        })),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_family(Theme::mono_font())
                        .text_color(Theme::text_muted())
                        .child(format!(
                            "Candidate {} / {}",
                            cand_pos + 1,
                            cand_total.max(1)
                        )),
                )
                .child(
                    outline_button("cmp-next-cand", "Next candidate →")
                        .when(cand_total <= 1, |el| el.opacity(0.4))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if cands_next.len() > 1 {
                                let next_idx = (cand_pos + 1) % cands_next.len();
                                let next_cand = cands_next[next_idx].clone();
                                this.open_compare(
                                    sel_next.clone(),
                                    next_cand,
                                    ord_next.clone(),
                                    active_pane,
                                    cx,
                                );
                            }
                        })),
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_compare_pane(
    badge: &'static str,
    name: String,
    relative_path: String,
    image: Option<std::sync::Arc<gpui::RenderImage>>,
    error: Option<String>,
    zoom: f32,
    pan: (f32, f32),
    is_panning: bool,
    active: bool,
    pane: ComparePane,
    cx: &mut Context<DarkroomApp>,
) -> gpui::Stateful<Div> {
    let img_dims = image
        .as_ref()
        .map(|ri| {
            let sz = ri.size(0);
            (sz.width.0 as f32, sz.height.0 as f32)
        })
        .unwrap_or((1600.0, 1067.0));
    let entity_vp = cx.entity().clone();
    let cursor_style = if is_panning {
        CursorStyle::ClosedHand
    } else if zoom > 1.01 {
        CursorStyle::OpenHand
    } else {
        CursorStyle::PointingHand
    };

    div()
        .id(gpui::ElementId::Name(format!("cmp-pane-{badge}").into()))
        .flex_1()
        .h_full()
        .bg(Theme::bg())
        .border_2()
        .border_color(if active { Theme::accent() } else { Theme::bg() })
        .flex()
        .flex_col()
        .overflow_hidden()
        .relative()
        .cursor(cursor_style)
        .on_scroll_wheel(cx.listener(move |this, ev: &ScrollWheelEvent, _, cx| {
            let dy: f32 = ev.delta.pixel_delta(px(16.0)).y.into();
            if dy.abs() < 1e-4 {
                return;
            }
            let (cur_z, cur_p, vp) = match pane {
                ComparePane::Select => {
                    this.compare.select_zoom_anim = None;
                    (
                        this.compare.select_zoom,
                        this.compare.pan_select,
                        this.compare.select_viewport,
                    )
                }
                ComparePane::Candidate => {
                    this.compare.candidate_zoom_anim = None;
                    (
                        this.compare.candidate_zoom,
                        this.compare.pan_candidate,
                        this.compare.candidate_viewport,
                    )
                }
            };
            let factor = (dy.clamp(-100.0, 100.0) * 0.002).exp();
            let new_z = (cur_z * factor).clamp(1.0, 8.0);
            let next_pan = if new_z <= 1.005 {
                (0.0, 0.0)
            } else if let Some(vp) = vp {
                let vx: f32 = vp.origin.x.into();
                let vy: f32 = vp.origin.y.into();
                let vw: f32 = vp.size.width.into();
                let vh: f32 = vp.size.height.into();
                let mx: f32 = ev.position.x.into();
                let my: f32 = ev.position.y.into();
                let px_rel = mx - (vx + vw * 0.5);
                let py_rel = my - (vy + vh * 0.5);
                let ratio = new_z / cur_z.max(1e-4);
                let ox = px_rel - (px_rel - cur_p.0) * ratio;
                let oy = py_rel - (py_rel - cur_p.1) * ratio;
                clamp_compare_pane_pan(Some(vp), img_dims, (ox, oy), new_z)
            } else {
                cur_p
            };
            let snapped_z = if new_z <= 1.005 { 1.0 } else { new_z };
            if this.view_settings.linked_compare {
                this.compare.select_zoom_anim = None;
                this.compare.candidate_zoom_anim = None;
                this.compare.zoom = snapped_z;
                this.compare.select_zoom = snapped_z;
                this.compare.candidate_zoom = snapped_z;
                this.compare.pan_select = next_pan;
                this.compare.pan_candidate = next_pan;
            } else {
                match pane {
                    ComparePane::Select => {
                        this.compare.select_zoom = snapped_z;
                        this.compare.pan_select = next_pan;
                    }
                    ComparePane::Candidate => {
                        this.compare.candidate_zoom = snapped_z;
                        this.compare.pan_candidate = next_pan;
                    }
                }
            }
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                if let AppRoute::Compare { active_pane, .. } = &mut this.route {
                    *active_pane = pane;
                }
                let (cur_z, cur_p, vp) = match pane {
                    ComparePane::Select => (
                        this.compare.select_zoom,
                        this.compare.pan_select,
                        this.compare.select_viewport,
                    ),
                    ComparePane::Candidate => (
                        this.compare.candidate_zoom,
                        this.compare.pan_candidate,
                        this.compare.candidate_viewport,
                    ),
                };
                let started_at_fit = cur_z <= 1.01;
                if started_at_fit {
                    let target_scale = 2.5f32;
                    let target_pan = if let Some(vp) = vp {
                        let rect = compute_pane_rect(vp, img_dims.0, img_dims.1, 1.0, (0.0, 0.0));
                        let rx: f32 = rect.origin.x.into();
                        let ry: f32 = rect.origin.y.into();
                        let rw: f32 = rect.size.width.into();
                        let rh: f32 = rect.size.height.into();
                        let px_x: f32 = ev.position.x.into();
                        let px_y: f32 = ev.position.y.into();
                        let pos_x = ((px_x - rx) / rw.max(1.0)).clamp(0.0, 1.0);
                        let pos_y = ((px_y - ry) / rh.max(1.0)).clamp(0.0, 1.0);
                        let (fit_w, fit_h) = fit_image_in_viewport(vp, img_dims.0, img_dims.1, 16.0);
                        let raw = (
                            -(pos_x - 0.5) * fit_w * target_scale,
                            -(pos_y - 0.5) * fit_h * target_scale,
                        );
                        clamp_compare_pane_pan(Some(vp), img_dims, raw, target_scale)
                    } else {
                        (0.0, 0.0)
                    };
                    animate_compare_zoom(this, pane, target_scale, target_pan, img_dims, cx);
                    this.compare.is_panning = false;
                    this.compare.drag_state = Some(CompareDragState {
                        pane,
                        start: ev.position,
                        base_pan: target_pan,
                        scale: target_scale,
                        started_at_fit: true,
                        moved: false,
                    });
                } else {
                    this.compare.select_zoom_anim = None;
                    this.compare.candidate_zoom_anim = None;
                    this.compare.is_panning = true;
                    this.compare.drag_state = Some(CompareDragState {
                        pane,
                        start: ev.position,
                        base_pan: cur_p,
                        scale: cur_z,
                        started_at_fit: false,
                        moved: false,
                    });
                    cx.notify();
                }
            }),
        )
        .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
            let Some(mut drag) = this.compare.drag_state else {
                return;
            };
            if drag.pane != pane {
                return;
            }
            if !ev.dragging() {
                this.compare.drag_state = None;
                this.compare.is_panning = false;
                return;
            }
            let dx: f32 = (ev.position.x - drag.start.x).into();
            let dy: f32 = (ev.position.y - drag.start.y).into();
            if !drag.moved && dx.hypot(dy) > 4.0 {
                drag.moved = true;
                this.compare.select_zoom_anim = None;
                this.compare.candidate_zoom_anim = None;
                this.compare.is_panning = true;
                this.compare.drag_state = Some(drag);
            }
            if !drag.moved {
                return;
            }
            let vp = match pane {
                ComparePane::Select => this.compare.select_viewport,
                ComparePane::Candidate => this.compare.candidate_viewport,
            };
            let next_pan = clamp_compare_pane_pan(
                vp,
                img_dims,
                (drag.base_pan.0 + dx, drag.base_pan.1 + dy),
                drag.scale,
            );
            if this.view_settings.linked_compare {
                this.compare.pan_select = next_pan;
                this.compare.pan_candidate = next_pan;
            } else {
                match pane {
                    ComparePane::Select => this.compare.pan_select = next_pan,
                    ComparePane::Candidate => this.compare.pan_candidate = next_pan,
                }
            }
            cx.notify();
        }))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.compare.is_panning = false;
                if let Some(drag) = this.compare.drag_state.take()
                    && drag.pane == pane
                    && !drag.started_at_fit
                    && !drag.moved
                {
                    animate_compare_zoom(this, pane, 1.0, (0.0, 0.0), img_dims, cx);
                } else {
                    cx.notify();
                }
            }),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.compare.is_panning = false;
                this.compare.drag_state = None;
                cx.notify();
            }),
        )
        // Translucent Pane Header with badge + name + relativePath
        .child(
            div()
                .h(px(40.0))
                .px(px(12.0))
                .bg(Theme::badge_scrim())
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .cursor_default()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .min_w_0()
                        .child(
                            div()
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .bg(if active {
                                    Theme::selection()
                                } else {
                                    Theme::panel_raised()
                                })
                                .text_size(px(10.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(if active {
                                    Theme::accent()
                                } else {
                                    Theme::text_dim()
                                })
                                .flex_shrink_0()
                                .child(badge),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(Theme::text())
                                .truncate()
                                .child(name),
                        )
                        .when(!relative_path.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_size(px(10.5))
                                    .font_family(Theme::mono_font())
                                    .text_color(Theme::text_faint())
                                    .truncate()
                                    .child(relative_path),
                            )
                        }),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_family(Theme::mono_font())
                        .text_color(Theme::text_faint())
                        .flex_shrink_0()
                        .child(if zoom <= 1.05 { "Fit" } else { "100%" }),
                ),
        )
        // GPU Zoomable & Pannable Viewport
        .child(
            div()
                .flex_1()
                .min_h_0()
                .relative()
                .overflow_hidden()
                .child(if let Some(err) = error {
                    div()
                        .size_full()
                        .p(px(20.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .text_color(Theme::red_text())
                        .child(format!("Could not render frame: {err}"))
                        .into_any_element()
                } else if let Some(ri) = image {
                    canvas(
                        move |bounds, _, cx| {
                            entity_vp.update(cx, |this, _| match pane {
                                ComparePane::Select => this.compare.select_viewport = Some(bounds),
                                ComparePane::Candidate => {
                                    this.compare.candidate_viewport = Some(bounds)
                                }
                            });
                        },
                        move |bounds, _, window, _| {
                            let rect =
                                compute_pane_rect(bounds, img_dims.0, img_dims.1, zoom, pan);
                            let _ = window.paint_image(
                                bounds,
                                rect,
                                Corners::default(),
                                0.0,
                                ri.clone(),
                                0,
                                false,
                            );
                        },
                    )
                    .size_full()
                    .into_any_element()
                } else {
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.0))
                        .text_color(Theme::text_faint())
                        .child("Rendering…")
                        .into_any_element()
                }),
        )
}
