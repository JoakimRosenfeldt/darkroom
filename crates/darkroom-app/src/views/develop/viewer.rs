use darkroom_engine::v3::DevelopDocumentV3;
use gpui::{Context, Div, ImageSource, ObjectFit, Window, div, img, prelude::*, px};
use serde_json::json;

use crate::state::app_state::{
    AppRoute, CanvasTool, ClipboardPopover, ComparePane, DarkroomApp, DevelopPanelMode,
};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{COLOR_LABELS, Theme};
use crate::ui::widgets::{
    checkbox_row, divider_v, ghost_button, outline_button, pill_badge, primary_button,
    secondary_button,
};

use super::canvas::render_develop_canvas;
use super::edit_panel::render_edit_panel;
use super::side_panels::{render_defaults_panel, render_history_panel, render_info_panel};

const CLIPBOARD_GROUPS: &[(&str, &str)] = &[
    ("basic", "Basic & White Balance"),
    ("tone-curves", "Tone curves"),
    ("mixer", "Color mixer & B&W"),
    ("grading", "Color grading"),
    ("detail", "Detail & Optics"),
    ("effects", "Effects"),
    ("camera-profile", "Camera profile"),
    ("crop", "Crop & Geometry"),
    ("manual-masks", "Manual masks"),
    ("ai-masks", "AI masks"),
];

