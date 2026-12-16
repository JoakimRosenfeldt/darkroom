use darkroom_engine::v3::document::{
    AiModelRef, CleanupComponent, CleanupEllipse, ColorGradingSettings, DevelopAssetRef,
    DevelopDocumentV3, LocalAdjustmentValues, LocalMaskV3, MaskExpression, MaskSource,
    PersistedGeometry, PersistedOptics, Point2, PointColorAdjustment, PostCropEffects,
    PresenceSettings, RepairSource, SourceSignature,
};
use darkroom_engine::v3::manual_perspective_homography;
use gpui::{Context, Div, div, prelude::*, px, rgb, rgb_to_hsla};
use serde_json::{Value, json};

use crate::state::app_state::{CanvasTool, DarkroomApp, DevelopPanelMode, EditTab, MixerMode};
use crate::ui::slider::{DevelopSliderProps, SliderTrackGradient, develop_slider_row};
use crate::ui::theme::Theme;
use crate::ui::widgets::{
    checkbox_row, danger_button, divider_h, ghost_button, modal_backdrop, primary_button,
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
                            secondary_button("ep-batch-btn", "Batch").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.batch_drawer_open = true;
                                    this.refresh_develop_batches(cx);
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            secondary_button("ep-reset-all", "Reset all").on_click(cx.listener(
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
                    .children([
                        (EditTab::Presets, "Presets"),
                        (EditTab::Basic, "Basic"),
                        (EditTab::Color, "Color"),
                        (EditTab::Detail, "Detail"),
                    ].into_iter().map(|(t, lbl)| {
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
                    })),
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
                    primary_button("preset-save-cur", "Save current").on_click(cx.listener(
                        |this, _, _, cx| {
                            let doc = this.develop.doc.to_json();
                            let n = this.develop.presets.len() + 1;
                            let backend = this.backend.clone();
                            let rt = this.tokio_rt.clone();
                            cx.spawn(async move |this, cx| {
                                let _ = rt
                                    .spawn(async move {
                                        backend
                                            .invoke(
                                                "darkroom:develop-presets-create",
                                                json!([{
                                                    "name": format!("User Preset {n}"),
                                                    "category": "User",
                                                    "author": "Darkroom",
                                                    "document": doc,
                                                    "ownedFields": ["basic", "mixer", "effects", "curve"],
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
                        },
                    )),
                ),
        )
        .children(presets.iter().enumerate().filter(|(_, p)| {
            if app.develop.preset_favorites_only {
                p.get("favorite").and_then(Value::as_bool) == Some(true)
            } else {
                true
            }
        }).map(|(idx, preset)| {
            let pid = preset["id"].as_str().unwrap_or("").to_owned();
            let name = preset["name"].as_str().unwrap_or("Preset").to_owned();
            let category = preset["category"].as_str().unwrap_or("General").to_owned();
            let is_fav = preset["favorite"].as_bool().unwrap_or(false);
            let p_doc = preset.get("document").cloned();
            let pid_fav = pid.clone();
            div()
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(Theme::panel_raised())
                .border_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(div().text_size(px(12.0)).text_color(Theme::text()).child(name))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(Theme::text_faint())
                                .child(category),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(4.0))
                        .child(
                            ghost_button(
                                gpui::ElementId::Name(format!("pr-fav-{idx}").into()),
                                if is_fav { "★" } else { "☆" },
                                is_fav,
                            )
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
                            secondary_button(
                                gpui::ElementId::Name(format!("pr-apply-{idx}").into()),
                                "Apply",
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(val) = &p_doc
                                    && let Ok(parsed) = DevelopDocumentV3::from_json(val)
                                {
                                    this.update_develop_doc(
                                        true,
                                        |doc| {
                                            doc.tone = parsed.tone.clone();
                                            doc.color.global = parsed.color.global.clone();
                                            doc.color.mixer = parsed.color.mixer.clone();
                                            doc.color.grading = parsed.color.grading.clone();
                                            doc.presence = parsed.presence.clone();
                                            doc.effects = parsed.effects.clone();
                                        },
                                        cx,
                                    );
                                }
                            })),
                        ),
                )
        }))
}

fn render_basic_tab(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let doc = &app.develop.doc;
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
        // White Balance
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.0))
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
                        .child(ghost_button("wb-auto-btn", "Auto", false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.apply_auto_white_balance(cx);
                            }),
                        )),
                ),
        )
        .child(develop_slider_row(
            DevelopSliderProps {
                id: "wb-temp".into(),
                label: "Warmth".into(),
                value: wb_temp,
                min: -3000.0,
                max: 3000.0,
                step: 10.0,
                reset_value: 0.0,
                suffix: "",
                precision: 0,
                gradient: Some(SliderTrackGradient {
                    left: rgb_to_hsla(rgb(0x4b89dc)),
                    right: rgb_to_hsla(rgb(0xe8b44c)),
                }),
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
                gradient: Some(SliderTrackGradient {
                    left: rgb_to_hsla(rgb(0x4eb872)),
                    right: rgb_to_hsla(rgb(0xd058b0)),
                }),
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
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("TONE"))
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
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("PRESENCE"))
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
        .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("TONE CURVE"))
        .child(render_tone_curve_editor(app, cx))
}

