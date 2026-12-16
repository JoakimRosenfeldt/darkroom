use darkroom_engine::v3::DevelopDocumentV3;
use gpui::{Context, Div, ImageSource, ObjectFit, Window, div, img, prelude::*, px};
use serde_json::json;

use crate::state::app_state::{
    AppRoute, ComparePane, DarkroomApp, DevelopPanelMode,
};
use crate::ui::theme::{COLOR_LABELS, Theme};
use crate::ui::widgets::{divider_v, ghost_button, pill_badge, primary_button, secondary_button};

use super::canvas::render_develop_canvas;
use super::edit_panel::render_edit_panel;
use super::side_panels::{render_defaults_panel, render_history_panel, render_info_panel};

pub fn render_develop_view(
    app: &mut DarkroomApp,
    _window: &mut Window,
    cx: &mut Context<DarkroomApp>,
) -> Div {
    let (entry_id, ordered_ids) = match &app.route {
        AppRoute::Develop {
            entry_id,
            ordered_ids,
        } => (entry_id.clone(), ordered_ids.clone()),
        _ => return div(),
    };
    let entry = app.entry_by_id(&entry_id).cloned();
    let filename = entry
        .as_ref()
        .map(|e| e.label().to_owned())
        .unwrap_or_else(|| "Photo".into());
    let badge = match app.develop.panel_mode {
        DevelopPanelMode::Crop => "CROP".into(),
        DevelopPanelMode::Masking => "MASKING".into(),
        DevelopPanelMode::Cleanup => "CLEANUP".into(),
        _ => entry
            .as_ref()
            .map(|e| {
                if e.is_raw() {
                    "NEF".into()
                } else {
                    e.extension.trim_start_matches('.').to_uppercase()
                }
            })
            .unwrap_or_else(|| "PHOTO".into()),
    };
    let dims = app
        .develop
        .source
        .as_ref()
        .map(|s| format!("{} × {}", s.width, s.height))
        .unwrap_or_default();

    let can_undo = !app.develop.undo_stack.is_empty();
    let can_redo = !app.develop.redo_stack.is_empty();

    let cur_idx = ordered_ids
        .iter()
        .position(|x| x == &entry_id)
        .unwrap_or(0);
    let next_for_compare = ordered_ids
        .get(cur_idx + 1)
        .or_else(|| cur_idx.checked_sub(1).and_then(|i| ordered_ids.get(i)))
        .cloned();

    // Ensure nearby filmstrip thumbnails are loaded
    let strip_start = cur_idx.saturating_sub(6);
    let strip_end = (cur_idx + 7).min(ordered_ids.len());
    for id in &ordered_ids[strip_start..strip_end] {
        app.ensure_thumbnail(id, 180, cx);
    }

    let right_panel = match app.develop.panel_mode {
        DevelopPanelMode::History => render_history_panel(app, cx),
        DevelopPanelMode::Defaults => render_defaults_panel(app, cx),
        DevelopPanelMode::Info => render_info_panel(app, cx),
        _ => render_edit_panel(app, cx),
    };

    div()
        .size_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        // Main top row: Canvas column + Active Right Panel + DevelopPanelRail
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .overflow_hidden()
                // Center Canvas Column
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .bg(Theme::bg())
                        // 48px Header Bar
                        .child(
                            div()
                                .h(px(48.0))
                                .w_full()
                                .flex_shrink_0()
                                .bg(Theme::toolbar())
                                .border_b_1()
                                .border_color(Theme::border_subtle())
                                .px(px(14.0))
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(
                                    ghost_button("dev-back-lib", "← Library", false).on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.route = AppRoute::Library;
                                            cx.notify();
                                        }),
                                    ),
                                )
                                .child(divider_v())
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(Theme::text())
                                        .truncate()
                                        .child(filename),
                                )
                                .child(pill_badge(badge))
                                .when(!dims.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(Theme::text_faint())
                                            .child(dims),
                                    )
                                })
                                .child(div().flex_1())
                                .when(app.develop.panel_mode == DevelopPanelMode::Masking, |el| {
                                    el.child(
                                        ghost_button(
                                            "dev-mask-ov",
                                            if app.develop.mask_overlay_visible {
                                                "Hide overlay · O"
                                            } else {
                                                "Show overlay · O"
                                            },
                                            app.develop.mask_overlay_visible,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.develop.mask_overlay_visible =
                                                !this.develop.mask_overlay_visible;
                                            cx.notify();
                                        })),
                                    )
                                })
                                .child(
                                    secondary_button("dev-undo", "Undo")
                                        .when(!can_undo, |el| el.opacity(0.4))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.undo_develop(cx);
                                        })),
                                )
                                .child(
                                    secondary_button("dev-redo", "Redo")
                                        .when(!can_redo, |el| el.opacity(0.4))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.redo_develop(cx);
                                        })),
                                )
                                .when_some(next_for_compare, |el, cand| {
                                    let sel_id = entry_id.clone();
                                    let ord = ordered_ids.clone();
                                    el.child(
                                        secondary_button("dev-compare", "Compare").on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.open_compare(
                                                    sel_id.clone(),
                                                    cand.clone(),
                                                    ord.clone(),
                                                    ComparePane::Candidate,
                                                    cx,
                                                );
                                            }),
                                        ),
                                    )
                                })
                                .child(
                                    primary_button("dev-export", "Export…").on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            let targets = this.active_curation_targets();
                                            this.open_export_dialog(targets, cx);
                                        },
                                    )),
                                ),
                        )
                        // GPU Develop Canvas
                        .child(render_develop_canvas(app, cx))
                        // 44px EntryMetadataBar + Clipboard Copy/Paste
                        .child(render_develop_metadata_bar(app, &entry_id, cx)),
                )
                // Active 352px Right Panel
                .child(right_panel)
                // 64px DevelopPanelRail
                .child(render_develop_panel_rail(app, cx)),
        )
        // Collapsible 104px Horizontal Filmstrip
        .when(app.view_settings.show_filmstrip, |el| {
            el.child(render_filmstrip(app, &entry_id, &ordered_ids, cur_idx, cx))
        })
}