pub fn render_develop_view(
    app: &mut DarkroomApp,
    window: &mut Window,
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
    let mode = app.develop.panel_mode;
    let is_tool_mode = matches!(
        mode,
        DevelopPanelMode::Crop | DevelopPanelMode::Masking | DevelopPanelMode::Cleanup
    );
    let badge = match mode {
        DevelopPanelMode::Crop => "CROP".into(),
        DevelopPanelMode::Masking => "MASKING".into(),
        DevelopPanelMode::Cleanup => "CLEANUP".into(),
        _ => entry
            .as_ref()
            .map(|e| {
                if e.is_raw() {
                    "NEF RAW".into()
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

    // Ensure nearby filmstrip thumbnails + stack member thumbnails are loaded
    let strip_start = cur_idx.saturating_sub(10);
    let strip_end = (cur_idx + 11).min(ordered_ids.len());
    for id in &ordered_ids[strip_start..strip_end] {
        app.ensure_thumbnail(id, 180, cx);
    }
    let active_stack = app
        .workspace
        .stacks
        .iter()
        .find(|st| st.member_entry_ids.contains(&entry_id))
        .cloned();
    if let Some(st) = &active_stack {
        for m in &st.member_entry_ids {
            app.ensure_thumbnail(m, 128, cx);
        }
    }

    let right_panel = match mode {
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
                        .relative()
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
                                    div()
                                        .id("dev-back-lib")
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
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.route = AppRoute::Library;
                                            cx.notify();
                                        }))
                                        .child(icon(IconName::ChevronLeft, 14.0, Theme::text_muted()))
                                        .child("Library"),
                                )
                                .child(divider_v())
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(Theme::text())
                                        .truncate()
                                        .child(filename),
                                )
                                .child(pill_badge(badge))
                                .when(!dims.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_family(Theme::mono_font())
                                            .text_color(Theme::text_faint())
                                            .child(dims),
                                    )
                                })
                                .child(div().flex_1())
                                .when(mode == DevelopPanelMode::Masking, |el| {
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
                                .when(is_tool_mode, |el| {
                                    el.child(
                                        primary_button("dev-tool-done", "Done").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                let was_crop =
                                                    this.develop.panel_mode == DevelopPanelMode::Crop;
                                                this.develop.panel_mode = DevelopPanelMode::Edit;
                                                this.develop.canvas_tool = CanvasTool::None;
                                                if was_crop {
                                                    this.schedule_develop_render(false, cx);
                                                }
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                })
                                .when(!is_tool_mode, |el| {
                                    el.child(
                                        outline_button("dev-undo", "Undo")
                                            .when(!can_undo, |el| el.opacity(0.4))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.undo_develop(cx);
                                            })),
                                    )
                                    .child(
                                        outline_button("dev-redo", "Redo")
                                            .when(!can_redo, |el| el.opacity(0.4))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.redo_develop(cx);
                                            })),
                                    )
                                    .when_some(next_for_compare, |el, cand| {
                                        let sel_id = entry_id.clone();
                                        let ord = ordered_ids.clone();
                                        el.child(
                                            outline_button("dev-compare", "Compare").on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.compare.return_to_develop_id =
                                                        Some(sel_id.clone());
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
                                        primary_button("dev-export", "Export…").on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                let targets = this.active_curation_targets();
                                                this.open_export_dialog(targets, cx);
                                            }),
                                        ),
                                    )
                                }),
                        )
                        // GPU Develop Canvas
                        .child(render_develop_canvas(app, window, cx))
                        // 44px EntryMetadataBar + Clipboard Copy/Paste popovers
                        .child(render_develop_metadata_bar(app, &entry_id, cx))
                        .when_some(app.clipboard_popover, |el, pop| {
                            el.child(render_clipboard_popover(app, pop, cx))
                        }),
                )
                // Active 352px Right Panel
                .child(right_panel)
                // 64px DevelopPanelRail with crisp SVG icons
                .child(render_develop_panel_rail(app, cx)),
        )
        // 40px Stack Members Bar (when active photo belongs to a stack)
        .when_some(active_stack, |el, stack| {
            el.child(render_stack_members_bar(
                app,
                &stack,
                &entry_id,
                &ordered_ids,
                cx,
            ))
        })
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
    let targets = app.active_curation_targets();
    let multi_count = targets.len();
    let cur_rating = meta.rating;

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
        .when(multi_count > 1, |el| {
            el.child(
                div()
                    .text_size(px(10.5))
                    .font_family(Theme::mono_font())
                    .text_color(Theme::accent())
                    .child(format!("{multi_count} selected")),
            )
            .child(divider_v())
        })
        .child(
            div()
                .flex()
                .gap(px(4.0))
                .child(
                    div()
                        .id("dmb-pick")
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
                        .on_click(cx.listener(|this, _, _, cx| {
                            let t = this.active_curation_targets();
                            this.apply_curation_patch(t, Some("pick"), None, None, cx);
                        }))
                        .child("Pick P"),
                )
                .child(
                    div()
                        .id("dmb-rej")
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
                        .on_click(cx.listener(|this, _, _, cx| {
                            let t = this.active_curation_targets();
                            this.apply_curation_patch(t, Some("reject"), None, None, cx);
                        }))
                        .child("Reject X"),
                )
                .child(
                    ghost_button("dmb-clr", "Unflag U", meta.pick == "none").on_click(
                        cx.listener(|this, _, _, cx| {
                            let t = this.active_curation_targets();
                            this.apply_curation_patch(t, Some("none"), None, None, cx);
                        }),
                    ),
                ),
        )
        .child(divider_v())
        // Accent-blue 5 stars (toggle-off active star)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .children((1u8..=5).map(|star| {
                    let filled = cur_rating >= star;
                    div()
                        .id(gpui::ElementId::Name(format!("dmb-st-{star}").into()))
                        .px(px(2.5))
                        .text_size(px(14.0))
                        .text_color(if filled {
                            Theme::accent()
                        } else {
                            Theme::text_faint()
                        })
                        .hover(|s| s.text_color(Theme::accent()))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let t = this.active_curation_targets();
                            let next = if cur_rating == star { 0 } else { star };
                            this.apply_curation_patch(t, None, Some(next), None, cx);
                        }))
                        .child("★")
                }))
                .when(cur_rating > 0, |el| {
                    el.child(
                        div()
                            .id("dmb-st-0")
                            .px(px(4.0))
                            .text_size(px(11.0))
                            .text_color(Theme::text_faint())
                            .hover(|s| s.text_color(Theme::text()))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                let t = this.active_curation_targets();
                                this.apply_curation_patch(t, None, Some(0), None, cx);
                            }))
                            .child("∅"),
                    )
                }),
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
        // Develop Clipboard Copy / Paste Popovers
        .child(
            outline_button("dev-clip-copy", "Copy settings…")
                .when(app.clipboard_popover == Some(ClipboardPopover::Copy), |el| {
                    el.border_color(Theme::accent()).text_color(Theme::accent())
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.clipboard_popover = if this.clipboard_popover == Some(ClipboardPopover::Copy) {
                        None
                    } else {
                        Some(ClipboardPopover::Copy)
                    };
                    cx.notify();
                })),
        )
        .child(
            outline_button("dev-clip-paste", "Paste settings…")
                .when(app.clipboard_popover == Some(ClipboardPopover::PasteSettings), |el| {
                    el.border_color(Theme::accent()).text_color(Theme::accent())
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.clipboard_popover =
                        if this.clipboard_popover == Some(ClipboardPopover::PasteSettings) {
                            None
                        } else {
                            Some(ClipboardPopover::PasteSettings)
                        };
                    cx.notify();
                })),
        )
}

