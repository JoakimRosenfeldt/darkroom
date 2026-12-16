use darkroom_engine::v3::document::{
    AiModelRef, BrushAutoMask, CleanupComponent, CleanupEllipse, ColorGradingSettings,
    DevelopAssetRef, DevelopDocumentV3, InputProfileSelection, LensProfileSelection,
    LocalAdjustmentValues, LocalMaskV3, MaskExpression, MaskSource, PersistedGeometry,
    PersistedOptics, Point2, PointColorAdjustment, PostCropEffects, PresenceSettings, RepairSource,
    SourceSignature,
};
use darkroom_engine::v3::manual_perspective_homography;
use gpui::{Context, Div, div, prelude::*, px, rgb};
use serde_json::{Value, json};

use crate::state::app_state::{CanvasTool, DarkroomApp, DevelopPanelMode, EditTab, MixerMode};
use crate::ui::slider::{DevelopSliderProps, SliderTrackGradient, develop_slider_row};
use crate::ui::theme::Theme;
use crate::ui::widgets::{
    checkbox_row, divider_h, ghost_button, modal_backdrop, outline_button, primary_button,
    secondary_button,
};

use super::histogram::render_histogram_panel;
use super::tone_curve::render_tone_curve_editor;

fn slider(
    cx: &mut Context<DarkroomApp>,
    id: impl Into<gpui::SharedString>,
    label: &str,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    reset: f64,
    suffix: &'static str,
    precision: usize,
    gradient: Option<SliderTrackGradient>,
    apply: impl Fn(&mut DevelopDocumentV3, f64) + Clone + 'static,
) -> Div {
    slider_dis(
        cx, id, label, value, min, max, step, reset, suffix, precision, gradient, false, apply,
    )
}

#[allow(clippy::too_many_arguments)]
fn slider_dis(
    cx: &mut Context<DarkroomApp>,
    id: impl Into<gpui::SharedString>,
    label: &str,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    reset: f64,
    suffix: &'static str,
    precision: usize,
    gradient: Option<SliderTrackGradient>,
    disabled: bool,
    apply: impl Fn(&mut DevelopDocumentV3, f64) + Clone + 'static,
) -> Div {
    let e_drag = cx.entity().clone();
    let e_commit = cx.entity().clone();
    let apply_drag = apply.clone();
    develop_slider_row(
        DevelopSliderProps {
            id: gpui::ElementId::Name(id.into()),
            label: label.to_owned(),
            value,
            min,
            max,
            step,
            reset_value: reset,
            suffix,
            precision,
            gradient,
            disabled,
        },
        move |val, _, cx| {
            let f = apply_drag.clone();
            e_drag.update(cx, |this, cx| {
                this.update_develop_doc(false, |doc| f(doc, val), cx);
            });
        },
        move |val, _, cx| {
            let f = apply.clone();
            e_commit.update(cx, |this, cx| {
                this.update_develop_doc(true, |doc| f(doc, val), cx);
            });
        },
    )
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn apply_preset_with_amount(doc: &mut DevelopDocumentV3, preset: &DevelopDocumentV3, amount_pct: f64) {
    let t = (amount_pct / 100.0).clamp(0.0, 1.0);
    doc.tone.basic.exposure = lerp(doc.tone.basic.exposure, preset.tone.basic.exposure, t);
    doc.tone.basic.contrast = lerp(doc.tone.basic.contrast, preset.tone.basic.contrast, t);
    doc.tone.basic.highlights = lerp(doc.tone.basic.highlights, preset.tone.basic.highlights, t);
    doc.tone.basic.shadows = lerp(doc.tone.basic.shadows, preset.tone.basic.shadows, t);
    doc.tone.basic.whites = lerp(doc.tone.basic.whites, preset.tone.basic.whites, t);
    doc.tone.basic.blacks = lerp(doc.tone.basic.blacks, preset.tone.basic.blacks, t);
    if t > 0.5 {
        doc.tone.curves = preset.tone.curves.clone();
    }
    doc.color.global.vibrance = lerp(doc.color.global.vibrance, preset.color.global.vibrance, t);
    doc.color.global.saturation = lerp(doc.color.global.saturation, preset.color.global.saturation, t);
    for idx in 0..8 {
        let pb = preset.color.mixer.bands()[idx];
        let db = doc.color.mixer.band_mut(idx);
        db.hue = lerp(db.hue, pb.hue, t);
        db.saturation = lerp(db.saturation, pb.saturation, t);
        db.luminance = lerp(db.luminance, pb.luminance, t);
    }
    doc.color.grading.shadows.saturation = lerp(doc.color.grading.shadows.saturation, preset.color.grading.shadows.saturation, t);
    doc.color.grading.midtones.saturation = lerp(doc.color.grading.midtones.saturation, preset.color.grading.midtones.saturation, t);
    doc.color.grading.highlights.saturation = lerp(doc.color.grading.highlights.saturation, preset.color.grading.highlights.saturation, t);
    if t > 0.01 {
        doc.color.grading.shadows.hue_degrees = preset.color.grading.shadows.hue_degrees;
        doc.color.grading.midtones.hue_degrees = preset.color.grading.midtones.hue_degrees;
        doc.color.grading.highlights.hue_degrees = preset.color.grading.highlights.hue_degrees;
    }
    doc.presence.texture = lerp(doc.presence.texture, preset.presence.texture, t);
    doc.presence.clarity = lerp(doc.presence.clarity, preset.presence.clarity, t);
    doc.presence.dehaze = lerp(doc.presence.dehaze, preset.presence.dehaze, t);
    doc.effects.post_crop.vignette = lerp(doc.effects.post_crop.vignette, preset.effects.post_crop.vignette, t);
    doc.effects.post_crop.grain = lerp(doc.effects.post_crop.grain, preset.effects.post_crop.grain, t);
}

pub fn render_edit_panel(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let mode = app.develop.panel_mode;
    let tab = app.develop.edit_tab;
    let title = match mode {
        DevelopPanelMode::Crop => "Crop & Geometry",
        DevelopPanelMode::Masking => "Masking",
        DevelopPanelMode::Cleanup => "Cleanup",
        _ => "Develop",
    };

    let body = match mode {
        DevelopPanelMode::Crop => render_geometry_section(app, cx),
        DevelopPanelMode::Masking => render_masking_section(app, cx),
        DevelopPanelMode::Cleanup => render_cleanup_section(app, cx),
        _ => match tab {
            EditTab::Presets => render_presets_tab(app, cx),
            EditTab::Basic => render_basic_tab(app, cx),
            EditTab::Color => render_color_tab(app, cx),
            EditTab::Detail => render_detail_tab(app, cx),
        },
    };

    div()
        .w(px(352.0))
        .h_full()
        .flex_shrink_0()
        .bg(Theme::panel())
        .border_l_1()
        .border_color(Theme::border_subtle())
        .flex()
        .flex_col()
        .relative()
        // Panel header
        .child(
            div()
                .px(px(14.0))
                .py(px(10.0))
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(Theme::text())
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(Theme::text_faint())
                                .child(app.develop.save_status.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(
                            outline_button("ep-batch-btn", "Batch").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.batch_drawer_open = true;
                                    this.refresh_develop_batches(cx);
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            outline_button("ep-reset-all", "Reset all").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.update_develop_doc(
                                        true,
                                        |doc| *doc = DevelopDocumentV3::default(),
                                        cx,
                                    );
                                },
                            )),
                        ),
                ),
        )
        // 4-tab bar when in Edit mode
        .when(mode == DevelopPanelMode::Edit, |el| {
            el.child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .border_b_1()
                    .border_color(Theme::border_subtle())
                    .flex()
                    .gap(px(4.0))
                    .children(
                        [
                            (EditTab::Presets, "Presets"),
                            (EditTab::Basic, "Basic"),
                            (EditTab::Color, "Color"),
                            (EditTab::Detail, "Detail"),
                        ]
                        .into_iter()
                        .map(|(t, lbl)| {
                            ghost_button(
                                gpui::ElementId::Name(format!("ep-tab-{lbl}").into()),
                                lbl,
                                tab == t,
                            )
                            .flex_1()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.develop.edit_tab = t;
                                cx.notify();
                            }))
                        }),
                    ),
            )
        })
        // Scrollable controls body
        .child(
            div()
                .id("edit-panel-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(body)
                .child(render_advanced_drawer(app, cx)),
        )
        // AI Download Consent modal if pending
        .when_some(app.develop.ai_consent_selector.as_deref(), |el, selector| {
            el.child(render_ai_consent_modal(selector, cx))
        })
}