fn render_color_tab(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let doc = &app.develop.doc;
    let g = &doc.color.global;
    let mixer_mode = app.develop.mixer_mode;
    let entity = cx.entity().clone();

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
        // Global Color
        .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("COLOR"))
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
            Some(SliderTrackGradient {
                left: rgb_to_hsla(rgb(0x666666)),
                right: rgb_to_hsla(rgb(0xe08a5f)),
            }),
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
            Some(SliderTrackGradient {
                left: rgb_to_hsla(rgb(0x666666)),
                right: rgb_to_hsla(rgb(0x5cb073)),
            }),
            |d, v| d.color.global.saturation = v,
        ))
        .child(divider_h())
        // Point Color
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("POINT COLOR"))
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
            let id_h = format!("pc-hs-{i}");
            let id_s = format!("pc-ss-{i}");
            let id_l = format!("pc-ls-{i}");
            div()
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(Theme::panel_raised())
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(Theme::text())
                                .child(format!("Point {} (H {:.0}°)", i + 1, adj.source_hue_degrees)),
                        )
                        .child(
                            ghost_button(
                                gpui::ElementId::Name(format!("pc-del-{i}").into()),
                                "Remove",
                                false,
                            )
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
                .child(slider(cx, id_h, "Hue shift", adj.hue_shift_degrees, -180.0, 180.0, 1.0, 0.0, "°", 0, None, move |d, v| {
                    if let Some(a) = d.color.point_color.adjustments.get_mut(i) { a.hue_shift_degrees = v; }
                }))
                .child(slider(cx, id_s, "Sat shift", adj.saturation_shift, -1.0, 1.0, 0.01, 0.0, "", 2, None, move |d, v| {
                    if let Some(a) = d.color.point_color.adjustments.get_mut(i) { a.saturation_shift = v; }
                }))
                .child(slider(cx, id_l, "Lum shift", adj.luminance_shift, -1.0, 1.0, 0.01, 0.0, "", 2, None, move |d, v| {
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
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("COLOR MIXER (HSL)"))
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
                .children([
                    (MixerMode::Hue, "Hue"),
                    (MixerMode::Saturation, "Saturation"),
                    (MixerMode::Luminance, "Luminance"),
                ].into_iter().map(|(m, lbl)| {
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
                })),
        )
        .children(band_names.into_iter().enumerate().map(|(idx, (lbl, col))| {
            let band = doc.color.mixer.bands()[idx];
            let val = match mixer_mode {
                MixerMode::Hue => band.hue,
                MixerMode::Saturation => band.saturation,
                MixerMode::Luminance => band.luminance,
            };
            let id = format!("mix-{idx}-{mixer_mode:?}");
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
                Some(SliderTrackGradient {
                    left: Theme::border(),
                    right: rgb_to_hsla(col),
                }),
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
            checkbox_row("mono-toggle", "Black & White (Neutral profile)", doc.color.monochrome.enabled, move |checked, _, cx| {
                e.update(cx, |this, cx| {
                    this.update_develop_doc(true, |d| d.color.monochrome.enabled = checked, cx);
                });
            })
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
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("COLOR GRADING"))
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

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Optics
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("OPTICS"))
                .child(ghost_button("opt-reset", "Reset", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.update_develop_doc(true, |d| d.optics = PersistedOptics::default(), cx);
                    },
                ))),
        )
        .child(slider(cx, "opt-dist", "Distortion", opt.manual_distortion, -100.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.optics.manual_distortion = v))
        .child(slider(cx, "opt-def", "Defringe", opt.defringe.amount, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.optics.defringe.amount = v))
        .child(divider_h())
        // Noise Reduction
        .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("NOISE REDUCTION"))
        .child(slider(cx, "nr-lum", "Luminance", nr.noise_reduction, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.detail.noise_reduction.noise_reduction = v))
        .child(slider(cx, "nr-det", "Detail", nr.noise_detail, 0.0, 100.0, 1.0, 50.0, "", 0, None, |d, v| d.detail.noise_reduction.noise_detail = v))
        .child(slider(cx, "nr-con", "Contrast", nr.noise_contrast, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.detail.noise_reduction.noise_contrast = v))
        .child(slider(cx, "nr-col", "Color", nr.color_noise_reduction, 0.0, 100.0, 1.0, 0.0, "", 0, None, |d, v| d.detail.noise_reduction.color_noise_reduction = v))
        .child(slider(cx, "nr-cdet", "Color detail", nr.color_noise_detail, 0.0, 100.0, 1.0, 50.0, "", 0, None, |d, v| d.detail.noise_reduction.color_noise_detail = v))
        .child(slider(cx, "nr-sm", "Smoothness", nr.color_noise_smoothness, 0.0, 100.0, 1.0, 50.0, "", 0, None, |d, v| d.detail.noise_reduction.color_noise_smoothness = v))
        .child(divider_h())
        // Sharpening
        .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("SHARPENING"))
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
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("EFFECTS"))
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