fn render_clipboard_popover(
    app: &DarkroomApp,
    mode: ClipboardPopover,
    cx: &mut Context<DarkroomApp>,
) -> Div {
    let entity = cx.entity().clone();
    let is_copy = mode == ClipboardPopover::Copy;

    div()
        .absolute()
        .right(px(14.0))
        .bottom(px(52.0))
        .w(px(280.0))
        .rounded(px(10.0))
        .bg(Theme::panel_raised())
        .border_1()
        .border_color(Theme::border())
        .shadow_lg()
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text())
                        .child(if is_copy {
                            "Copy Develop Settings"
                        } else {
                            "Paste Develop Settings"
                        }),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(4.0))
                        .child(ghost_button("clip-all", "All", false).on_click(cx.listener(
                            |this, _, _, cx| {
                                for (k, _) in CLIPBOARD_GROUPS {
                                    this.develop.clipboard_groups.insert((*k).to_owned());
                                }
                                cx.notify();
                            },
                        )))
                        .child(ghost_button("clip-none", "None", false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.develop.clipboard_groups.clear();
                                cx.notify();
                            },
                        ))),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .children(CLIPBOARD_GROUPS.iter().map(|(key, lbl)| {
                    let checked = app.develop.clipboard_groups.contains(*key);
                    let k = (*key).to_owned();
                    let e = entity.clone();
                    checkbox_row(
                        gpui::ElementId::Name(format!("clip-grp-{key}").into()),
                        *lbl,
                        checked,
                        move |next, _, cx| {
                            e.update(cx, |this, cx| {
                                if next {
                                    this.develop.clipboard_groups.insert(k.clone());
                                } else {
                                    this.develop.clipboard_groups.remove(&k);
                                }
                                cx.notify();
                            });
                        },
                    )
                })),
        )
        .child(
            div()
                .pt(px(6.0))
                .border_t_1()
                .border_color(Theme::border_subtle())
                .flex()
                .justify_end()
                .gap(px(6.0))
                .child(
                    outline_button("clip-cancel", "Cancel").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.clipboard_popover = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    primary_button(
                        "clip-confirm",
                        if is_copy { "Copy selected" } else { "Paste selected" },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.clipboard_popover = None;
                        let selected: Vec<String> =
                            this.develop.clipboard_groups.iter().cloned().collect();
                        let b = this.backend.clone();
                        let rt = this.tokio_rt.clone();
                        if is_copy {
                            let doc = this.develop.doc.to_json();
                            cx.spawn(async move |this, cx| {
                                let _ = rt
                                    .spawn(async move {
                                        b.invoke(
                                            "darkroom:develop-clipboard-write",
                                            json!([{
                                                "document": doc,
                                                "selectedGroups": selected,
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
                        } else {
                            let groups_set = this.develop.clipboard_groups.clone();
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
                                                if groups_set.contains("basic") {
                                                    d.tone.basic = parsed.tone.basic.clone();
                                                    d.color.white_balance = parsed.color.white_balance.clone();
                                                    d.color.global = parsed.color.global.clone();
                                                    d.presence = parsed.presence.clone();
                                                }
                                                if groups_set.contains("tone-curves") {
                                                    d.tone.curves = parsed.tone.curves.clone();
                                                }
                                                if groups_set.contains("mixer") {
                                                    d.color.mixer = parsed.color.mixer.clone();
                                                    d.color.monochrome = parsed.color.monochrome.clone();
                                                    d.color.point_color = parsed.color.point_color.clone();
                                                }
                                                if groups_set.contains("grading") {
                                                    d.color.grading = parsed.color.grading.clone();
                                                }
                                                if groups_set.contains("detail") {
                                                    d.detail = parsed.detail.clone();
                                                    d.optics = parsed.optics.clone();
                                                }
                                                if groups_set.contains("effects") {
                                                    d.effects = parsed.effects.clone();
                                                }
                                                if groups_set.contains("camera-profile") {
                                                    d.color.input_profile = parsed.color.input_profile.clone();
                                                }
                                                if groups_set.contains("crop") {
                                                    d.geometry = parsed.geometry.clone();
                                                }
                                                if groups_set.contains("manual-masks")
                                                    || groups_set.contains("ai-masks")
                                                {
                                                    d.local = parsed.local.clone();
                                                }
                                            },
                                            cx,
                                        );
                                        app.develop.save_status = "Pasted settings".into();
                                        cx.notify();
                                    });
                                }
                            })
                            .detach();
                        }
                    })),
                ),
        )
}