fn render_presets_tab(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let presets = &app.develop.presets;
    let search_q = app.develop.preset_search.trim().to_lowercase();
    let cat_filter = app.develop.preset_category_filter.clone();
    let amount = app.develop.preset_amount;
    let previewing = app.develop.preset_preview_backup.is_some();
    let manage_open = app.develop.preset_manage_open;
    let e_amt = cx.entity().clone();
    let e_amt2 = cx.entity().clone();

    let mut categories: Vec<String> = vec!["all".into()];
    for p in presets {
        if let Some(c) = p.get("category").and_then(Value::as_str)
            && !c.is_empty()
            && !categories.iter().any(|x| x == c)
        {
            categories.push(c.to_owned());
        }
    }

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Search + Favorites + Manage toggle
        .child(app.preset_search_input.clone())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(4.0))
                .child(
                    ghost_button(
                        "preset-fav-only",
                        if app.develop.preset_favorites_only {
                            "★ Favorites"
                        } else {
                            "☆ Favorites"
                        },
                        app.develop.preset_favorites_only,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.develop.preset_favorites_only = !this.develop.preset_favorites_only;
                        cx.notify();
                    })),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(4.0))
                        .child(
                            ghost_button("preset-manage-tog", "Manage", manage_open).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.develop.preset_manage_open = !this.develop.preset_manage_open;
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            outline_button("preset-import-btn", "Import…").on_click(cx.listener(
                                |this, _, _, cx| {
                                    let b = this.backend.clone();
                                    let rt = this.tokio_rt.clone();
                                    cx.spawn(async move |this, cx| {
                                        let _ = rt
                                            .spawn(async move {
                                                b.invoke_with_dialogs("darkroom:develop-presets-import", json!([]))
                                                    .await
                                            })
                                            .await;
                                        let _ = this.update(cx, |app, cx| {
                                            app.refresh_develop_side_data(cx);
                                        });
                                    })
                                    .detach();
                                },
                            )),
                        ),
                ),
        )
        // Category filter chips
        .when(categories.len() > 1, |el| {
            el.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(4.0))
                    .children(categories.into_iter().map(|cat| {
                        let label = if cat == "all" { "All".into() } else { cat.clone() };
                        let active = cat_filter == cat;
                        let c_click = cat.clone();
                        ghost_button(
                            gpui::ElementId::Name(format!("pr-cat-{cat}").into()),
                            label,
                            active,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.develop.preset_category_filter = c_click.clone();
                            cx.notify();
                        }))
                    })),
            )
        })
        // Amount slider (0..100%)
        .child(develop_slider_row(
            DevelopSliderProps {
                id: "preset-amount-sl".into(),
                label: "Amount".into(),
                value: amount,
                min: 0.0,
                max: 100.0,
                step: 1.0,
                reset_value: 100.0,
                suffix: "%",
                precision: 0,
                gradient: None,
                disabled: false,
            },
            move |v, _, cx| {
                e_amt.update(cx, |this, cx| {
                    this.develop.preset_amount = v;
                    cx.notify();
                });
            },
            move |v, _, cx| {
                e_amt2.update(cx, |this, cx| {
                    this.develop.preset_amount = v;
                    cx.notify();
                });
            },
        ))
        // Cancel preview banner if previewing
        .when(previewing, |el| {
            el.child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(Theme::selection())
                    .border_1()
                    .border_color(Theme::accent())
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(Theme::accent())
                            .child("Previewing preset"),
                    )
                    .child(
                        ghost_button("pr-cancel-preview", "Cancel preview", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                if let Some(backup) = this.develop.preset_preview_backup.take() {
                                    this.update_develop_doc(false, |d| *d = backup, cx);
                                }
                            }),
                        ),
                    ),
            )
        })
        // Manage preset creator drawer
        .when(manage_open, |el| {
            el.child(
                div()
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(Theme::panel_raised())
                    .border_1()
                    .border_color(Theme::border_subtle())
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(Theme::text_faint())
                            .child("CREATE USER PRESET"),
                    )
                    .child(app.preset_name_input.clone())
                    .child(
                        primary_button("preset-save-cur", "Create preset from current").on_click(
                            cx.listener(|this, _, _, cx| {
                                let name = this.preset_name_input.read(cx).value().trim().to_owned();
                                let name = if name.is_empty() {
                                    format!("User Preset {}", this.develop.presets.len() + 1)
                                } else {
                                    name
                                };
                                let doc = this.develop.doc.to_json();
                                let backend = this.backend.clone();
                                let rt = this.tokio_rt.clone();
                                this.preset_name_input.update(cx, |i, cx| i.clear(cx));
                                cx.spawn(async move |this, cx| {
                                    let _ = rt
                                        .spawn(async move {
                                            backend
                                                .invoke(
                                                    "darkroom:develop-presets-create",
                                                    json!([{
                                                        "name": name,
                                                        "category": "User",
                                                        "author": "Darkroom",
                                                        "document": doc,
                                                        "ownedFields": ["basic", "mixer", "effects", "tone-curves"],
                                                    }]),
                                                )
                                                .await
                                        })
                                        .await;
                                    let _ = this.update(cx, |app, cx| {
                                        app.refresh_develop_side_data(cx);
                                    });
                                })
                                .detach();
                            }),
                        ),
                    ),
            )
        })
        // Filtered preset list
        .children(
            presets
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    if app.develop.preset_favorites_only
                        && p.get("favorite").and_then(Value::as_bool) != Some(true)
                    {
                        return false;
                    }
                    let cat = p.get("category").and_then(Value::as_str).unwrap_or("General");
                    if cat_filter != "all" && cat != cat_filter {
                        return false;
                    }
                    if !search_q.is_empty() {
                        let name = p
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_lowercase();
                        if !name.contains(&search_q) && !cat.to_lowercase().contains(&search_q) {
                            return false;
                        }
                    }
                    true
                })
                .map(|(idx, preset)| {
                    let pid = preset["id"].as_str().unwrap_or("").to_owned();
                    let name = preset["name"].as_str().unwrap_or("Preset").to_owned();
                    let category = preset["category"].as_str().unwrap_or("General").to_owned();
                    let is_fav = preset["favorite"].as_bool().unwrap_or(false);
                    let is_builtin = preset["builtIn"].as_bool().unwrap_or(false);
                    let p_doc = preset.get("document").cloned();
                    let p_doc_prev = p_doc.clone();
                    let pid_fav = pid.clone();
                    let pid_del = pid.clone();

                    div()
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(Theme::panel_raised())
                        .border_1()
                        .border_color(Theme::border_subtle())
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(Theme::text())
                                        .truncate()
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(Theme::text_faint())
                                        .child(category),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(3.0))
                                .child(
                                    ghost_button(
                                        gpui::ElementId::Name(format!("pr-fav-{idx}").into()),
                                        if is_fav { "★" } else { "☆" },
                                        is_fav,
                                    )
                                    .text_color(if is_fav {
                                        Theme::accent()
                                    } else {
                                        Theme::text_dim()
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let b = this.backend.clone();
                                        let rt = this.tokio_rt.clone();
                                        let id = pid_fav.clone();
                                        cx.spawn(async move |this, cx| {
                                            let _ = rt
                                                .spawn(async move {
                                                    b.invoke(
                                                        "darkroom:develop-presets-favorite",
                                                        json!([{ "id": id, "favorite": !is_fav }]),
                                                    )
                                                    .await
                                                })
                                                .await;
                                            let _ = this.update(cx, |app, cx| {
                                                app.refresh_develop_side_data(cx);
                                            });
                                        })
                                        .detach();
                                    })),
                                )
                                .child(
                                    ghost_button(
                                        gpui::ElementId::Name(format!("pr-prev-{idx}").into()),
                                        "Preview",
                                        false,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(val) = &p_doc_prev
                                            && let Ok(parsed) = DevelopDocumentV3::from_json(val)
                                        {
                                            let base = this
                                                .develop
                                                .preset_preview_backup
                                                .clone()
                                                .unwrap_or_else(|| this.develop.doc.clone());
                                            this.develop.preset_preview_backup = Some(base.clone());
                                            let amt = this.develop.preset_amount;
                                            let mut preview_doc = base;
                                            apply_preset_with_amount(&mut preview_doc, &parsed, amt);
                                            this.update_develop_doc(false, |d| *d = preview_doc, cx);
                                        }
                                    })),
                                )
                                .child(
                                    secondary_button(
                                        gpui::ElementId::Name(format!("pr-apply-{idx}").into()),
                                        "Apply",
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(val) = &p_doc
                                            && let Ok(parsed) = DevelopDocumentV3::from_json(val)
                                        {
                                            let base = this
                                                .develop
                                                .preset_preview_backup
                                                .take()
                                                .unwrap_or_else(|| this.develop.doc.clone());
                                            let amt = this.develop.preset_amount;
                                            let mut next = base;
                                            apply_preset_with_amount(&mut next, &parsed, amt);
                                            this.update_develop_doc(true, |d| *d = next, cx);
                                        }
                                    })),
                                )
                                .when(manage_open && !is_builtin, |el| {
                                    el.child(
                                        ghost_button(
                                            gpui::ElementId::Name(format!("pr-del-{idx}").into()),
                                            "×",
                                            false,
                                        )
                                        .text_color(Theme::red_text())
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let b = this.backend.clone();
                                            let rt = this.tokio_rt.clone();
                                            let id = pid_del.clone();
                                            cx.spawn(async move |this, cx| {
                                                let _ = rt
                                                    .spawn(async move {
                                                        b.invoke(
                                                            "darkroom:develop-presets-delete",
                                                            json!([{ "id": id }]),
                                                        )
                                                        .await
                                                    })
                                                    .await;
                                                let _ = this.update(cx, |app, cx| {
                                                    app.refresh_develop_side_data(cx);
                                                });
                                            })
                                            .detach();
                                        })),
                                    )
                                }),
                        )
                }),
        )
}

fn render_basic_tab(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let doc = &app.develop.doc;
    let wb_mode = doc.color.white_balance.mode.as_str();
    let wb_temp = doc.color.white_balance.adjustment.temperature;
    let wb_tint = doc.color.white_balance.adjustment.tint;
    let b = &doc.tone.basic;
    let p = &doc.presence;

    let e_temp_drag = cx.entity().clone();
    let e_temp_commit = cx.entity().clone();
    let e_tint_drag = cx.entity().clone();
    let e_tint_commit = cx.entity().clone();

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Histogram
        .child(render_histogram_panel(app, cx))
        .child(divider_h())
        // White Balance + Mode selector
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("WHITE BALANCE"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(4.0))
                        .child(
                            ghost_button(
                                "wb-sample-btn",
                                if app.develop.canvas_tool == CanvasTool::WhiteBalance {
                                    "Cancel"
                                } else {
                                    "Sample"
                                },
                                app.develop.canvas_tool == CanvasTool::WhiteBalance,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.develop.canvas_tool =
                                    if this.develop.canvas_tool == CanvasTool::WhiteBalance {
                                        CanvasTool::None
                                    } else {
                                        CanvasTool::WhiteBalance
                                    };
                                cx.notify();
                            })),
                        )
                        .child(ghost_button("wb-auto-btn", "Auto", wb_mode == "auto").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.apply_auto_white_balance(cx);
                            }),
                        )),
                ),
        )
        // WB Mode pills (As shot / Auto / Custom / Sampled)
        .child(
            div()
                .flex()
                .gap(px(3.0))
                .children(
                    [
                        ("current", "As shot"),
                        ("auto", "Auto"),
                        ("custom", "Custom"),
                    ]
                    .into_iter()
                    .map(|(m, lbl)| {
                        let active = wb_mode == m
                            || (m == "custom" && wb_mode == "sampled");
                        let m_owned = m.to_owned();
                        ghost_button(
                            gpui::ElementId::Name(format!("wb-mode-{m}").into()),
                            lbl,
                            active,
                        )
                        .flex_1()
                        .border_1()
                        .border_color(if active {
                            Theme::border()
                        } else {
                            Theme::border_subtle()
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            match m_owned.as_str() {
                                "current" => {
                                    this.update_develop_doc(
                                        true,
                                        |d| d.color.white_balance = Default::default(),
                                        cx,
                                    );
                                }
                                "auto" => this.apply_auto_white_balance(cx),
                                _ => {
                                    let t = this.develop.doc.color.white_balance.adjustment.temperature;
                                    let ti = this.develop.doc.color.white_balance.adjustment.tint;
                                    this.set_wb_sliders(t, ti, true, cx);
                                }
                            }
                        }))
                    }),
                ),
        )
        .child(develop_slider_row(
            DevelopSliderProps {
                id: "wb-temp".into(),
                label: "Warmth".into(),
                value: wb_temp,
                min: -3000.0,
                max: 3000.0,
                step: 1.0,
                reset_value: 0.0,
                suffix: "",
                precision: 0,
                gradient: Some(SliderTrackGradient::temperature()),
                disabled: false,
            },
            move |val, _, cx| {
                e_temp_drag.update(cx, |this, cx| {
                    this.set_wb_sliders(val, this.develop.doc.color.white_balance.adjustment.tint, false, cx);
                });
            },
            move |val, _, cx| {
                e_temp_commit.update(cx, |this, cx| {
                    this.set_wb_sliders(val, this.develop.doc.color.white_balance.adjustment.tint, true, cx);
                });
            },
        ))
        .child(develop_slider_row(
            DevelopSliderProps {
                id: "wb-tint".into(),
                label: "Tint".into(),
                value: wb_tint,
                min: -150.0,
                max: 150.0,
                step: 1.0,
                reset_value: 0.0,
                suffix: "",
                precision: 0,
                gradient: Some(SliderTrackGradient::tint()),
                disabled: false,
            },
            move |val, _, cx| {
                e_tint_drag.update(cx, |this, cx| {
                    this.set_wb_sliders(this.develop.doc.color.white_balance.adjustment.temperature, val, false, cx);
                });
            },
            move |val, _, cx| {
                e_tint_commit.update(cx, |this, cx| {
                    this.set_wb_sliders(this.develop.doc.color.white_balance.adjustment.temperature, val, true, cx);
                });
            },
        ))
        .child(divider_h())
        // Tone section + Auto Tone
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("TONE"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(4.0))
                        .child(ghost_button("tone-auto", "Auto", false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.apply_auto_tone(cx);
                            },
                        )))
                        .child(ghost_button("tone-reset", "Reset", false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.update_develop_doc(
                                    true,
                                    |doc| doc.tone.basic = Default::default(),
                                    cx,
                                );
                            },
                        ))),
                ),
        )
        .child(slider(cx, "sl-exp", "Exposure", b.exposure, -5.0, 5.0, 0.05, 0.0, " EV", 2, None, |d, v| d.tone.basic.exposure = v))
        .child(slider(cx, "sl-con", "Contrast", b.contrast, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.tone.basic.contrast = v))
        .child(slider(cx, "sl-hi", "Highlights", b.highlights, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.tone.basic.highlights = v))
        .child(slider(cx, "sl-sh", "Shadows", b.shadows, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.tone.basic.shadows = v))
        .child(slider(cx, "sl-wh", "Whites", b.whites, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.tone.basic.whites = v))
        .child(slider(cx, "sl-bl", "Blacks", b.blacks, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.tone.basic.blacks = v))
        .child(divider_h())
        // Presence
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("PRESENCE"),
                )
                .child(ghost_button("pres-reset", "Reset", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.update_develop_doc(true, |d| d.presence = PresenceSettings::default(), cx);
                    },
                ))),
        )
        .child(slider(cx, "sl-tex", "Texture", p.texture, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.presence.texture = v))
        .child(slider(cx, "sl-cla", "Clarity", p.clarity, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.presence.clarity = v))
        .child(slider(cx, "sl-deh", "Dehaze", p.dehaze, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.presence.dehaze = v))
        .child(divider_h())
        // Tone Curve
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(Theme::text_dim())
                .child("TONE CURVE"),
        )
        .child(render_tone_curve_editor(app, cx))
}