fn render_develop_metadata_bar(
    app: &DarkroomApp,
    entry_id: &str,
    cx: &mut Context<DarkroomApp>,
) -> Div {
    let meta = app
        .entry_metadata
        .get(entry_id)
        .cloned()
        .unwrap_or_default();
    let eid = entry_id.to_owned();
    let eid_p = eid.clone();
    let eid_x = eid.clone();
    let eid_u = eid.clone();

    div()
        .h(px(44.0))
        .w_full()
        .flex_shrink_0()
        .bg(Theme::toolbar())
        .border_t_1()
        .border_color(Theme::border_subtle())
        .px(px(14.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .gap(px(4.0))
                .child(
                    ghost_button("dmb-pick", "Pick P", meta.pick == "pick").on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.apply_curation_patch(vec![eid_p.clone()], Some("pick"), None, None, cx);
                        }),
                    ),
                )
                .child(
                    ghost_button("dmb-rej", "Reject X", meta.pick == "reject").on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.apply_curation_patch(vec![eid_x.clone()], Some("reject"), None, None, cx);
                        }),
                    ),
                )
                .child(
                    ghost_button("dmb-clr", "Unflag U", meta.pick == "none").on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.apply_curation_patch(vec![eid_u.clone()], Some("none"), None, None, cx);
                        }),
                    ),
                ),
        )
        .child(divider_v())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .children((1u8..=5).map(|star| {
                    let e = eid.clone();
                    let filled = meta.rating >= star;
                    div()
                        .id(gpui::ElementId::Name(format!("dmb-st-{star}").into()))
                        .px(px(3.0))
                        .text_size(px(14.0))
                        .text_color(if filled {
                            gpui::rgb_to_hsla(gpui::rgb(0xf1c40f))
                        } else {
                            Theme::text_faint()
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.apply_curation_patch(vec![e.clone()], None, Some(star), None, cx);
                        }))
                        .child(if filled { "★" } else { "☆" })
                })),
        )
        .child(divider_v())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .children(COLOR_LABELS.into_iter().map(|lbl| {
                    let active = meta.color_label.as_deref() == Some(lbl);
                    div()
                        .id(gpui::ElementId::Name(format!("dmb-lbl-{lbl}").into()))
                        .w(px(14.0))
                        .h(px(14.0))
                        .rounded(px(4.0))
                        .bg(Theme::color_label(lbl))
                        .border_1()
                        .border_color(if active { Theme::text() } else { Theme::toolbar() })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_color_label(lbl, cx);
                        }))
                })),
        )
        .child(div().flex_1())
        // Develop Clipboard Copy / Paste
        .child(
            secondary_button("dev-clip-copy", "Copy settings").on_click(cx.listener(
                |this, _, _, cx| {
                    let doc = this.develop.doc.to_json();
                    let groups: Vec<String> =
                        this.develop.clipboard_groups.iter().cloned().collect();
                    let b = this.backend.clone();
                    let rt = this.tokio_rt.clone();
                    cx.spawn(async move |this, cx| {
                        let _ = rt
                            .spawn(async move {
                                b.invoke(
                                    "darkroom:develop-clipboard-write",
                                    json!([{
                                        "document": doc,
                                        "selectedGroups": groups,
                                    }]),
                                )
                                .await
                            })
                            .await;
                        let _ = this.update(cx, |app, cx| {
                            app.develop.save_status = "Copied settings".into();
                            cx.notify();
                        });
                    })
                    .detach();
                },
            )),
        )
        .child(
            secondary_button("dev-clip-paste", "Paste").on_click(cx.listener(
                |this, _, _, cx| {
                    let b = this.backend.clone();
                    let rt = this.tokio_rt.clone();
                    cx.spawn(async move |this, cx| {
                        let res = rt
                            .spawn(async move {
                                b.invoke("darkroom:develop-clipboard-read", json!([])).await
                            })
                            .await;
                        if let Ok(Ok(val)) = res
                            && let Some(doc_val) = val.get("document")
                            && let Ok(parsed) = DevelopDocumentV3::from_json(doc_val)
                        {
                            let _ = this.update(cx, |app, cx| {
                                app.update_develop_doc(
                                    true,
                                    |d| {
                                        d.tone = parsed.tone.clone();
                                        d.color.global = parsed.color.global.clone();
                                        d.color.mixer = parsed.color.mixer.clone();
                                        d.color.grading = parsed.color.grading.clone();
                                        d.presence = parsed.presence.clone();
                                        d.detail = parsed.detail.clone();
                                        d.effects = parsed.effects.clone();
                                    },
                                    cx,
                                );
                            });
                        }
                    })
                    .detach();
                },
            )),
        )
}