fn render_develop_panel_rail(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let mode = app.develop.panel_mode;
    let items = [
        (DevelopPanelMode::Crop, IconName::Crop, "Crop"),
        (DevelopPanelMode::Edit, IconName::Sliders, "Edit"),
        (DevelopPanelMode::Masking, IconName::Mask, "Mask"),
        (DevelopPanelMode::Cleanup, IconName::Copy, "Clean"),
        (DevelopPanelMode::History, IconName::Rotate, "History"),
        (DevelopPanelMode::Info, IconName::Info, "Info"),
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
        .children(items.into_iter().map(|(m, ic, lbl)| {
            let active = mode == m;
            div()
                .id(gpui::ElementId::Name(format!("rail-{lbl}").into()))
                .w(px(48.0))
                .h(px(44.0))
                .rounded(px(9.0))
                .bg(if active { Theme::selection() } else { Theme::panel() })
                .text_color(if active { Theme::accent() } else { Theme::text_muted() })
                .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(3.0))
                .text_size(px(9.5))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    let prev = this.develop.panel_mode;
                    // Clicking an active tool/inspector mode toggles back to Edit
                    let next = if prev == m && m != DevelopPanelMode::Edit {
                        DevelopPanelMode::Edit
                    } else {
                        m
                    };
                    this.develop.panel_mode = next;
                    if next != DevelopPanelMode::Masking && next != DevelopPanelMode::Cleanup {
                        this.develop.canvas_tool = CanvasTool::None;
                    }
                    if (prev == DevelopPanelMode::Crop) != (next == DevelopPanelMode::Crop) {
                        this.schedule_develop_render(false, cx);
                    }
                    cx.notify();
                }))
                .child(icon(
                    ic,
                    15.0,
                    if active {
                        Theme::accent()
                    } else {
                        Theme::text_dim()
                    },
                ))
                .child(lbl)
        }))
        .child(div().flex_1())
        .child(
            div()
                .id("rail-defaults")
                .w(px(48.0))
                .h(px(44.0))
                .rounded(px(9.0))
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
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(3.0))
                .text_size(px(9.0))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    let was_crop = this.develop.panel_mode == DevelopPanelMode::Crop;
                    this.develop.panel_mode = if this.develop.panel_mode == DevelopPanelMode::Defaults {
                        DevelopPanelMode::Edit
                    } else {
                        DevelopPanelMode::Defaults
                    };
                    if was_crop {
                        this.schedule_develop_render(false, cx);
                    }
                    cx.notify();
                }))
                .child(icon(
                    IconName::Gear,
                    15.0,
                    if mode == DevelopPanelMode::Defaults {
                        Theme::accent()
                    } else {
                        Theme::text_dim()
                    },
                ))
                .child("Defaults"),
        )
}

fn render_stack_members_bar(
    app: &DarkroomApp,
    stack: &darkroom_engine::library_query::PhotoStack,
    active_id: &str,
    ordered_ids: &[String],
    cx: &mut Context<DarkroomApp>,
) -> Div {
    let stack_id = stack.id.clone();
    let active_owned = active_id.to_owned();
    let is_cover = stack.cover_entry_id == active_id;

    div()
        .h(px(40.0))
        .w_full()
        .flex_shrink_0()
        .bg(Theme::panel_raised())
        .border_t_1()
        .border_color(Theme::border_subtle())
        .px(px(14.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(10.5))
                .font_family(Theme::mono_font())
                .text_color(Theme::text_dim())
                .child(format!("STACK ({})", stack.member_entry_ids.len())),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .children(stack.member_entry_ids.iter().enumerate().map(|(i, mid)| {
                    let is_act = mid == active_id;
                    let thumb = app.thumbnail_for(mid, 128);
                    let m_click = mid.clone();
                    let ord = ordered_ids.to_vec();
                    div()
                        .id(gpui::ElementId::Name(format!("stk-m-{i}").into()))
                        .w(px(28.0))
                        .h(px(28.0))
                        .rounded(px(4.0))
                        .bg(Theme::canvas())
                        .border_2()
                        .border_color(if is_act {
                            Theme::accent()
                        } else {
                            Theme::border_subtle()
                        })
                        .overflow_hidden()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_in_develop(m_click.clone(), Some(ord.clone()), cx);
                        }))
                        .child(if let Some(ri) = thumb {
                            img(ImageSource::Render(ri))
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                                .into_any_element()
                        } else {
                            div().size_full().into_any_element()
                        })
                })),
        )
        .child(div().flex_1())
        .when(!is_cover, |el| {
            let sid = stack_id.clone();
            let aid = active_owned.clone();
            el.child(
                ghost_button("stk-make-cover", "Make stack cover", false).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if let Some(st) = this.workspace.stacks.iter_mut().find(|s| s.id == sid) {
                            st.cover_entry_id = aid.clone();
                            this.recompute_library_query();
                            this.persist_workspace(cx);
                            cx.notify();
                        }
                    },
                )),
            )
        })
        .child(
            ghost_button("stk-unstack", "Unstack", false).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.workspace.stacks.retain(|s| s.id != stack_id);
                    this.recompute_library_query();
                    this.persist_workspace(cx);
                    cx.notify();
                },
            )),
        )
}