fn render_color_tab(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let doc = &app.develop.doc;
    let g = &doc.color.global;
    let mixer_mode = app.develop.mixer_mode;
    let entity = cx.entity().clone();
    let profiles = &app.develop.camera_profiles;
    let active_profile_label = match &doc.color.input_profile.selection {
        InputProfileSelection::DecoderDefault => "Decoder Default (Standard)".to_owned(),
        InputProfileSelection::Selected { profile_id, .. } => profiles
            .iter()
            .find(|p| p.get("id").and_then(Value::as_str) == Some(profile_id.as_str()))
            .and_then(|p| p.get("name").and_then(Value::as_str))
            .unwrap_or(profile_id)
            .to_owned(),
        InputProfileSelection::Unavailable { reason } => format!("Unavailable ({reason})"),
    };

    let band_names = [
        ("Red", rgb(0xd9564a)),
        ("Orange", rgb(0xe08a4a)),
        ("Yellow", rgb(0xd9c24a)),
        ("Green", rgb(0x5cb073)),
        ("Aqua", rgb(0x4fb5b5)),
        ("Blue", rgb(0x4f8fc0)),
        ("Purple", rgb(0x9a6ad9)),
        ("Magenta", rgb(0xd45ca8)),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Camera Profile Controls (matching CameraProfileControls.tsx)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("CAMERA PROFILE"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(4.0))
                        .child(ghost_button("prof-rescan", "Rescan", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                let b = this.backend.clone();
                                let rt = this.tokio_rt.clone();
                                cx.spawn(async move |this, cx| {
                                    let _ = rt
                                        .spawn(async move {
                                            b.invoke("darkroom:camera-profiles-rescan", json!([]))
                                                .await
                                        })
                                        .await;
                                    let _ = this.update(cx, |app, cx| {
                                        app.refresh_develop_side_data(cx);
                                    });
                                })
                                .detach();
                            }),
                        ))
                        .child(ghost_button("prof-import", "Import…", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                let b = this.backend.clone();
                                let rt = this.tokio_rt.clone();
                                cx.spawn(async move |this, cx| {
                                    let _ = rt
                                        .spawn(async move {
                                            b.invoke_with_dialogs("darkroom:camera-profiles-import", json!([]))
                                                .await
                                        })
                                        .await;
                                    let _ = this.update(cx, |app, cx| {
                                        app.refresh_develop_side_data(cx);
                                    });
                                })
                                .detach();
                            }),
                        )),
                ),
        )
        .child(
            div()
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(Theme::panel_raised())
                .border_1()
                .border_color(Theme::border_subtle())
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(Theme::text())
                                .truncate()
                                .child(active_profile_label),
                        )
                        .child(
                            ghost_button(
                                "prof-use-decoder",
                                "Use decoder",
                                matches!(
                                    doc.color.input_profile.selection,
                                    InputProfileSelection::DecoderDefault
                                ),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.update_develop_doc(
                                    true,
                                    |d| d.color.input_profile = Default::default(),
                                    cx,
                                );
                            })),
                        ),
                )
                .when(!profiles.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(4.0))
                            .children(profiles.iter().enumerate().take(8).map(|(pi, prof)| {
                                let pid = prof["id"].as_str().unwrap_or("").to_owned();
                                let rev = prof["revision"].as_str().unwrap_or("1").to_owned();
                                let pname = prof["name"].as_str().unwrap_or("Profile").to_owned();
                                let is_sel = matches!(
                                    &doc.color.input_profile.selection,
                                    InputProfileSelection::Selected { profile_id, .. } if profile_id == &pid
                                );
                                ghost_button(
                                    gpui::ElementId::Name(format!("prof-sel-{pi}").into()),
                                    pname,
                                    is_sel,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let pid_c = pid.clone();
                                    let rev_c = rev.clone();
                                    this.update_develop_doc(
                                        true,
                                        |d| {
                                            d.color.input_profile.selection =
                                                InputProfileSelection::Selected {
                                                    profile_id: pid_c,
                                                    profile_revision: rev_c,
                                                };
                                        },
                                        cx,
                                    );
                                }))
                            })),
                    )
                }),
        )
        .child(divider_h())
        // Global Color + Reset
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("COLOR"),
                )
                .child(ghost_button("color-global-reset", "Reset", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.update_develop_doc(true, |d| d.color.global = Default::default(), cx);
                    },
                ))),
        )
        .child(slider(
            cx,
            "sl-vib",
            "Vibrance",
            g.vibrance,
            -100.0,
            100.0,
            1.0,
            0.0,
            "",
            0,
            Some(SliderTrackGradient::vibrance()),
            |d, v| d.color.global.vibrance = v,
        ))
        .child(slider(
            cx,
            "sl-sat",
            "Saturation",
            g.saturation,
            -100.0,
            100.0,
            1.0,
            0.0,
            "",
            0,
            Some(SliderTrackGradient::saturation()),
            |d, v| d.color.global.saturation = v,
        ))
        .child(divider_h())
        // Point Color (all 10 sliders + enable toggle)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("POINT COLOR"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(4.0))
                        .child(
                            ghost_button(
                                "pc-sample",
                                if app.develop.canvas_tool == CanvasTool::PointColor {
                                    "Cancel"
                                } else {
                                    "Sample"
                                },
                                app.develop.canvas_tool == CanvasTool::PointColor,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.develop.canvas_tool =
                                    if this.develop.canvas_tool == CanvasTool::PointColor {
                                        CanvasTool::None
                                    } else {
                                        CanvasTool::PointColor
                                    };
                                cx.notify();
                            })),
                        )
                        .child(ghost_button("pc-add", "+ Add", false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.update_develop_doc(
                                    true,
                                    |d| {
                                        if d.color.point_color.adjustments.len() < 8 {
                                            d.color.point_color.adjustments.push(PointColorAdjustment {
                                                id: format!("pc-{}", uuid::Uuid::new_v4()),
                                                enabled: true,
                                                source_hue_degrees: 30.0,
                                                source_saturation: 0.5,
                                                source_luminance: 0.5,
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
                            },
                        ))),
                ),
        )
        .children(doc.color.point_color.adjustments.iter().enumerate().map(|(i, adj)| {
            let e_en = entity.clone();
            div()
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(Theme::panel_raised())
                .border_1()
                .border_color(Theme::border_subtle())
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(checkbox_row(
                            gpui::ElementId::Name(format!("pc-en-{i}").into()),
                            format!("Point {} (H {:.0}°)", i + 1, adj.source_hue_degrees),
                            adj.enabled,
                            move |checked, _, cx| {
                                e_en.update(cx, |this, cx| {
                                    this.update_develop_doc(
                                        true,
                                        |d| {
                                            if let Some(a) = d.color.point_color.adjustments.get_mut(i) {
                                                a.enabled = checked;
                                            }
                                        },
                                        cx,
                                    );
                                });
                            },
                        ))
                        .child(
                            ghost_button(
                                gpui::ElementId::Name(format!("pc-del-{i}").into()),
                                "Remove",
                                false,
                            )
                            .text_color(Theme::red_text())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.update_develop_doc(
                                    true,
                                    |d| {
                                        if i < d.color.point_color.adjustments.len() {
                                            d.color.point_color.adjustments.remove(i);
                                        }
                                    },
                                    cx,
                                );
                            })),
                        ),
                )
                .child(slider(cx, format!("pc-sh-{i}"), "Source hue", adj.source_hue_degrees, 0.0, 360.0, 1.0, 30.0, "°", 0, None, move |d, v| {
                    if let Some(a) = d.color.point_color.adjustments.get_mut(i) { a.source_hue_degrees = v; }
                }))
                .child(slider(cx, format!("pc-ssrc-{i}"), "Source sat", adj.source_saturation, 0.0, 1.0, 0.01, 0.5, "", 2, None, move |d, v| {
                    if let Some(a) = d.color.point_color.adjustments.get_mut(i) { a.source_saturation = v; }
                }))
                .child(slider(cx, format!("pc-lsrc-{i}"), "Source lum", adj.source_luminance, 0.0, 1.0, 0.01, 0.5, "", 2, None, move |d, v| {
                    if let Some(a) = d.color.point_color.adjustments.get_mut(i) { a.source_luminance = v; }
                }))
                .child(slider(cx, format!("pc-hr-{i}"), "Hue range", adj.hue_range_degrees, 5.0, 180.0, 1.0, 30.0, "°", 0, None, move |d, v| {
                    if let Some(a) = d.color.point_color.adjustments.get_mut(i) { a.hue_range_degrees = v; }
                }))
                .child(slider(cx, format!("pc-sr-{i}"), "Sat range", adj.saturation_range, 0.05, 1.0, 0.01, 0.35, "", 2, None, move |d, v| {
                    if let Some(a) = d.color.point_color.adjustments.get_mut(i) { a.saturation_range = v; }
                }))
                .child(slider(cx, format!("pc-lr-{i}"), "Lum range", adj.luminance_range, 0.05, 1.0, 0.01, 0.35, "", 2, None, move |d, v| {
                    if let Some(a) = d.color.point_color.adjustments.get_mut(i) { a.luminance_range = v; }
                }))
                .child(slider(cx, format!("pc-fo-{i}"), "Falloff", adj.falloff, 0.0, 1.0, 0.01, 0.5, "", 2, None, move |d, v| {
                    if let Some(a) = d.color.point_color.adjustments.get_mut(i) { a.falloff = v; }
                }))
                .child(slider(cx, format!("pc-hs-{i}"), "Hue shift", adj.hue_shift_degrees, -180.0, 180.0, 1.0, 0.0, "°", 0, None, move |d, v| {
                    if let Some(a) = d.color.point_color.adjustments.get_mut(i) { a.hue_shift_degrees = v; }
                }))
                .child(slider(cx, format!("pc-ss-{i}"), "Sat shift", adj.saturation_shift, -1.0, 1.0, 0.01, 0.0, "", 2, None, move |d, v| {
                    if let Some(a) = d.color.point_color.adjustments.get_mut(i) { a.saturation_shift = v; }
                }))
                .child(slider(cx, format!("pc-ls-{i}"), "Lum shift", adj.luminance_shift, -1.0, 1.0, 0.01, 0.0, "", 2, None, move |d, v| {
                    if let Some(a) = d.color.point_color.adjustments.get_mut(i) { a.luminance_shift = v; }
                }))
        }))
        .child(divider_h())
        // Color Mixer / HSL
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("COLOR MIXER (HSL)"),
                )
                .child(ghost_button("mix-reset", "Reset", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.update_develop_doc(true, |d| d.color.mixer = Default::default(), cx);
                    },
                ))),
        )
        .child(
            div()
                .flex()
                .gap(px(4.0))
                .children(
                    [
                        (MixerMode::Hue, "Hue"),
                        (MixerMode::Saturation, "Saturation"),
                        (MixerMode::Luminance, "Luminance"),
                    ]
                    .into_iter()
                    .map(|(m, lbl)| {
                        ghost_button(
                            gpui::ElementId::Name(format!("mix-mode-{lbl}").into()),
                            lbl,
                            mixer_mode == m,
                        )
                        .flex_1()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.develop.mixer_mode = m;
                            cx.notify();
                        }))
                    }),
                ),
        )
        .children(band_names.into_iter().enumerate().map(|(idx, (lbl, _col))| {
            let band = doc.color.mixer.bands()[idx];
            let val = match mixer_mode {
                MixerMode::Hue => band.hue,
                MixerMode::Saturation => band.saturation,
                MixerMode::Luminance => band.luminance,
            };
            let id = format!("mix-{idx}-{mixer_mode:?}");
            let grad = if mixer_mode == MixerMode::Hue {
                Some(SliderTrackGradient::mixer_hue_band(idx))
            } else {
                None
            };
            slider(
                cx,
                id,
                lbl,
                val,
                -100.0,
                100.0,
                1.0,
                0.0,
                "",
                0,
                grad,
                move |d, v| {
                    let b = d.color.mixer.band_mut(idx);
                    match mixer_mode {
                        MixerMode::Hue => b.hue = v,
                        MixerMode::Saturation => b.saturation = v,
                        MixerMode::Luminance => b.luminance = v,
                    }
                },
            )
        }))
        .child(divider_h())
        // Monochrome B&W
        .child({
            let e = entity.clone();
            checkbox_row(
                "mono-toggle",
                "Black & White (Neutral profile)",
                doc.color.monochrome.enabled,
                move |checked, _, cx| {
                    e.update(cx, |this, cx| {
                        this.update_develop_doc(true, |d| d.color.monochrome.enabled = checked, cx);
                    });
                },
            )
        })
        .when(doc.color.monochrome.enabled, |el| {
            let m = &doc.color.monochrome.mixer;
            el.child(slider(cx, "bw-r", "Red", m.red, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.color.monochrome.mixer.red = v))
                .child(slider(cx, "bw-o", "Orange", m.orange, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.color.monochrome.mixer.orange = v))
                .child(slider(cx, "bw-y", "Yellow", m.yellow, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.color.monochrome.mixer.yellow = v))
                .child(slider(cx, "bw-g", "Green", m.green, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.color.monochrome.mixer.green = v))
                .child(slider(cx, "bw-a", "Aqua", m.aqua, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.color.monochrome.mixer.aqua = v))
                .child(slider(cx, "bw-b", "Blue", m.blue, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.color.monochrome.mixer.blue = v))
                .child(slider(cx, "bw-p", "Purple", m.purple, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.color.monochrome.mixer.purple = v))
                .child(slider(cx, "bw-m", "Magenta", m.magenta, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.color.monochrome.mixer.magenta = v))
        })
        .child(divider_h())
        // Color Grading
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("COLOR GRADING"),
                )
                .child(ghost_button("grade-reset", "Reset", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.update_develop_doc(true, |d| d.color.grading = ColorGradingSettings::default(), cx);
                    },
                ))),
        )
        .child(slider(cx, "gr-sh-h", "Shadows Hue", doc.color.grading.shadows.hue_degrees, 0.0, 360.0, 1.0, 0.0, "°", 0, None, |d, v| d.color.grading.shadows.hue_degrees = v))
        .child(slider(cx, "gr-sh-s", "Shadows Sat", doc.color.grading.shadows.saturation, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.color.grading.shadows.saturation = v))
        .child(slider(cx, "gr-sh-l", "Shadows Lum", doc.color.grading.shadows.luminance, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.color.grading.shadows.luminance = v))
        .child(slider(cx, "gr-md-h", "Midtones Hue", doc.color.grading.midtones.hue_degrees, 0.0, 360.0, 1.0, 0.0, "°", 0, None, |d, v| d.color.grading.midtones.hue_degrees = v))
        .child(slider(cx, "gr-md-s", "Midtones Sat", doc.color.grading.midtones.saturation, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.color.grading.midtones.saturation = v))
        .child(slider(cx, "gr-md-l", "Midtones Lum", doc.color.grading.midtones.luminance, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.color.grading.midtones.luminance = v))
        .child(slider(cx, "gr-hi-h", "Highlights H", doc.color.grading.highlights.hue_degrees, 0.0, 360.0, 1.0, 0.0, "°", 0, None, |d, v| d.color.grading.highlights.hue_degrees = v))
        .child(slider(cx, "gr-hi-s", "Highlights S", doc.color.grading.highlights.saturation, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.color.grading.highlights.saturation = v))
        .child(slider(cx, "gr-hi-l", "Highlights L", doc.color.grading.highlights.luminance, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.color.grading.highlights.luminance = v))
        .child(slider(cx, "gr-blend", "Blending", doc.color.grading.blending, 0.0, 100.0, 1.0, 50.0, "", 0, None, |d, v| d.color.grading.blending = v))
        .child(slider(cx, "gr-bal", "Balance", doc.color.grading.balance, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.color.grading.balance = v))
}