fn render_geometry_section(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let g = &app.develop.doc.geometry;
    let entity = cx.entity().clone();
    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("ORIENTATION"))
                .child(ghost_button("geo-reset", "Reset", false).on_click(cx.listener(
                    |this, _, _, cx| {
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
        .child(slider(cx, "geo-angle", "Fine angle", g.orientation.fine_angle_degrees, -45.0, 45.0, 0.1, 0.0, "°", 1, None, |d, v| {
            d.geometry.orientation.fine_angle_degrees = v;
        }))
        .child(divider_h())
        .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("PERSPECTIVE"))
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
        .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("CROP"))
        .child({
            let e = entity.clone();
            checkbox_row("geo-crop-en", "Enable crop", g.crop.enabled, move |checked, _, cx| {
                e.update(cx, |this, cx| {
                    this.update_develop_doc(true, |d| d.geometry.crop.enabled = checked, cx);
                });
            })
        })
        .child(slider(cx, "crop-x", "Left", g.crop.x, 0.0, (1.0 - g.crop.width).max(0.01), 0.01, 0.0, "", 2, None, |d, v| {
            d.geometry.crop.enabled = true;
            d.geometry.crop.x = v.min(1.0 - d.geometry.crop.width);
        }))
        .child(slider(cx, "crop-y", "Top", g.crop.y, 0.0, (1.0 - g.crop.height).max(0.01), 0.01, 0.0, "", 2, None, |d, v| {
            d.geometry.crop.enabled = true;
            d.geometry.crop.y = v.min(1.0 - d.geometry.crop.height);
        }))
        .child(slider(cx, "crop-w", "Width", g.crop.width, 0.05, 1.0, 0.01, 1.0, "", 2, None, |d, v| {
            d.geometry.crop.enabled = true;
            d.geometry.crop.width = v;
            if d.geometry.crop.x + v > 1.0 { d.geometry.crop.x = (1.0 - v).max(0.0); }
        }))
        .child(slider(cx, "crop-h", "Height", g.crop.height, 0.05, 1.0, 0.01, 1.0, "", 2, None, |d, v| {
            d.geometry.crop.enabled = true;
            d.geometry.crop.height = v;
            if d.geometry.crop.y + v > 1.0 { d.geometry.crop.y = (1.0 - v).max(0.0); }
        }))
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

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // AI Subject & Sky Selection
        .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("AI SELECTION (LOCAL ONNX)"))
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
        .when_some(app.develop.ai_busy.clone(), |el, msg| {
            el.child(div().text_size(px(11.0)).text_color(Theme::accent()).child(msg))
        })
        .child(divider_h())
        // Manual & Range mask creation
        .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("ADD MASK"))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(4.0))
                .child(
                    ghost_button("mk-brush", "Brush (K)", app.develop.canvas_tool == CanvasTool::MaskBrush)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.develop.canvas_tool = CanvasTool::MaskBrush;
                            cx.notify();
                        })),
                )
                .child(
                    ghost_button("mk-lin", "Linear (M)", app.develop.canvas_tool == CanvasTool::MaskLinear)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.develop.canvas_tool = CanvasTool::MaskLinear;
                            cx.notify();
                        })),
                )
                .child(
                    ghost_button("mk-rad", "Radial (⇧M)", app.develop.canvas_tool == CanvasTool::MaskRadial)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.develop.canvas_tool = CanvasTool::MaskRadial;
                            cx.notify();
                        })),
                )
                .child(
                    secondary_button("mk-luma", "Luminance Range").on_click(cx.listener(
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
                    secondary_button("mk-color", "Color Range").on_click(cx.listener(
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
        // Mask list
        .children(masks.iter().enumerate().map(|(i, m)| {
            let mid = m.id.clone();
            let mid_sel = mid.clone();
            let mid_inv = mid.clone();
            let mid_del = mid.clone();
            let is_sel = sel_id.as_deref() == Some(mid.as_str());
            div()
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(if is_sel { Theme::selection() } else { Theme::panel_raised() })
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .id(gpui::ElementId::Name(format!("mask-sel-{i}").into()))
                        .text_size(px(12.0))
                        .text_color(Theme::text())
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
                        .gap(px(4.0))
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
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let target = mid_del.clone();
                                    this.update_develop_doc(true, |d| {
                                        d.local.masks.retain(|x| x.id != target);
                                    }, cx);
                                })),
                        ),
                )
        }))
        // Local adjustment sliders for selected mask
        .when_some(selected_mask.cloned(), |el, mask| {
            let tid = mask.id.clone();
            let b = &mask.adjustments.basic;
            let a = &mask.adjustments;
            let t1 = tid.clone(); let t2 = tid.clone(); let t3 = tid.clone(); let t4 = tid.clone();
            let t5 = tid.clone(); let t6 = tid.clone(); let t7 = tid.clone(); let t8 = tid.clone();
            let t9 = tid.clone(); let t10 = tid.clone(); let t11 = tid.clone(); let t12 = tid.clone();
            el.child(divider_h())
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child(format!("LOCAL ADJUSTMENTS — {}", mask.name)))
                .child(slider(cx, "lm-exp", "Exposure", b.exposure, -5.0, 5.0, 0.05, 0.0, " EV", 2, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t1) { m.adjustments.basic.exposure = v; }))
                .child(slider(cx, "lm-con", "Contrast", b.contrast, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t2) { m.adjustments.basic.contrast = v; }))
                .child(slider(cx, "lm-hi", "Highlights", b.highlights, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t3) { m.adjustments.basic.highlights = v; }))
                .child(slider(cx, "lm-sh", "Shadows", b.shadows, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t4) { m.adjustments.basic.shadows = v; }))
                .child(slider(cx, "lm-wh", "Whites", b.whites, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t5) { m.adjustments.basic.whites = v; }))
                .child(slider(cx, "lm-bl", "Blacks", b.blacks, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t6) { m.adjustments.basic.blacks = v; }))
                .child(slider(cx, "lm-tmp", "Temp", b.temperature, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t7) { m.adjustments.basic.temperature = v; }))
                .child(slider(cx, "lm-tnt", "Tint", b.tint, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t8) { m.adjustments.basic.tint = v; }))
                .child(slider(cx, "lm-sat", "Saturation", b.saturation, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t9) { m.adjustments.basic.saturation = v; }))
                .child(slider(cx, "lm-tex", "Texture", a.texture, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t10) { m.adjustments.texture = v; }))
                .child(slider(cx, "lm-cla", "Clarity", a.clarity, -100.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t11) { m.adjustments.clarity = v; }))
                .child(slider(cx, "lm-shp", "Sharpness", a.sharpness, 0.0, 100.0, 1.0, 0.0, "", 0, None, move |d, v| if let Some(m) = d.local.masks.iter_mut().find(|x| x.id == t12) { m.adjustments.sharpness = v; }))
        })
}