fn render_filmstrip(
    app: &mut DarkroomApp,
    active_id: &str,
    ordered_ids: &[String],
    cur_idx: usize,
    cx: &mut Context<DarkroomApp>,
) -> Div {
    let start = cur_idx.saturating_sub(12);
    let end = (cur_idx + 13).min(ordered_ids.len());
    let slice = &ordered_ids[start..end];
    for id in slice {
        app.ensure_thumbnail(id, 384, cx);
    }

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
        // 52px stacked Prev/Next column matching Filmstrip.tsx
        .child(
            div()
                .w(px(52.0))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    secondary_button("fs-prev", "‹ Prev")
                        .w_full()
                        .when(cur_idx == 0, |el| el.opacity(0.4))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.navigate_relative(-1, false, cx);
                        })),
                )
                .child(
                    secondary_button("fs-next", "Next ›")
                        .w_full()
                        .when(cur_idx + 1 >= ordered_ids.len(), |el| el.opacity(0.4))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.navigate_relative(1, false, cx);
                        })),
                ),
        )
        // Scrollable horizontal strip
        .child(
            div()
                .id("filmstrip-scroll")
                .flex_1()
                .min_w_0()
                .h(px(84.0))
                .overflow_x_scroll()
                .flex()
                .items_center()
                .gap(px(8.0))
                .children(slice.iter().map(|id| {
                    let is_active = id == active_id;
                    let thumb = app.thumbnail_for(id, 384);
                    let meta = app.entry_metadata.get(id);
                    let pick = meta.map_or("none", |m| m.pick.as_str());
                    let rating = meta.map_or(0, |m| m.rating);
                    let color = meta.and_then(|m| m.color_label.as_deref());
                    let is_missing = app.entry_by_id(id).is_some_and(|e| e.health != "present");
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
                        .relative()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_in_develop(id_click.clone(), Some(ord_click.clone()), cx);
                        }))
                        .child(if is_missing {
                            div()
                                .size_full()
                                .bg(Theme::panel_raised())
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(9.5))
                                .text_color(Theme::amber_text())
                                .child("Missing")
                                .into_any_element()
                        } else if let Some(ri) = thumb {
                            img(ImageSource::Render(ri))
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                                .into_any_element()
                        } else {
                            div().size_full().bg(Theme::panel_raised()).into_any_element()
                        })
                        .when(pick == "reject", |el| {
                            el.child(div().absolute().inset_0().bg(Theme::rejected_scrim()))
                        })
                        // Compact top-left color + pick indicator
                        .child(
                            div()
                                .absolute()
                                .top(px(4.0))
                                .left(px(4.0))
                                .flex()
                                .gap(px(3.0))
                                .when_some(color, |el, lbl| {
                                    el.child(
                                        div()
                                            .w(px(6.0))
                                            .h(px(6.0))
                                            .rounded(px(1.5))
                                            .bg(Theme::color_label(lbl)),
                                    )
                                })
                                .when(pick == "pick", |el| {
                                    el.child(
                                        div()
                                            .w(px(6.0))
                                            .h(px(6.0))
                                            .rounded_full()
                                            .bg(Theme::pick_text()),
                                    )
                                })
                                .when(pick == "reject", |el| {
                                    el.child(
                                        div()
                                            .w(px(6.0))
                                            .h(px(6.0))
                                            .rounded_full()
                                            .bg(Theme::red_text()),
                                    )
                                }),
                        )
                        // Compact bottom-right rating
                        .when(rating > 0, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .bottom(px(3.0))
                                    .right(px(3.0))
                                    .px(px(4.0))
                                    .rounded(px(3.0))
                                    .bg(Theme::badge_scrim())
                                    .text_size(px(8.5))
                                    .font_family(Theme::mono_font())
                                    .text_color(Theme::accent())
                                    .child(format!("{rating}★")),
                            )
                        })
                })),
        )
        // 2-line counter matching Filmstrip.tsx
        .child(
            div()
                .w(px(76.0))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_family(Theme::mono_font())
                        .text_color(Theme::text_muted())
                        .child(format!("{} / {}", cur_idx + 1, ordered_ids.len())),
                )
                .child(
                    div()
                        .text_size(px(9.0))
                        .text_color(Theme::text_faint())
                        .child("FILMSTRIP"),
                ),
        )
}