fn render_detail_tab(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let doc = &app.develop.doc;
    let opt = &doc.optics;
    let nr = &doc.detail.noise_reduction;
    let sh = &doc.detail.sharpening;
    let fx = &doc.effects.post_crop;
    let an = app.workspace.analysis_by_entry_id.get(&app.develop.entry_id);
    let lens_name = an
        .and_then(|a| a.get("lens").and_then(Value::as_str))
        .unwrap_or("No embedded lens metadata");
    let auto_profile = matches!(opt.profile, LensProfileSelection::Automatic);
    let e_lp = cx.entity().clone();

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Optics + Lens Profile Card + 3 Defringe Hue/Range sliders
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("OPTICS"),
                )
                .child(ghost_button("opt-reset", "Reset", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.update_develop_doc(true, |d| d.optics = PersistedOptics::default(), cx);
                    },
                ))),
        )
        .child(
            div()
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(Theme::panel_raised())
                .border_1()
                .border_color(Theme::border_subtle())
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(checkbox_row(
                    "opt-lens-auto",
                    "Enable lens profile corrections",
                    auto_profile,
                    move |checked, _, cx| {
                        e_lp.update(cx, |this, cx| {
                            this.update_develop_doc(
                                true,
                                |d| {
                                    d.optics.profile = if checked {
                                        LensProfileSelection::Automatic
                                    } else {
                                        LensProfileSelection::Off
                                    };
                                },
                                cx,
                            );
                        });
                    },
                ))
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(Theme::text_faint())
                        .truncate()
                        .child(lens_name.to_owned()),
                ),
        )
        .child(slider(cx, "opt-dist", "Distortion", opt.manual_distortion, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.optics.manual_distortion = v))
        .child(slider(cx, "opt-def", "Defringe", opt.defringe.amount, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.optics.defringe.amount = v))
        .child(slider(cx, "opt-def-p", "Purple hue", opt.defringe.purple_hue_degrees, 240.0, 350.0, 1.0, 300.0, "°", 0, None, |d, v| d.optics.defringe.purple_hue_degrees = v))
        .child(slider(cx, "opt-def-g", "Green hue", opt.defringe.green_hue_degrees, 60.0, 180.0, 1.0, 120.0, "°", 0, None, |d, v| d.optics.defringe.green_hue_degrees = v))
        .child(slider(cx, "opt-def-r", "Hue range", opt.defringe.hue_range_degrees, 5.0, 90.0, 1.0, 30.0, "°", 0, None, |d, v| d.optics.defringe.hue_range_degrees = v))
        .child(divider_h())
        // Noise Reduction + Reset
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("NOISE REDUCTION"),
                )
                .child(ghost_button("nr-reset", "Reset", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.update_develop_doc(true, |d| d.detail.noise_reduction = Default::default(), cx);
                    },
                ))),
        )
        .child(slider(cx, "nr-lum", "Luminance", nr.noise_reduction, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.detail.noise_reduction.noise_reduction = v))
        .child(slider(cx, "nr-det", "Detail", nr.noise_detail, 0.0, 100.0, 1.0, 50.0, "", 0, None, |d, v| d.detail.noise_reduction.noise_detail = v))
        .child(slider(cx, "nr-con", "Contrast", nr.noise_contrast, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.detail.noise_reduction.noise_contrast = v))
        .child(slider(cx, "nr-col", "Color", nr.color_noise_reduction, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.detail.noise_reduction.color_noise_reduction = v))
        .child(slider(cx, "nr-cdet", "Color detail", nr.color_noise_detail, 0.0, 100.0, 1.0, 50.0, "", 0, None, |d, v| d.detail.noise_reduction.color_noise_detail = v))
        .child(slider(cx, "nr-sm", "Smoothness", nr.color_noise_smoothness, 0.0, 100.0, 1.0, 50.0, "", 0, None, |d, v| d.detail.noise_reduction.color_noise_smoothness = v))
        .child(divider_h())
        // Sharpening + Reset
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("SHARPENING"),
                )
                .child(ghost_button("sh-reset", "Reset", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.update_develop_doc(true, |d| d.detail.sharpening = Default::default(), cx);
                    },
                ))),
        )
        .child(slider(cx, "sh-amt", "Amount", sh.sharpening, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.detail.sharpening.sharpening = v))
        .child(slider(cx, "sh-rad", "Radius", sh.sharpen_radius, 0.5, 3.0, 0.1, 1.0, "", 1, None, |d, v| d.detail.sharpening.sharpen_radius = v))
        .child(slider(cx, "sh-det", "Detail", sh.sharpen_detail, 0.0, 100.0, 1.0, 25.0, "", 0, None, |d, v| d.detail.sharpening.sharpen_detail = v))
        .child(slider(cx, "sh-msk", "Masking", sh.sharpen_masking, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.detail.sharpening.sharpen_masking = v))
        .child(divider_h())
        // Post-crop Effects
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("EFFECTS"),
                )
                .child(ghost_button("fx-reset", "Reset", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.update_develop_doc(true, |d| d.effects.post_crop = PostCropEffects::default(), cx);
                    },
                ))),
        )
        .child(slider(cx, "fx-vig", "Vignette", fx.vignette, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.effects.post_crop.vignette = v))
        .child(slider(cx, "fx-mid", "Midpoint", fx.vignette_midpoint, 0.0, 100.0, 1.0, 50.0, "", 0, None, |d, v| d.effects.post_crop.vignette_midpoint = v))
        .child(slider(cx, "fx-rnd", "Roundness", fx.vignette_roundness, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.effects.post_crop.vignette_roundness = v))
        .child(slider(cx, "fx-fth", "Feather", fx.vignette_feather, 0.0, 100.0, 1.0, 50.0, "", 0, None, |d, v| d.effects.post_crop.vignette_feather = v))
        .child(slider(cx, "fx-hi", "Highlights", fx.vignette_highlights, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.effects.post_crop.vignette_highlights = v))
        .child(slider(cx, "fx-grn", "Grain", fx.grain, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.effects.post_crop.grain = v))
        .child(slider(cx, "fx-gsz", "Grain size", fx.grain_size, 0.0, 100.0, 1.0, 25.0, "", 0, None, |d, v| d.effects.post_crop.grain_size = v))
        .child(slider(cx, "fx-grg", "Roughness", fx.grain_roughness, 0.0, 100.0, 1.0, 50.0, "", 0, None, |d, v| d.effects.post_crop.grain_roughness = v))
}

fn apply_aspect_ratio_to_crop(app: &mut DarkroomApp, ratio_wh: f64, cx: &mut Context<DarkroomApp>) {
    let img_ar = app
        .develop
        .source
        .as_ref()
        .map(|s| s.width as f64 / s.height.max(1) as f64)
        .unwrap_or(1.5);
    let norm_ar = (ratio_wh / img_ar.max(0.05)).clamp(0.1, 10.0);
    app.update_develop_doc(
        true,
        |d| {
            d.geometry.crop.enabled = true;
            let cx_mid = d.geometry.crop.x + d.geometry.crop.width * 0.5;
            let cy_mid = d.geometry.crop.y + d.geometry.crop.height * 0.5;
            let (mut w, mut h) = if norm_ar >= 1.0 {
                (d.geometry.crop.width, d.geometry.crop.width / norm_ar)
            } else {
                (d.geometry.crop.height * norm_ar, d.geometry.crop.height)
            };
            if w > 1.0 {
                h /= w;
                w = 1.0;
            }
            if h > 1.0 {
                w /= h;
                h = 1.0;
            }
            d.geometry.crop.width = w.clamp(0.05, 1.0);
            d.geometry.crop.height = h.clamp(0.05, 1.0);
            d.geometry.crop.x = (cx_mid - d.geometry.crop.width * 0.5).clamp(0.0, 1.0 - d.geometry.crop.width);
            d.geometry.crop.y = (cy_mid - d.geometry.crop.height * 0.5).clamp(0.0, 1.0 - d.geometry.crop.height);
        },
        cx,
    );
}

