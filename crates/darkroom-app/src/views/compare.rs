use std::sync::{Arc, Mutex};

use gpui::{
    Bounds, Context, Corners, Div, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point,
    Window, canvas, div, point, prelude::*, px, size,
};

use crate::state::app_state::{AppRoute, ComparePane, DarkroomApp};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{COLOR_LABELS, Theme};
use crate::ui::widgets::{divider_v, ghost_button, outline_button, secondary_button};

fn compute_pane_rect(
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
    let pad = 16.0f32;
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

pub fn render_compare_view(
    app: &DarkroomApp,
    _window: &mut Window,
    cx: &mut Context<DarkroomApp>,
) -> Div {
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
        ComparePane::Select => app.compare.select_zoom,
        ComparePane::Candidate => app.compare.candidate_zoom,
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
                                    if this.view_settings.linked_compare {
                                        this.compare.zoom = 1.0;
                                        this.compare.select_zoom = 1.0;
                                        this.compare.candidate_zoom = 1.0;
                                        this.compare.pan_select = (0.0, 0.0);
                                        this.compare.pan_candidate = (0.0, 0.0);
                                    } else {
                                        match active_pane {
                                            ComparePane::Select => {
                                                this.compare.select_zoom = 1.0;
                                                this.compare.pan_select = (0.0, 0.0);
                                            }
                                            ComparePane::Candidate => {
                                                this.compare.candidate_zoom = 1.0;
                                                this.compare.pan_candidate = (0.0, 0.0);
                                            }
                                        }
                                    }
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            ghost_button("cmp-100", "100%", active_zoom > 1.05).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    if this.view_settings.linked_compare {
                                        this.compare.zoom = 2.5;
                                        this.compare.select_zoom = 2.5;
                                        this.compare.candidate_zoom = 2.5;
                                    } else {
                                        match active_pane {
                                            ComparePane::Select => this.compare.select_zoom = 2.5,
                                            ComparePane::Candidate => this.compare.candidate_zoom = 2.5,
                                        }
                                    }
                                    cx.notify();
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
                    app.compare.select_zoom,
                    app.compare.pan_select,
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
                    app.compare.candidate_zoom,
                    app.compare.pan_candidate,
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

    let vp_bounds: Arc<Mutex<Option<Bounds<Pixels>>>> = Arc::new(Mutex::new(None));
    let drag_start: Arc<Mutex<Option<(Point<Pixels>, (f32, f32))>>> = Arc::new(Mutex::new(None));
    let vp_paint = vp_bounds.clone();
    let vp_move = vp_bounds.clone();
    let ds_down = drag_start.clone();
    let ds_move = drag_start.clone();
    let ds_up = drag_start.clone();
    let ds_up_out = drag_start.clone();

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
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                if let AppRoute::Compare { active_pane, .. } = &mut this.route {
                    *active_pane = pane;
                }
                if ev.click_count >= 2 {
                    let cur_z = match pane {
                        ComparePane::Select => this.compare.select_zoom,
                        ComparePane::Candidate => this.compare.candidate_zoom,
                    };
                    let next_z = if cur_z <= 1.05 { 2.5 } else { 1.0 };
                    if this.view_settings.linked_compare {
                        this.compare.zoom = next_z;
                        this.compare.select_zoom = next_z;
                        this.compare.candidate_zoom = next_z;
                        if next_z <= 1.05 {
                            this.compare.pan_select = (0.0, 0.0);
                            this.compare.pan_candidate = (0.0, 0.0);
                        }
                    } else {
                        match pane {
                            ComparePane::Select => {
                                this.compare.select_zoom = next_z;
                                if next_z <= 1.05 {
                                    this.compare.pan_select = (0.0, 0.0);
                                }
                            }
                            ComparePane::Candidate => {
                                this.compare.candidate_zoom = next_z;
                                if next_z <= 1.05 {
                                    this.compare.pan_candidate = (0.0, 0.0);
                                }
                            }
                        }
                    }
                    cx.notify();
                    return;
                }
                let orig_pan = match pane {
                    ComparePane::Select => this.compare.pan_select,
                    ComparePane::Candidate => this.compare.pan_candidate,
                };
                *ds_down.lock().unwrap() = Some((ev.position, orig_pan));
                cx.notify();
            }),
        )
        .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
            let Some((start, orig_pan)) = *ds_move.lock().unwrap() else {
                return;
            };
            if !ev.dragging() {
                *ds_move.lock().unwrap() = None;
                return;
            }
            let cur_z = match pane {
                ComparePane::Select => this.compare.select_zoom,
                ComparePane::Candidate => this.compare.candidate_zoom,
            };
            if cur_z <= 1.05 {
                return;
            }
            let Some(vp) = *vp_move.lock().unwrap() else {
                return;
            };
            let rect = compute_pane_rect(vp, img_dims.0, img_dims.1, cur_z, orig_pan);
            let rw: f32 = rect.size.width.into();
            let rh: f32 = rect.size.height.into();
            let dx: f32 = (ev.position.x - start.x).into();
            let dy: f32 = (ev.position.y - start.y).into();
            let next_pan = (
                (orig_pan.0 + dx / rw.max(1.0)).clamp(-0.48, 0.48),
                (orig_pan.1 + dy / rh.max(1.0)).clamp(-0.48, 0.48),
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
        .on_mouse_up(MouseButton::Left, move |_, _, _| {
            *ds_up.lock().unwrap() = None;
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, _| {
            *ds_up_out.lock().unwrap() = None;
        })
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
                        move |bounds, _, _| {
                            *vp_paint.lock().unwrap() = Some(bounds);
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