fn render_cleanup_section(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let comps = &app.develop.doc.cleanup.components;
    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.0))
                .children(["heal", "clone", "remove"].into_iter().map(|mode| {
                    let m = mode.to_owned();
                    secondary_button(
                        gpui::ElementId::Name(format!("cl-add-{mode}").into()),
                        format!("+ {}", mode),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let cid = format!("cl-{}", uuid::Uuid::new_v4());
                        this.develop.selected_cleanup_id = Some(cid.clone());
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
                .child(secondary_button("cl-add-redeye", "+ red eye").on_click(cx.listener(
                    |this, _, _, cx| {
                        let cid = format!("re-{}", uuid::Uuid::new_v4());
                        this.develop.selected_cleanup_id = Some(cid.clone());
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
        .children(comps.iter().enumerate().map(|(i, comp)| {
            let cid = comp.id().to_owned();
            let cid_t = cid.clone();
            let cid_s = cid.clone();
            let cid_d = cid.clone();
            let label = match comp {
                CleanupComponent::Repair { mode, .. } => format!("{mode} #{}", i + 1),
                CleanupComponent::RedEye { .. } => format!("red-eye #{}", i + 1),
            };
            div()
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(Theme::panel_raised())
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_size(px(12.0)).text_color(Theme::text()).child(label))
                .child(
                    div()
                        .flex()
                        .gap(px(4.0))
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
                            danger_button(gpui::ElementId::Name(format!("cl-rm-{i}").into()), "×")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let target = cid_d.clone();
                                    this.update_develop_doc(true, |d| {
                                        d.cleanup.components.retain(|c| c.id() != target);
                                    }, cx);
                                })),
                        ),
                )
        }))
}

fn render_advanced_drawer(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let open = app.develop.advanced_open;
    let entity = cx.entity().clone();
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
                .text_size(px(11.0))
                .text_color(Theme::text_dim())
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.develop.advanced_open = !this.develop.advanced_open;
                    cx.notify();
                }))
                .child("ADVANCED")
                .child(if open { "▾" } else { "▸" }),
        )
        .when(open, |el| {
            el.child(checkbox_row(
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
                        .children(["depth", "denoise", "raw-details", "super-resolution"].into_iter().map(|kind| {
                            let k = kind.to_owned();
                            secondary_button(
                                gpui::ElementId::Name(format!("proto-{kind}").into()),
                                format!("{kind} (Prototype)"),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let (Some(cid), Some(sid)) = (this.catalog_id.clone(), this.session_id.clone()) else {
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
                        })),
                )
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
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .text_size(px(14.0))
                .text_color(Theme::text())
                .child(format!("Download local ONNX {selector} model?")),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(Theme::text_muted())
                .child("Downloads the verified MIT-licensed ~99 MB ONNX segmentation model once to your local Darkroom cache for offline AI masking."),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    secondary_button("ai-dl-cancel", "Cancel").on_click(cx.listener(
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
        400.0,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.develop.ai_consent_selector = None;
                cx.notify();
            });
        },
        content,
    )
}