fn render_geometry_section(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let g = &app.develop.doc.geometry;
    let entity = cx.entity().clone();
    let crop_disabled = !g.crop.enabled;
    let aspect = app.develop.crop_aspect_preset.clone();
    let e_cw = cx.entity().clone();
    let e_cw2 = cx.entity().clone();
    let e_ch = cx.entity().clone();
    let e_ch2 = cx.entity().clone();

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("ORIENTATION"),
                )
                .child(ghost_button("geo-reset", "Reset", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.develop.crop_aspect_preset = "free".into();
                        this.update_develop_doc(true, |d| d.geometry = PersistedGeometry::default(), cx);
                    },
                ))),
        )
        .child(
            div()
                .flex()
                .gap(px(6.0))
                .child(
                    secondary_button("geo-rot-l", "↺ 90°").flex_1().on_click(cx.listener(
                        |this, _, _, cx| {
                            this.update_develop_doc(
                                true,
                                |d| d.geometry.orientation.quarter_turns = (d.geometry.orientation.quarter_turns + 3) % 4,
                                cx,
                            );
                        },
                    )),
                )
                .child(
                    secondary_button("geo-rot-r", "↻ 90°").flex_1().on_click(cx.listener(
                        |this, _, _, cx| {
                            this.update_develop_doc(
                                true,
                                |d| d.geometry.orientation.quarter_turns = (d.geometry.orientation.quarter_turns + 1) % 4,
                                cx,
                            );
                        },
                    )),
                )
                .child(
                    ghost_button("geo-fliph", "Flip H", g.orientation.flip_horizontal).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.update_develop_doc(
                                true,
                                |d| d.geometry.orientation.flip_horizontal = !d.geometry.orientation.flip_horizontal,
                                cx,
                            );
                        }),
                    ),
                )
                .child(
                    ghost_button("geo-flipv", "Flip V", g.orientation.flip_vertical).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.update_develop_doc(
                                true,
                                |d| d.geometry.orientation.flip_vertical = !d.geometry.orientation.flip_vertical,
                                cx,
                            );
                        }),
                    ),
                ),
        )
        // Fine angle -180..180 matching Tauri
        .child(slider(cx, "geo-angle", "Fine angle", g.orientation.fine_angle_degrees, -180.0, 180.0, 0.1, 0.0, "°", 1, None, |d, v| {
            d.geometry.orientation.fine_angle_degrees = v;
        }))
        .child(divider_h())
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(Theme::text_dim())
                .child("PERSPECTIVE"),
        )
        .child(slider(cx, "geo-ph", "Horizontal", g.manual_perspective.horizontal, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| {
            d.geometry.manual_perspective.horizontal = v;
            d.geometry.manual_perspective.matrix = manual_perspective_homography(v, d.geometry.manual_perspective.vertical);
        }))
        .child(slider(cx, "geo-pv", "Vertical", g.manual_perspective.vertical, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| {
            d.geometry.manual_perspective.vertical = v;
            d.geometry.manual_perspective.matrix = manual_perspective_homography(d.geometry.manual_perspective.horizontal, v);
        }))
        .child({
            let e = entity.clone();
            checkbox_row("geo-constrain", "Constrain crop to image bounds", g.constrain_crop, move |checked, _, cx| {
                e.update(cx, |this, cx| {
                    this.update_develop_doc(true, |d| d.geometry.constrain_crop = checked, cx);
                });
            })
        })
        .child(divider_h())
        .child(
            div()
                .text_size(px(10.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(Theme::text_dim())
                .child("CROP & ASPECT RATIO"),
        )
        .child({
            let e = entity.clone();
            checkbox_row("geo-crop-en", "Enable crop", g.crop.enabled, move |checked, _, cx| {
                e.update(cx, |this, cx| {
                    this.update_develop_doc(true, |d| d.geometry.crop.enabled = checked, cx);
                });
            })
        })
        // Aspect Ratio Presets (Original, Free, 1:1, 4:3, 3:2, 16:9, 5:4, 2:3, 9:16, Custom)
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(4.0))
                .children(
                    [
                        ("free", "Free"),
                        ("original", "Original"),
                        ("1:1", "1:1"),
                        ("4:3", "4:3"),
                        ("3:2", "3:2"),
                        ("16:9", "16:9"),
                        ("5:4", "5:4"),
                        ("2:3", "2:3"),
                        ("9:16", "9:16"),
                        ("custom", "Custom"),
                    ]
                    .into_iter()
                    .map(|(key, lbl)| {
                        let k = key.to_owned();
                        ghost_button(
                            gpui::ElementId::Name(format!("crop-ar-{key}").into()),
                            lbl,
                            aspect == key,
                        )
                        .border_1()
                        .border_color(if aspect == key {
                            Theme::accent()
                        } else {
                            Theme::border_subtle()
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.develop.crop_aspect_preset = k.clone();
                            let ratio = match k.as_str() {
                                "original" => this
                                    .develop
                                    .source
                                    .as_ref()
                                    .map(|s| s.width as f64 / s.height.max(1) as f64),
                                "1:1" => Some(1.0),
                                "4:3" => Some(4.0 / 3.0),
                                "3:2" => Some(3.0 / 2.0),
                                "16:9" => Some(16.0 / 9.0),
                                "5:4" => Some(5.0 / 4.0),
                                "2:3" => Some(2.0 / 3.0),
                                "9:16" => Some(9.0 / 16.0),
                                "custom" => Some(
                                    this.develop.crop_custom_w / this.develop.crop_custom_h.max(0.1),
                                ),
                                _ => None,
                            };
                            if let Some(r) = ratio {
                                apply_aspect_ratio_to_crop(this, r, cx);
                            } else {
                                cx.notify();
                            }
                        }))
                    }),
                ),
        )
        .when(aspect == "custom", |el| {
            el.child(develop_slider_row(
                DevelopSliderProps {
                    id: "crop-custom-w".into(),
                    label: "Aspect W".into(),
                    value: app.develop.crop_custom_w,
                    min: 1.0,
                    max: 24.0,
                    step: 0.5,
                    reset_value: 4.0,
                    suffix: "",
                    precision: 1,
                    gradient: None,
                    disabled: false,
                },
                move |v, _, cx| {
                    e_cw.update(cx, |this, cx| {
                        this.develop.crop_custom_w = v;
                        let r = v / this.develop.crop_custom_h.max(0.1);
                        apply_aspect_ratio_to_crop(this, r, cx);
                    });
                },
                move |v, _, cx| {
                    e_cw2.update(cx, |this, cx| {
                        this.develop.crop_custom_w = v;
                        let r = v / this.develop.crop_custom_h.max(0.1);
                        apply_aspect_ratio_to_crop(this, r, cx);
                    });
                },
            ))
            .child(develop_slider_row(
                DevelopSliderProps {
                    id: "crop-custom-h".into(),
                    label: "Aspect H".into(),
                    value: app.develop.crop_custom_h,
                    min: 1.0,
                    max: 24.0,
                    step: 0.5,
                    reset_value: 3.0,
                    suffix: "",
                    precision: 1,
                    gradient: None,
                    disabled: false,
                },
                move |v, _, cx| {
                    e_ch.update(cx, |this, cx| {
                        this.develop.crop_custom_h = v;
                        let r = this.develop.crop_custom_w / v.max(0.1);
                        apply_aspect_ratio_to_crop(this, r, cx);
                    });
                },
                move |v, _, cx| {
                    e_ch2.update(cx, |this, cx| {
                        this.develop.crop_custom_h = v;
                        let r = this.develop.crop_custom_w / v.max(0.1);
                        apply_aspect_ratio_to_crop(this, r, cx);
                    });
                },
            ))
        })
        .child(slider_dis(cx, "crop-x", "Left", g.crop.x, 0.0, (1.0 - g.crop.width).max(0.01), 0.01, 0.0, "", 2, None, crop_disabled, |d, v| {
            d.geometry.crop.x = v.min(1.0 - d.geometry.crop.width);
        }))
        .child(slider_dis(cx, "crop-y", "Top", g.crop.y, 0.0, (1.0 - g.crop.height).max(0.01), 0.01, 0.0, "", 2, None, crop_disabled, |d, v| {
            d.geometry.crop.y = v.min(1.0 - d.geometry.crop.height);
        }))
        .child(slider_dis(cx, "crop-w", "Width", g.crop.width, 0.05, 1.0, 0.01, 1.0, "", 2, None, crop_disabled, |d, v| {
            d.geometry.crop.width = v;
            if d.geometry.crop.x + v > 1.0 { d.geometry.crop.x = (1.0 - v).max(0.0); }
        }))
        .child(slider_dis(cx, "crop-h", "Height", g.crop.height, 0.05, 1.0, 0.01, 1.0, "", 2, None, crop_disabled, |d, v| {
            d.geometry.crop.height = v;
            if d.geometry.crop.y + v > 1.0 { d.geometry.crop.y = (1.0 - v).max(0.0); }
        }))
}

fn describe_mask_expr(expr: &MaskExpression) -> String {
    match expr {
        MaskExpression::Source { source, enabled, .. } => {
            let tag = match source {
                MaskSource::Brush { strokes, .. } => format!("Brush ({} strokes)", strokes.len()),
                MaskSource::LinearGradient { .. } => "Linear Gradient".into(),
                MaskSource::RadialGradient { .. } => "Radial Gradient".into(),
                MaskSource::LuminanceRange { .. } => "Luminance Range".into(),
                MaskSource::ColorRange { .. } => "Color Range".into(),
                MaskSource::DepthRange { .. } => "Depth Range".into(),
                MaskSource::AiMatte { selector, .. } => format!("AI {selector}"),
            };
            if *enabled { tag } else { format!("{tag} (off)") }
        }
        MaskExpression::Combine { operation, left, right, .. } => {
            format!("{} {} {}", describe_mask_expr(left), operation.to_uppercase(), describe_mask_expr(right))
        }
        MaskExpression::Invert { child, .. } => format!("Invert({})", describe_mask_expr(child)),
    }
}

fn combine_into_selected_mask(
    app: &mut DarkroomApp,
    mask_id: &str,
    operation: &str,
    new_source: MaskSource,
    cx: &mut Context<DarkroomApp>,
) {
    let target = mask_id.to_owned();
    let op = operation.to_owned();
    app.update_develop_doc(
        true,
        |d| {
            if let Some(mask) = d.local.masks.iter_mut().find(|m| m.id == target) {
                let prev = mask.expression.clone();
                let new_id = format!("expr-{}", uuid::Uuid::new_v4());
                mask.expression = MaskExpression::Combine {
                    id: format!("comb-{}", uuid::Uuid::new_v4()),
                    enabled: true,
                    operation: op,
                    left: Box::new(prev),
                    right: Box::new(MaskExpression::Source {
                        id: new_id,
                        enabled: true,
                        source: new_source,
                    }),
                };
            }
        },
        cx,
    );
}