fn render_develop_panel_rail(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let mode = app.develop.panel_mode;
    let items = [
        (DevelopPanelMode::Crop, "Crop"),
        (DevelopPanelMode::Edit, "Edit"),
        (DevelopPanelMode::Masking, "Mask"),
        (DevelopPanelMode::Cleanup, "Clean"),
        (DevelopPanelMode::History, "Hist"),
        (DevelopPanelMode::Info, "Info"),
    ];

    div()
        .w(px(64.0))
        .h_full()
        .flex_shrink_0()
        .bg(Theme::panel())
        .border_l_1()
        .border_color(Theme::border_subtle())
        .py(px(10.0))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .children(items.into_iter().map(|(m, lbl)| {
            let active = mode == m;
            div()
                .id(gpui::ElementId::Name(format!("rail-{lbl}").into()))
                .w(px(48.0))
                .h(px(42.0))
                .rounded(px(8.0))
                .bg(if active { Theme::selection() } else { Theme::panel() })
                .text_color(if active { Theme::accent() } else { Theme::text_muted() })
                .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.0))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.develop.panel_mode = m;
                    if m != DevelopPanelMode::Masking && m != DevelopPanelMode::Cleanup {
                        this.develop.canvas_tool = crate::state::app_state::CanvasTool::None;
                    }
                    cx.notify();
                }))
                .child(lbl)
        }))
        .child(div().flex_1())
        .child(
            div()
                .id("rail-defaults")
                .w(px(48.0))
                .h(px(36.0))
                .rounded(px(8.0))
                .bg(if mode == DevelopPanelMode::Defaults {
                    Theme::selection()
                } else {
                    Theme::panel()
                })
                .text_color(if mode == DevelopPanelMode::Defaults {
                    Theme::accent()
                } else {
                    Theme::text_dim()
                })
                .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.0))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.develop.panel_mode = DevelopPanelMode::Defaults;
                    cx.notify();
                }))
                .child("Defs"),
        )
}

fn render_filmstrip(
    app: &DarkroomApp,
    active_id: &str,
    ordered_ids: &[String],
    cur_idx: usize,
    cx: &mut Context<DarkroomApp>,
) -> Div {
    let start = cur_idx.saturating_sub(6);
    let end = (cur_idx + 7).min(ordered_ids.len());
    let slice = &ordered_ids[start..end];

    div()
        .h(px(104.0))
        .w_full()
        .flex_shrink_0()
        .bg(Theme::panel())
        .border_t_1()
        .border_color(Theme::border_subtle())
        .px(px(10.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            secondary_button("fs-prev", "‹").on_click(cx.listener(|this, _, _, cx| {
                this.navigate_relative(-1, false, cx);
            })),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .overflow_hidden()
                .children(slice.iter().map(|id| {
                    let is_active = id == active_id;
                    let thumb = app.thumbnail_for(id, 180);
                    let id_click = id.clone();
                    let ord_click = ordered_ids.to_vec();
                    div()
                        .id(gpui::ElementId::Name(format!("fs-tile-{id}").into()))
                        .w(px(76.0))
                        .h(px(76.0))
                        .flex_shrink_0()
                        .rounded(px(6.0))
                        .bg(Theme::canvas())
                        .border_2()
                        .border_color(if is_active {
                            Theme::accent()
                        } else {
                            Theme::border_subtle()
                        })
                        .overflow_hidden()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_in_develop(id_click.clone(), Some(ord_click.clone()), cx);
                        }))
                        .child(if let Some(ri) = thumb {
                            img(ImageSource::Render(ri))
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                                .into_any_element()
                        } else {
                            div().size_full().bg(Theme::panel_raised()).into_any_element()
                        })
                })),
        )
        .child(
            secondary_button("fs-next", "›").on_click(cx.listener(|this, _, _, cx| {
                this.navigate_relative(1, false, cx);
            })),
        )
        .child(
            div()
                .w(px(84.0))
                .text_right()
                .text_size(px(11.5))
                .text_color(Theme::text_muted())
                .child(format!("{} / {}", cur_idx + 1, ordered_ids.len())),
        )
}