fn render_masking_section(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let masks = &app.develop.doc.local.masks;
    let sel_id = app
        .develop
        .selected_mask_id
        .clone()
        .or_else(|| masks.first().map(|m| m.id.clone()));
    let selected_mask = sel_id
        .as_deref()
        .and_then(|id| masks.iter().find(|m| m.id == id));

    let subj_status = app
        .develop
        .ai_subject_state
        .as_ref()
        .and_then(|s| s.get("status").and_then(Value::as_str))
        .unwrap_or("not-installed");
    let sky_status = app
        .develop
        .ai_sky_state
        .as_ref()
        .and_then(|s| s.get("status").and_then(Value::as_str))
        .unwrap_or("not-installed");

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // AI Subject & Sky Selection + Model cache drawer
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("AI SELECTION (LOCAL ONNX)"),
                )
                .child(
                    ghost_button(
                        "ai-cache-toggle",
                        "Model cache",
                        app.develop.ai_cache_drawer_open,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.develop.ai_cache_drawer_open = !this.develop.ai_cache_drawer_open;
                        cx.notify();
                    })),
                ),
        )
        .child(
            div()
                .flex()
                .gap(px(6.0))
                .child(
                    primary_button("ai-subject-btn", "Select Subject").flex_1().on_click(
                        cx.listener(|this, _, _, cx| {
                            trigger_ai_mask(this, "subject", cx);
                        }),
                    ),
                )
                .child(
                    primary_button("ai-sky-btn", "Select Sky").flex_1().on_click(
                        cx.listener(|this, _, _, cx| {
                            trigger_ai_mask(this, "sky", cx);
                        }),
                    ),
                ),
        )
        .when(app.develop.ai_cache_drawer_open, |el| {
            el.child(
                div()
                    .p(px(8.0))
                    .rounded(px(6.0))
                    .bg(Theme::panel_raised())
                    .border_1()
                    .border_color(Theme::border_subtle())
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(11.0))
                            .child(div().text_color(Theme::text_muted()).child("Subject ONNX"))
                            .child(
                                div()
                                    .font_family(Theme::mono_font())
                                    .text_color(if subj_status == "installed" {
                                        Theme::emerald_text()
                                    } else {
                                        Theme::text_faint()
                                    })
                                    .child(subj_status.to_owned()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(11.0))
                            .child(div().text_color(Theme::text_muted()).child("Sky ONNX"))
                            .child(
                                div()
                                    .font_family(Theme::mono_font())
                                    .text_color(if sky_status == "installed" {
                                        Theme::emerald_text()
                                    } else {
                                        Theme::text_faint()
                                    })
                                    .child(sky_status.to_owned()),
                            ),
                    ),
            )
        })
        .when_some(app.develop.ai_busy.clone(), |el, msg| {
            el.child(div().text_size(px(11.0)).text_color(Theme::accent()).child(msg))
        })
        .child(divider_h())
        // Manual & Range mask creation + Reset masks
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("ADD MASK"),
                )
                .when(!masks.is_empty(), |el| {
                    el.child(ghost_button("mk-reset-all", "Reset masks", false).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.develop.selected_mask_id = None;
                            this.update_develop_doc(true, |d| d.local.masks.clear(), cx);
                        }),
                    ))
                }),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(4.0))
                .child(
                    ghost_button("mk-brush", "Brush (K)", app.develop.canvas_tool == CanvasTool::MaskBrush)
                        .border_1()
                        .border_color(Theme::border_subtle())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.develop.canvas_tool = CanvasTool::MaskBrush;
                            cx.notify();
                        })),
                )
                .child(
                    ghost_button("mk-lin", "Linear (M)", app.develop.canvas_tool == CanvasTool::MaskLinear)
                        .border_1()
                        .border_color(Theme::border_subtle())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.develop.canvas_tool = CanvasTool::MaskLinear;
                            cx.notify();
                        })),
                )
                .child(
                    ghost_button("mk-rad", "Radial (⇧M)", app.develop.canvas_tool == CanvasTool::MaskRadial)
                        .border_1()
                        .border_color(Theme::border_subtle())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.develop.canvas_tool = CanvasTool::MaskRadial;
                            cx.notify();
                        })),
                )
                .child(
                    outline_button("mk-luma", "Luminance Range").on_click(cx.listener(
                        |this, _, _, cx| {
                            let mid = format!("mask-{}", uuid::Uuid::new_v4());
                            this.develop.selected_mask_id = Some(mid.clone());
                            this.update_develop_doc(
                                true,
                                |d| {
                                    let n = d.local.masks.len() + 1;
                                    d.local.masks.push(LocalMaskV3 {
                                        id: mid.clone(),
                                        name: format!("Luminance {n}"),
                                        enabled: true,
                                        expression: MaskExpression::Source {
                                            id: format!("{mid}:src"),
                                            enabled: true,
                                            source: MaskSource::LuminanceRange {
                                                minimum: 0.3,
                                                maximum: 0.85,
                                                feather: 0.15,
                                                algorithm: "linear-rec709-v1".into(),
                                            },
                                        },
                                        adjustments: LocalAdjustmentValues::default(),
                                    });
                                },
                                cx,
                            );
                        },
                    )),
                )
                .child(
                    outline_button("mk-color", "Color Range").on_click(cx.listener(
                        |this, _, _, cx| {
                            let mid = format!("mask-{}", uuid::Uuid::new_v4());
                            this.develop.selected_mask_id = Some(mid.clone());
                            this.update_develop_doc(
                                true,
                                |d| {
                                    let n = d.local.masks.len() + 1;
                                    d.local.masks.push(LocalMaskV3 {
                                        id: mid.clone(),
                                        name: format!("Color {n}"),
                                        enabled: true,
                                        expression: MaskExpression::Source {
                                            id: format!("{mid}:src"),
                                            enabled: true,
                                            source: MaskSource::ColorRange {
                                                samples: vec![[0.5, 0.5, 0.5]],
                                                tolerance: 0.25,
                                                feather: 0.15,
                                                algorithm: "working-rgb-distance-v1".into(),
                                            },
                                        },
                                        adjustments: LocalAdjustmentValues::default(),
                                    });
                                },
                                cx,
                            );
                        },
                    )),
                ),
        )
        // Mask list with enable toggle, expression summary, Invert, Delete
        .children(masks.iter().enumerate().map(|(i, m)| {
            let mid = m.id.clone();
            let mid_sel = mid.clone();
            let mid_en = mid.clone();
            let mid_inv = mid.clone();
            let mid_del = mid.clone();
            let is_sel = sel_id.as_deref() == Some(mid.as_str());
            let expr_summary = describe_mask_expr(&m.expression);

            div()
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(if is_sel { Theme::selection() } else { Theme::panel_raised() })
                .border_1()
                .border_color(if is_sel { Theme::accent() } else { Theme::border_subtle() })
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id(gpui::ElementId::Name(format!("mask-sel-{i}").into()))
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.0))
                                .text_color(if m.enabled { Theme::text() } else { Theme::text_faint() })
                                .truncate()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.develop.selected_mask_id = Some(mid_sel.clone());
                                    cx.notify();
                                }))
                                .child(m.name.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(3.0))
                                .child(
                                    ghost_button(
                                        gpui::ElementId::Name(format!("mask-en-{i}").into()),
                                        if m.enabled { "On" } else { "Off" },
                                        m.enabled,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let target = mid_en.clone();
                                        this.update_develop_doc(true, |d| {
                                            if let Some(mask) = d.local.masks.iter_mut().find(|x| x.id == target) {
                                                mask.enabled = !mask.enabled;
                                            }
                                        }, cx);
                                    })),
                                )
                                .child(
                                    ghost_button(gpui::ElementId::Name(format!("mask-inv-{i}").into()), "Invert", false)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let target = mid_inv.clone();
                                            this.update_develop_doc(true, |d| {
                                                if let Some(mask) = d.local.masks.iter_mut().find(|x| x.id == target) {
                                                    let prev = mask.expression.clone();
                                                    mask.expression = match prev {
                                                        MaskExpression::Invert { child, .. } => *child,
                                                        other => MaskExpression::Invert {
                                                            id: format!("{target}:inv"),
                                                            enabled: true,
                                                            child: Box::new(other),
                                                        },
                                                    };
                                                }
                                            }, cx);
                                        })),
                                )
                                .child(
                                    ghost_button(gpui::ElementId::Name(format!("mask-del-{i}").into()), "×", false)
                                        .text_color(Theme::red_text())
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let target = mid_del.clone();
                                            this.update_develop_doc(true, |d| {
                                                d.local.masks.retain(|x| x.id != target);
                                            }, cx);
                                        })),
                                ),
                        ),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_family(Theme::mono_font())
                        .text_color(Theme::text_faint())
                        .truncate()
                        .child(expr_summary),
                )
        }))
        // Selected mask expression combine ops + source parameter sliders + ALL 17 local adjustment sliders!
        .when_some(selected_mask.cloned(), |el, mask| {
            let tid = mask.id.clone();
            let b = &mask.adjustments.basic;
            let a = &mask.adjustments;
            let tid_add = tid.clone();
            let tid_sub = tid.clone();
            let tid_int = tid.clone();

            // Source-specific parameter editor (Luminance / Color / Brush AutoMask / AI Regenerate)
            let source_editor: Option<Div> = match &mask.expression {
                MaskExpression::Source { source: MaskSource::LuminanceRange { minimum, maximum, feather, .. }, .. } => {
                    let t1 = tid.clone();
                    let t2 = tid.clone();
                    let t3 = tid.clone();
                    Some(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(slider(cx, "luma-min", "Range min", *minimum, 0.0, 1.0, 0.01, 0.3, "", 2, None, move |d, v| {
                                if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t1)
                                    && let MaskExpression::Source { source: MaskSource::LuminanceRange { minimum, .. }, .. } = &mut m.expression
                                { *minimum = v; }
                            }))
                            .child(slider(cx, "luma-max", "Range max", *maximum, 0.0, 1.0, 0.01, 0.85, "", 2, None, move |d, v| {
                                if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t2)
                                    && let MaskExpression::Source { source: MaskSource::LuminanceRange { maximum, .. }, .. } = &mut m.expression
                                { *maximum = v; }
                            }))
                            .child(slider(cx, "luma-fth", "Feather", *feather, 0.0, 0.5, 0.01, 0.15, "", 2, None, move |d, v| {
                                if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t3)
                                    && let MaskExpression::Source { source: MaskSource::LuminanceRange { feather, .. }, .. } = &mut m.expression
                                { *feather = v; }
                            })),
                    )
                }
                MaskExpression::Source { source: MaskSource::ColorRange { tolerance, feather, .. }, .. } => {
                    let t1 = tid.clone();
                    let t2 = tid.clone();
                    Some(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(slider(cx, "clr-tol", "Tolerance", *tolerance, 0.02, 1.0, 0.01, 0.25, "", 2, None, move |d, v| {
                                if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t1)
                                    && let MaskExpression::Source { source: MaskSource::ColorRange { tolerance, .. }, .. } = &mut m.expression
                                { *tolerance = v; }
                            }))
                            .child(slider(cx, "clr-fth", "Feather", *feather, 0.0, 0.5, 0.01, 0.15, "", 2, None, move |d, v| {
                                if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t2)
                                    && let MaskExpression::Source { source: MaskSource::ColorRange { feather, .. }, .. } = &mut m.expression
                                { *feather = v; }
                            })),
                    )
                }
                MaskExpression::Source { source: MaskSource::Brush { auto_mask, .. }, .. } => {
                    let is_auto = !matches!(auto_mask, BrushAutoMask::Off);
                    let t1 = tid.clone();
                    let e = cx.entity().clone();
                    Some(div().child(checkbox_row("brush-automask", "Auto-Mask (color similarity)", is_auto, move |checked, _, cx| {
                        let target = t1.clone();
                        e.update(cx, |this, cx| {
                            this.update_develop_doc(true, |d| {
                                if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == target)
                                    && let MaskExpression::Source { source: MaskSource::Brush { auto_mask, .. }, .. } = &mut m.expression
                                {
                                    *auto_mask = if checked {
                                        BrushAutoMask::AutoMaskPrototypeV1 {
                                            sample_policy: "stroke-origin".into(),
                                            samples: vec![[0.5, 0.5, 0.5]],
                                            radius: 0.22,
                                            algorithm: "working-rgb-distance-v1".into(),
                                        }
                                    } else {
                                        BrushAutoMask::Off
                                    };
                                }
                            }, cx);
                        });
                    })))
                }
                MaskExpression::Source { source: MaskSource::AiMatte { selector, threshold, .. }, .. } => {
                    let sel_str = selector.clone();
                    let t1 = tid.clone();
                    Some(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(slider(cx, "ai-thresh", "Threshold", *threshold, -0.5, 0.5, 0.02, 0.0, "", 2, None, move |d, v| {
                                if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t1)
                                    && let MaskExpression::Source { source: MaskSource::AiMatte { threshold, .. }, .. } = &mut m.expression
                                { *threshold = v; }
                            }))
                            .child(
                                outline_button("ai-regen", format!("Regenerate AI {sel_str}")).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        trigger_ai_mask(this, &sel_str, cx);
                                    }),
                                ),
                            ),
                    )
                }
                _ => None,
            };

            let t1 = tid.clone(); let t2 = tid.clone(); let t3 = tid.clone(); let t4 = tid.clone();
            let t5 = tid.clone(); let t6 = tid.clone(); let t7 = tid.clone(); let t8 = tid.clone();
            let t9 = tid.clone(); let t10 = tid.clone(); let t11 = tid.clone(); let t12 = tid.clone();
            let t13 = tid.clone(); let t14 = tid.clone(); let t15 = tid.clone(); let t16 = tid.clone();
            let t17 = tid.clone();

            el.child(divider_h())
                // Mask Boolean Expression Tree Operations (Add / Subtract / Intersect)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            outline_button("mk-comb-add", "+ Add Luma").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    combine_into_selected_mask(
                                        this,
                                        &tid_add,
                                        "add",
                                        MaskSource::LuminanceRange {
                                            minimum: 0.4,
                                            maximum: 1.0,
                                            feather: 0.15,
                                            algorithm: "linear-rec709-v1".into(),
                                        },
                                        cx,
                                    );
                                },
                            )),
                        )
                        .child(
                            outline_button("mk-comb-sub", "− Subtract Luma").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    combine_into_selected_mask(
                                        this,
                                        &tid_sub,
                                        "subtract",
                                        MaskSource::LuminanceRange {
                                            minimum: 0.0,
                                            maximum: 0.25,
                                            feather: 0.1,
                                            algorithm: "linear-rec709-v1".into(),
                                        },
                                        cx,
                                    );
                                },
                            )),
                        )
                        .child(
                            outline_button("mk-comb-int", "∩ Intersect").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    combine_into_selected_mask(
                                        this,
                                        &tid_int,
                                        "intersect",
                                        MaskSource::LuminanceRange {
                                            minimum: 0.25,
                                            maximum: 0.85,
                                            feather: 0.15,
                                            algorithm: "linear-rec709-v1".into(),
                                        },
                                        cx,
                                    );
                                },
                            )),
                        ),
                )
                .when_some(source_editor, |el, ed| el.child(ed))
                .child(divider_h())
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child(format!("LOCAL ADJUSTMENTS — {}", mask.name)),
                )
                .child(slider(cx, "lm-exp", "Exposure", b.exposure, -5.0, 5.0, 0.05, 0.0, " EV", 2, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t1) { m.adjustments.basic.exposure = v; }))
                .child(slider(cx, "lm-con", "Contrast", b.contrast, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t2) { m.adjustments.basic.contrast = v; }))
                .child(slider(cx, "lm-hi", "Highlights", b.highlights, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t3) { m.adjustments.basic.highlights = v; }))
                .child(slider(cx, "lm-sh", "Shadows", b.shadows, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t4) { m.adjustments.basic.shadows = v; }))
                .child(slider(cx, "lm-wh", "Whites", b.whites, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t5) { m.adjustments.basic.whites = v; }))
                .child(slider(cx, "lm-bl", "Blacks", b.blacks, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t6) { m.adjustments.basic.blacks = v; }))
                .child(slider(cx, "lm-tmp", "Temp", b.temperature, -100.0, 100.0, 1.0, 0.0, "", 0, Some(SliderTrackGradient::temperature()), move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t7) { m.adjustments.basic.temperature = v; }))
                .child(slider(cx, "lm-tnt", "Tint", b.tint, -100.0, 100.0, 1.0, 0.0, "", 0, Some(SliderTrackGradient::tint()), move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t8) { m.adjustments.basic.tint = v; }))
                .child(slider(cx, "lm-vib", "Vibrance", b.vibrance, -100.0, 100.0, 1.0, 0.0, "", 0, Some(SliderTrackGradient::vibrance()), move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t9) { m.adjustments.basic.vibrance = v; }))
                .child(slider(cx, "lm-sat", "Saturation", b.saturation, -100.0, 100.0, 1.0, 0.0, "", 0, Some(SliderTrackGradient::saturation()), move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t10) { m.adjustments.basic.saturation = v; }))
                .child(slider(cx, "lm-tex", "Texture", a.texture, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t11) { m.adjustments.texture = v; }))
                .child(slider(cx, "lm-cla", "Clarity", a.clarity, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t12) { m.adjustments.clarity = v; }))
                .child(slider(cx, "lm-shp", "Sharpness", a.sharpness, 0.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t13) { m.adjustments.sharpness = v; }))
                .child(slider(cx, "lm-noi", "Noise", a.noise, 0.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t14) { m.adjustments.noise = v; }))
                .child(slider(cx, "lm-moi", "Moire", a.moire, 0.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t15) { m.adjustments.moire = v; }))
                .child(slider(cx, "lm-def", "Defringe", a.defringe, 0.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t16) { m.adjustments.defringe = v; }))
                .child(slider(cx, "lm-clz", "Colorize", a.colorize.amount, 0.0, 100.0, 1.0, 0.0, "%", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t17) { m.adjustments.colorize.amount = v; }))
                // Colorize preset tint swatches
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(div().text_size(px(10.5)).text_color(Theme::text_faint()).child("Tint color"))
                        .children(
                            [
                                ("Warm", [1.0, 0.85, 0.68], 0xffd9ad),
                                ("Cool", [0.68, 0.84, 1.0], 0xadd6ff),
                                ("Sepia", [0.85, 0.72, 0.54], 0xd9b88a),
                                ("Rose", [1.0, 0.74, 0.82], 0xffbdd1),
                                ("Teal", [0.60, 0.90, 0.88], 0x99e6e0),
                            ]
                            .into_iter()
                            .map(|(lbl, rgb_arr, hex)| {
                                let t_sw = tid.clone();
                                div()
                                    .id(gpui::ElementId::Name(format!("clz-sw-{lbl}").into()))
                                    .w(px(16.0))
                                    .h(px(16.0))
                                    .rounded(px(4.0))
                                    .bg(gpui::rgb(hex))
                                    .border_1()
                                    .border_color(Theme::border())
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let target = t_sw.clone();
                                        this.update_develop_doc(true, |d| {
                                            if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == target) {
                                                m.adjustments.colorize.color = rgb_arr;
                                                if m.adjustments.colorize.amount == 0.0 {
                                                    m.adjustments.colorize.amount = 25.0;
                                                }
                                            }
                                        }, cx);
                                    }))
                            }),
                        ),
                )
        })
}

fn render_cleanup_section(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let comps = &app.develop.doc.cleanup.components;
    let sel_id = app
        .develop
        .selected_cleanup_id
        .clone()
        .or_else(|| comps.first().map(|c| c.id().to_owned()));
    let selected_comp = sel_id
        .as_deref()
        .and_then(|id| comps.iter().find(|c| c.id() == id))
        .cloned();
    let total = comps.len();

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("CLEANUP & RETOUCH"),
                )
                .when(!comps.is_empty(), |el| {
                    el.child(ghost_button("cl-reset-all", "Reset", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.develop.selected_cleanup_id = None;
                            this.update_develop_doc(true, |d| d.cleanup.components.clear(), cx);
                        },
                    )))
                }),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(5.0))
                .children(["heal", "clone", "remove"].into_iter().map(|mode| {
                    let m = mode.to_owned();
                    outline_button(
                        gpui::ElementId::Name(format!("cl-add-{mode}").into()),
                        format!("+ {mode}"),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let cid = format!("cl-{}", uuid::Uuid::new_v4());
                        this.develop.selected_cleanup_id = Some(cid.clone());
                        this.develop.canvas_tool = CanvasTool::CleanupTarget;
                        let mode_c = m.clone();
                        this.update_develop_doc(
                            true,
                            |d| {
                                d.cleanup.components.push(CleanupComponent::Repair {
                                    id: cid.clone(),
                                    enabled: true,
                                    mode: mode_c,
                                    target: CleanupEllipse {
                                        center: Point2 { x: 0.5, y: 0.5 },
                                        radius_x: 0.05,
                                        radius_y: 0.05,
                                        rotation_degrees: 0.0,
                                    },
                                    source: RepairSource::Sampled {
                                        region: CleanupEllipse {
                                            center: Point2 { x: 0.62, y: 0.5 },
                                            radius_x: 0.05,
                                            radius_y: 0.05,
                                            rotation_degrees: 0.0,
                                        },
                                    },
                                    feather: 0.35,
                                    opacity: 1.0,
                                });
                            },
                            cx,
                        );
                    }))
                }))
                .child(outline_button("cl-add-redeye", "+ red eye").on_click(cx.listener(
                    |this, _, _, cx| {
                        let cid = format!("re-{}", uuid::Uuid::new_v4());
                        this.develop.selected_cleanup_id = Some(cid.clone());
                        this.develop.canvas_tool = CanvasTool::CleanupTarget;
                        this.update_develop_doc(
                            true,
                            |d| {
                                d.cleanup.components.push(CleanupComponent::RedEye {
                                    id: cid.clone(),
                                    enabled: true,
                                    origin: "manual".into(),
                                    bounds: CleanupEllipse {
                                        center: Point2 { x: 0.5, y: 0.5 },
                                        radius_x: 0.04,
                                        radius_y: 0.04,
                                        rotation_degrees: 0.0,
                                    },
                                    pupil_radius: 0.5,
                                    amount: 0.7,
                                    catchlight_protection: 0.6,
                                });
                            },
                            cx,
                        );
                    },
                ))),
        )
        // Component list with enable, reorder ↑/↓, Target/Source placement, delete
        .children(comps.iter().enumerate().map(|(i, comp)| {
            let cid = comp.id().to_owned();
            let is_sel = sel_id.as_deref() == Some(cid.as_str());
            let enabled = comp.enabled();
            let cid_sel = cid.clone();
            let cid_en = cid.clone();
            let cid_t = cid.clone();
            let cid_s = cid.clone();
            let cid_d = cid.clone();
            let label = match comp {
                CleanupComponent::Repair { mode, .. } => format!("{mode} #{}", i + 1),
                CleanupComponent::RedEye { .. } => format!("red-eye #{}", i + 1),
            };
            div()
                .p(px(7.0))
                .rounded(px(6.0))
                .bg(if is_sel { Theme::selection() } else { Theme::panel_raised() })
                .border_1()
                .border_color(if is_sel { Theme::accent() } else { Theme::border_subtle() })
                .flex()
                .items_center()
                .justify_between()
                .gap(px(4.0))
                .child(
                    div()
                        .id(gpui::ElementId::Name(format!("cl-sel-{i}").into()))
                        .flex_1()
                        .text_size(px(11.5))
                        .text_color(if enabled { Theme::text() } else { Theme::text_faint() })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.develop.selected_cleanup_id = Some(cid_sel.clone());
                            cx.notify();
                        }))
                        .child(label),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            ghost_button(
                                gpui::ElementId::Name(format!("cl-en-{i}").into()),
                                if enabled { "On" } else { "Off" },
                                enabled,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let target = cid_en.clone();
                                this.update_develop_doc(true, |d| {
                                    if let Some(c) = d.cleanup.components.iter_mut().find(|c| c.id() == target) {
                                        match c {
                                            CleanupComponent::Repair { enabled, .. }
                                            | CleanupComponent::RedEye { enabled, .. } => {
                                                *enabled = !*enabled;
                                            }
                                        }
                                    }
                                }, cx);
                            })),
                        )
                        .when(i > 0, |el| {
                            el.child(
                                ghost_button(gpui::ElementId::Name(format!("cl-up-{i}").into()), "↑", false)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.update_develop_doc(true, |d| {
                                            if i > 0 && i < d.cleanup.components.len() {
                                                d.cleanup.components.swap(i - 1, i);
                                            }
                                        }, cx);
                                    })),
                            )
                        })
                        .when(i + 1 < total, |el| {
                            el.child(
                                ghost_button(gpui::ElementId::Name(format!("cl-dn-{i}").into()), "↓", false)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.update_develop_doc(true, |d| {
                                            if i + 1 < d.cleanup.components.len() {
                                                d.cleanup.components.swap(i, i + 1);
                                            }
                                        }, cx);
                                    })),
                            )
                        })
                        .child(
                            ghost_button(gpui::ElementId::Name(format!("cl-pt-{i}").into()), "Target", false)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.develop.selected_cleanup_id = Some(cid_t.clone());
                                    this.develop.canvas_tool = CanvasTool::CleanupTarget;
                                    cx.notify();
                                })),
                        )
                        .child(
                            ghost_button(gpui::ElementId::Name(format!("cl-ps-{i}").into()), "Source", false)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.develop.selected_cleanup_id = Some(cid_s.clone());
                                    this.develop.canvas_tool = CanvasTool::CleanupSource;
                                    cx.notify();
                                })),
                        )
                        .child(
                            ghost_button(gpui::ElementId::Name(format!("cl-rm-{i}").into()), "×", false)
                                .text_color(Theme::red_text())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let target = cid_d.clone();
                                    this.update_develop_doc(true, |d| {
                                        d.cleanup.components.retain(|c| c.id() != target);
                                    }, cx);
                                })),
                        ),
                )
        }))
        // Full V3CleanupComponentEditor numeric sliders for the selected component
        .when_some(selected_comp, |el, comp| {
            let cid = comp.id().to_owned();
            let editor = match comp {
                CleanupComponent::Repair { target, source, feather, opacity, .. } => {
                    let src_center = match source {
                        RepairSource::Sampled { region } | RepairSource::AcceptedPatch { region, .. } => region.center,
                    };
                    let c1 = cid.clone(); let c2 = cid.clone(); let c3 = cid.clone();
                    let c4 = cid.clone(); let c5 = cid.clone(); let c6 = cid.clone();
                    let c7 = cid.clone(); let c8 = cid.clone(); let c9 = cid.clone();
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(slider(cx, "cl-tx", "Target X", target.center.x, 0.0, 1.0, 0.01, 0.5, "", 2, None, move |d, v| {
                            if let Some(CleanupComponent::Repair { target, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c1) { target.center.x = v; }
                        }))
                        .child(slider(cx, "cl-ty", "Target Y", target.center.y, 0.0, 1.0, 0.01, 0.5, "", 2, None, move |d, v| {
                            if let Some(CleanupComponent::Repair { target, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c2) { target.center.y = v; }
                        }))
                        .child(slider(cx, "cl-rx", "Radius X", target.radius_x, 0.01, 0.4, 0.005, 0.05, "", 3, None, move |d, v| {
                            if let Some(CleanupComponent::Repair { target, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c3) { target.radius_x = v; }
                        }))
                        .child(slider(cx, "cl-ry", "Radius Y", target.radius_y, 0.01, 0.4, 0.005, 0.05, "", 3, None, move |d, v| {
                            if let Some(CleanupComponent::Repair { target, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c4) { target.radius_y = v; }
                        }))
                        .child(slider(cx, "cl-rot", "Rotation", target.rotation_degrees, -180.0, 180.0, 1.0, 0.0, "°", 0, None, move |d, v| {
                            if let Some(CleanupComponent::Repair { target, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c5) { target.rotation_degrees = v; }
                        }))
                        .child(slider(cx, "cl-sx", "Source X", src_center.x, 0.0, 1.0, 0.01, 0.62, "", 2, None, move |d, v| {
                            if let Some(CleanupComponent::Repair { source: RepairSource::Sampled { region }, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c6) { region.center.x = v; }
                        }))
                        .child(slider(cx, "cl-sy", "Source Y", src_center.y, 0.0, 1.0, 0.01, 0.5, "", 2, None, move |d, v| {
                            if let Some(CleanupComponent::Repair { source: RepairSource::Sampled { region }, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c7) { region.center.y = v; }
                        }))
                        .child(slider(cx, "cl-fth", "Feather", feather, 0.0, 1.0, 0.01, 0.35, "", 2, None, move |d, v| {
                            if let Some(CleanupComponent::Repair { feather, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c8) { *feather = v; }
                        }))
                        .child(slider(cx, "cl-opa", "Opacity", opacity, 0.0, 1.0, 0.01, 1.0, "", 2, None, move |d, v| {
                            if let Some(CleanupComponent::Repair { opacity, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c9) { *opacity = v; }
                        }))
                }
                CleanupComponent::RedEye { bounds, pupil_radius, amount, catchlight_protection, .. } => {
                    let c1 = cid.clone(); let c2 = cid.clone(); let c3 = cid.clone();
                    let c4 = cid.clone(); let c5 = cid.clone(); let c6 = cid.clone(); let c7 = cid.clone();
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(slider(cx, "re-cx", "Center X", bounds.center.x, 0.0, 1.0, 0.01, 0.5, "", 2, None, move |d, v| {
                            if let Some(CleanupComponent::RedEye { bounds, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c1) { bounds.center.x = v; }
                        }))
                        .child(slider(cx, "re-cy", "Center Y", bounds.center.y, 0.0, 1.0, 0.01, 0.5, "", 2, None, move |d, v| {
                            if let Some(CleanupComponent::RedEye { bounds, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c2) { bounds.center.y = v; }
                        }))
                        .child(slider(cx, "re-rx", "Radius X", bounds.radius_x, 0.01, 0.3, 0.005, 0.04, "", 3, None, move |d, v| {
                            if let Some(CleanupComponent::RedEye { bounds, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c3) { bounds.radius_x = v; }
                        }))
                        .child(slider(cx, "re-ry", "Radius Y", bounds.radius_y, 0.01, 0.3, 0.005, 0.04, "", 3, None, move |d, v| {
                            if let Some(CleanupComponent::RedEye { bounds, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c4) { bounds.radius_y = v; }
                        }))
                        .child(slider(cx, "re-pr", "Pupil", pupil_radius, 0.1, 1.0, 0.01, 0.5, "", 2, None, move |d, v| {
                            if let Some(CleanupComponent::RedEye { pupil_radius, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c5) { *pupil_radius = v; }
                        }))
                        .child(slider(cx, "re-amt", "Amount", amount, 0.0, 1.0, 0.01, 0.7, "", 2, None, move |d, v| {
                            if let Some(CleanupComponent::RedEye { amount, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c6) { *amount = v; }
                        }))
                        .child(slider(cx, "re-cl", "Catchlight", catchlight_protection, 0.0, 1.0, 0.01, 0.6, "", 2, None, move |d, v| {
                            if let Some(CleanupComponent::RedEye { catchlight_protection, .. }) = d.cleanup.components.iter_mut().find(|c| c.id() == c7) { *catchlight_protection = v; }
                        }))
                }
            };
            el.child(divider_h())
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_dim())
                        .child("COMPONENT PARAMETERS"),
                )
                .child(editor)
        })
}

fn render_advanced_drawer(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let open = app.develop.advanced_open;
    let entity = cx.entity().clone();
    let entity_hdr = cx.entity().clone();
    let hdr = &app.develop.doc.hdr;
    let lb_radius = app
        .develop
        .doc
        .lens_blur
        .get("values")
        .and_then(|v| v.get("radius"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let lb_depth = app
        .develop
        .doc
        .lens_blur
        .get("values")
        .and_then(|v| v.get("focusDepth"))
        .and_then(Value::as_f64)
        .unwrap_or(0.5);

    let entry_jobs: Vec<Value> = app
        .prototype_jobs
        .iter()
        .filter(|j| {
            j.get("request")
                .and_then(|r| r.get("source"))
                .and_then(|s| s.get("entryId"))
                .and_then(Value::as_str)
                == Some(app.develop.entry_id.as_str())
                && j.get("status").and_then(Value::as_str) != Some("discarded")
        })
        .cloned()
        .collect();

    div()
        .pt(px(8.0))
        .border_t_1()
        .border_color(Theme::border_subtle())
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .id("ep-advanced-toggle")
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(10.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(Theme::text_dim())
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.develop.advanced_open = !this.develop.advanced_open;
                    cx.notify();
                }))
                .child("ADVANCED & OUTPUT")
                .child(if open { "▾" } else { "▸" }),
        )
        .when(open, |el| {
            el
                // HDR Output controls
                .child(checkbox_row(
                    "adv-hdr-toggle",
                    "HDR output tone mapping",
                    hdr.enabled,
                    move |checked, _, cx| {
                        entity_hdr.update(cx, |this, cx| {
                            this.update_develop_doc(true, |d| d.hdr.enabled = checked, cx);
                        });
                    },
                ))
                .when(hdr.enabled, |el| {
                    el.child(slider(cx, "hdr-exp", "HDR Exp", hdr.exposure, -3.0, 3.0, 0.05, 0.0, " EV", 2, None, |d, v| d.hdr.exposure = v))
                        .child(slider(cx, "hdr-head", "Headroom", hdr.headroom_stops, 0.0, 4.0, 0.1, 0.0, " EV", 1, None, |d, v| d.hdr.headroom_stops = v))
                        .child(slider(cx, "hdr-sdr-b", "SDR Bright", hdr.sdr_brightness, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.hdr.sdr_brightness = v))
                })
                // Lens Blur controls
                .child(slider(cx, "lb-rad", "Lens blur", lb_radius, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| {
                    if let Some(obj) = d.lens_blur.as_object_mut() {
                        obj.insert("kind".into(), json!(if v > 0.0 { "enabled" } else { "disabled" }));
                        if let Some(vals) = obj.get_mut("values").and_then(Value::as_object_mut) {
                            vals.insert("radius".into(), json!(v));
                        }
                    }
                }))
                .child(slider(cx, "lb-dep", "Focus depth", lb_depth, 0.0, 1.0, 0.01, 0.5, "", 2, None, |d, v| {
                    if let Some(vals) = d.lens_blur.get_mut("values").and_then(Value::as_object_mut) {
                        vals.insert("focusDepth".into(), json!(v));
                    }
                }))
                .child(divider_h())
                .child(checkbox_row(
                    "adv-exp-tools",
                    "Experimental tools (Prototype jobs)",
                    app.view_settings.experimental_tools,
                    move |checked, _, cx| {
                        entity.update(cx, |this, cx| {
                            this.view_settings.experimental_tools = checked;
                            this.persist_view_settings();
                            cx.notify();
                        });
                    },
                ))
                .when(app.view_settings.experimental_tools, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(4.0))
                            .children(
                                ["depth", "denoise", "raw-details", "super-resolution"]
                                    .into_iter()
                                    .map(|kind| {
                                        let k = kind.to_owned();
                                        outline_button(
                                            gpui::ElementId::Name(format!("proto-{kind}").into()),
                                            format!("{kind} (Prototype)"),
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let (Some(cid), Some(sid)) =
                                                (this.catalog_id.clone(), this.session_id.clone())
                                            else {
                                                return;
                                            };
                                            let eid = this.develop.entry_id.clone();
                                            let b = this.backend.clone();
                                            let rt = this.tokio_rt.clone();
                                            let kind_c = k.clone();
                                            cx.spawn(async move |this, cx| {
                                                let _ = rt
                                                    .spawn(async move {
                                                        b.invoke(
                                                            "darkroom:develop-jobs-start",
                                                            json!([{
                                                                "catalogId": cid,
                                                                "sessionId": sid,
                                                                "entryId": eid,
                                                                "kind": kind_c,
                                                            }]),
                                                        )
                                                        .await
                                                    })
                                                    .await;
                                                let _ = this.update(cx, |app, cx| {
                                                    app.refresh_prototype_jobs(cx);
                                                    app.job_drawer_open = true;
                                                    cx.notify();
                                                });
                                            })
                                            .detach();
                                        }))
                                    }),
                            ),
                    )
                    // Per-photo Prototype Operations review/accept/retry/discard list
                    .children(entry_jobs.into_iter().enumerate().map(|(ji, job)| {
                        let jid = job["jobId"].as_str().unwrap_or("").to_owned();
                        let kind = job
                            .get("request")
                            .and_then(|r| r.get("kind"))
                            .and_then(Value::as_str)
                            .unwrap_or("job")
                            .to_owned();
                        let status = job["status"].as_str().unwrap_or("running").to_owned();
                        let jid_acc = jid.clone();
                        let jid_disc = jid.clone();
                        div()
                            .p(px(7.0))
                            .rounded(px(6.0))
                            .bg(Theme::panel_raised())
                            .border_1()
                            .border_color(Theme::border_subtle())
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(Theme::text_muted())
                                    .child(format!("{kind} · {status}")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(4.0))
                                    .when(status == "awaiting-review", |el| {
                                        el.child(
                                            primary_button(
                                                gpui::ElementId::Name(format!("pj-acc-{ji}").into()),
                                                "Accept",
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let b = this.backend.clone();
                                                let rt = this.tokio_rt.clone();
                                                let id = jid_acc.clone();
                                                cx.spawn(async move |this, cx| {
                                                    let _ = rt
                                                        .spawn(async move {
                                                            b.invoke(
                                                                "darkroom:develop-jobs-accept",
                                                                json!([{ "jobId": id }]),
                                                            )
                                                            .await
                                                        })
                                                        .await;
                                                    let _ = this.update(cx, |app, cx| {
                                                        app.refresh_prototype_jobs(cx);
                                                    });
                                                })
                                                .detach();
                                            })),
                                        )
                                    })
                                    .child(
                                        ghost_button(
                                            gpui::ElementId::Name(format!("pj-disc-{ji}").into()),
                                            "Discard",
                                            false,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let b = this.backend.clone();
                                            let rt = this.tokio_rt.clone();
                                            let id = jid_disc.clone();
                                            cx.spawn(async move |this, cx| {
                                                let _ = rt
                                                    .spawn(async move {
                                                        b.invoke(
                                                            "darkroom:develop-jobs-discard",
                                                            json!([{ "jobId": id }]),
                                                        )
                                                        .await
                                                    })
                                                    .await;
                                                let _ = this.update(cx, |app, cx| {
                                                    app.refresh_prototype_jobs(cx);
                                                });
                                            })
                                            .detach();
                                        })),
                                    ),
                            )
                    }))
                })
        })
}

fn trigger_ai_mask(app: &mut DarkroomApp, selector: &str, cx: &mut Context<DarkroomApp>) {
    let state = if selector == "sky" {
        &app.develop.ai_sky_state
    } else {
        &app.develop.ai_subject_state
    };
    let installed = state
        .as_ref()
        .and_then(|s| s.get("status").and_then(Value::as_str))
        == Some("installed");
    if !installed {
        app.develop.ai_consent_selector = Some(selector.to_owned());
        cx.notify();
        return;
    }
    run_ai_mask_job(app, selector.to_owned(), cx);
}

fn run_ai_mask_job(app: &mut DarkroomApp, selector: String, cx: &mut Context<DarkroomApp>) {
    let Some(source) = app.develop.source.clone().and_then(|s| s.resolve_raw()) else {
        app.develop.ai_busy = Some("Wait for photo decode to finish.".into());
        cx.notify();
        return;
    };
    let backend = app.backend.clone();
    let rt = app.tokio_rt.clone();
    let eid = app.develop.entry_id.clone();
    let sel_copy = selector.clone();
    app.develop.ai_busy = Some(format!("Running local ONNX {selector} model…"));
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = rt
            .spawn_blocking(move || {
                darkroom_engine::ai_inference::run_ai_mask_inference(&backend, &sel_copy, &source)
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);

        let _ = this.update(cx, |app, cx| {
            app.develop.ai_busy = None;
            if app.develop.entry_id != eid {
                return;
            }
            match res {
                Ok(out) => {
                    let mid = format!("ai-{selector}-{}", uuid::Uuid::new_v4());
                    app.develop.mattes.insert(out.asset_id.clone(), out.matte);
                    app.develop.selected_mask_id = Some(mid.clone());
                    let entry = app.entry_by_id(&eid).cloned();
                    let catalog_id = app.catalog_id.clone();
                    app.update_develop_doc(
                        true,
                        |d| {
                            let asset_ref = DevelopAssetRef {
                                asset_id: out.asset_id.clone(),
                                catalog_id: catalog_id.clone(),
                                kind: "mask-matte".into(),
                                sha256: Some(out.sha256.clone()),
                                width: Some(out.width),
                                height: Some(out.height),
                                mime_type: Some("image/png".into()),
                                byte_length: Some(out.png_bytes.len() as u64),
                            };
                            d.local.mask_asset_refs.push(asset_ref.clone());
                            d.local.masks.push(LocalMaskV3 {
                                id: mid.clone(),
                                name: format!("AI {}", selector),
                                enabled: true,
                                expression: MaskExpression::Source {
                                    id: format!("{mid}:src"),
                                    enabled: true,
                                    source: MaskSource::AiMatte {
                                        selector: selector.clone(),
                                        asset: asset_ref,
                                        model: AiModelRef {
                                            id: selector.clone(),
                                            revision: "local-onnx".into(),
                                        },
                                        source: SourceSignature {
                                            entry_id: eid.clone(),
                                            catalog_id: catalog_id.clone(),
                                            asset_revision: entry.as_ref().and_then(|e| e.asset_revision),
                                            relative_path: entry.as_ref().map(|e| e.relative_path.clone()).unwrap_or_default(),
                                            size: entry.as_ref().map(|e| e.size).unwrap_or(0),
                                            last_modified: entry.as_ref().map(|e| e.last_modified).unwrap_or(0),
                                        },
                                        threshold: 0.0,
                                    },
                                },
                                adjustments: LocalAdjustmentValues::default(),
                            });
                        },
                        cx,
                    );
                }
                Err(err) => {
                    app.develop.ai_busy = Some(format!("AI mask failed: {err}"));
                }
            }
            cx.notify();
        });
    })
    .detach();
}

fn render_ai_consent_modal(selector: &str, cx: &mut Context<DarkroomApp>) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let sel = selector.to_owned();
    let sel_dl = sel.clone();

    let content = div()
        .p(px(20.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(14.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(Theme::text())
                .child(format!("Download local ONNX {selector} model?")),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(Theme::text_muted())
                .child("Downloads the verified MIT-licensed ~99 MB ONNX segmentation model once to your local Darkroom application cache. Inference runs 100% offline on your device; your photos are never uploaded."),
        )
        .child(
            div()
                .p(px(10.0))
                .rounded(px(6.0))
                .bg(Theme::panel())
                .border_1()
                .border_color(Theme::border_subtle())
                .text_size(px(11.0))
                .font_family(Theme::mono_font())
                .text_color(Theme::text_faint())
                .child(format!("Selector: {selector} · Verification: SHA-256 checksum · Runtime: Local ONNX")),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    outline_button("ai-dl-cancel", "Cancel").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.develop.ai_consent_selector = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    primary_button("ai-dl-confirm", "Download & run").on_click(cx.listener(
                        move |this, _, _, cx| {
                            let s = sel_dl.clone();
                            let sel_next = sel.clone();
                            this.develop.ai_consent_selector = None;
                            this.develop.ai_busy = Some(format!("Downloading {s} model…"));
                            cx.notify();
                            let b = this.backend.clone();
                            let rt = this.tokio_rt.clone();
                            cx.spawn(async move |this, cx| {
                                let res = rt
                                    .spawn(async move {
                                        b.invoke("darkroom:download-ai-model", json!([s])).await
                                    })
                                    .await;
                                let _ = this.update(cx, |app, cx| {
                                    app.refresh_develop_side_data(cx);
                                    match res {
                                        Ok(Ok(_)) => run_ai_mask_job(app, sel_next.clone(), cx),
                                        Ok(Err(e)) => app.develop.ai_busy = Some(format!("Download failed: {e}")),
                                        Err(e) => app.develop.ai_busy = Some(format!("Download failed: {e}")),
                                    }
                                    cx.notify();
                                });
                            })
                            .detach();
                        },
                    )),
                ),
        );

    modal_backdrop(
        "ai-consent-backdrop",
        440.0,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.develop.ai_consent_selector = None;
                cx.notify();
            });
        },
        content,
    )
}
