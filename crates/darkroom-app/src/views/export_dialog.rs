use std::sync::atomic::Ordering;

use gpui::{Context, IntoElement, div, prelude::*, px};
use serde_json::{Value, json};

use crate::state::app_state::DarkroomApp;
use crate::ui::slider::thin_slider;
use crate::ui::theme::Theme;
use crate::ui::widgets::{
    checkbox_row, danger_button, divider_h, ghost_button, modal_backdrop, outline_button,
    primary_button,
};

pub fn render_export_dialog(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let entity = cx.entity().clone();
    let entity_q = cx.entity().clone();
    let entity_up = cx.entity().clone();
    let entity_wl = cx.entity().clone();
    let entity_proto = cx.entity().clone();

    let Some(modal) = app.export_modal.clone() else {
        return div().into_any_element();
    };
    let count = modal.entry_ids.len();
    let photo_lbl = if count == 1 { "photo" } else { "photos" };
    let opts = modal.options.clone();

    // Check if any target photo has an unaccepted/working prototype job
    let active_proto_count = app
        .prototype_jobs
        .iter()
        .filter(|job| {
            let status = job.get("status").and_then(Value::as_str).unwrap_or("");
            let eid = job
                .get("request")
                .and_then(|r| r.get("source"))
                .and_then(|s| s.get("entryId"))
                .and_then(Value::as_str)
                .unwrap_or("");
            modal.entry_ids.iter().any(|id| id == eid)
                && matches!(
                    status,
                    "queued" | "preparing" | "running" | "postprocess" | "awaiting-review"
                )
        })
        .count();
    let blocked_by_proto = active_proto_count > 0 && !modal.prototype_acknowledged;

    let body = if modal.running {
        let (idx, total, name, phase) = modal
            .progress
            .as_ref()
            .map(|p| (p.index + 1, p.total, p.entry_name.clone(), p.phase.clone()))
            .unwrap_or((1, count, String::new(), "Starting…".into()));
        let phase_frac = match phase.as_str() {
            "Decoding" => 0.25,
            "Rendering" => 0.60,
            "Encoding" => 0.85,
            _ => 0.5,
        };
        let pct = (((idx.saturating_sub(1)) as f32 + phase_frac) / total.max(1) as f32)
            .clamp(0.02, 1.0);
        div()
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(Theme::text())
                            .truncate()
                            .child(format!("{phase} ({idx}/{total}) — {name}")),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_family(Theme::mono_font())
                            .text_color(Theme::accent())
                            .child(format!("{:.0}%", pct * 100.0)),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .h(px(6.0))
                    .rounded_full()
                    .bg(Theme::panel())
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(pct))
                            .bg(Theme::accent()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .child(danger_button("exp-stop", "Stop export").on_click(cx.listener(
                        |this, _, _, cx| {
                            if let Some(m) = &this.export_modal {
                                m.cancel.store(true, Ordering::Relaxed);
                            }
                            cx.notify();
                        },
                    ))),
            )
    } else if let Some(summary) = &modal.summary {
        let reveal_token = summary.reveal_token.clone();
        let failed_ids: Vec<String> = summary
            .items
            .iter()
            .filter(|i| i.status == "failed")
            .map(|i| i.entry_id.clone())
            .collect();
        let cancelled_ids: Vec<String> = summary
            .items
            .iter()
            .filter(|i| i.status == "cancelled")
            .map(|i| i.entry_id.clone())
            .collect();

        div()
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            // Summary counters
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .children(
                        [
                            ("Exported", summary.exported, Theme::emerald_text()),
                            ("Skipped", summary.skipped, Theme::text_muted()),
                            ("Failed", summary.failed, Theme::red_text()),
                            ("Cancelled", summary.cancelled, Theme::amber_text()),
                        ]
                        .into_iter()
                        .map(|(lbl, val, col)| {
                            div()
                                .flex_1()
                                .p(px(10.0))
                                .rounded(px(6.0))
                                .bg(Theme::panel())
                                .border_1()
                                .border_color(Theme::border_subtle())
                                .flex()
                                .flex_col()
                                .items_center()
                                .child(
                                    div()
                                        .text_size(px(17.0))
                                        .font_family(Theme::mono_font())
                                        .text_color(col)
                                        .child(val.to_string()),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(Theme::text_faint())
                                        .child(lbl),
                                )
                        }),
                    ),
            )
            // Cancelled / failed banner
            .when(summary.cancelled > 0, |el| {
                el.child(
                    div()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(6.0))
                        .bg(Theme::amber_bg())
                        .border_1()
                        .border_color(Theme::amber_border())
                        .text_size(px(11.5))
                        .text_color(Theme::amber_text())
                        .child(format!(
                            "Export stopped early. {} file(s) remaining.",
                            summary.cancelled
                        )),
                )
            })
            // Full scrollable result list (no .take(12) truncation!)
            .child(
                div()
                    .id("exp-results-scroll")
                    .max_h(px(240.0))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .children(summary.items.iter().map(|item| {
                        let status_col = match item.status.as_str() {
                            "exported" => Theme::emerald_text(),
                            "failed" => Theme::red_text(),
                            "cancelled" => Theme::amber_text(),
                            _ => Theme::text_muted(),
                        };
                        let detail = item
                            .output_path
                            .clone()
                            .or_else(|| item.message.clone())
                            .unwrap_or_else(|| item.status.clone());
                        div()
                            .px(px(9.0))
                            .py(px(5.0))
                            .rounded(px(5.0))
                            .bg(Theme::panel())
                            .border_1()
                            .border_color(Theme::border_subtle())
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .text_size(px(11.0))
                            .child(
                                div()
                                    .font_family(Theme::mono_font())
                                    .text_color(Theme::text())
                                    .truncate()
                                    .child(item.entry_name.clone()),
                            )
                            .child(
                                div()
                                    .font_family(Theme::mono_font())
                                    .text_size(px(10.5))
                                    .text_color(status_col)
                                    .truncate()
                                    .child(detail),
                            )
                    })),
            )
            .child(divider_h())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(8.0))
                    .when(!failed_ids.is_empty(), |el| {
                        el.child(outline_button("exp-retry-failed", "Retry failed").on_click(
                            cx.listener(move |this, _, _, cx| {
                                if let Some(m) = &mut this.export_modal {
                                    m.entry_ids = failed_ids.clone();
                                    m.summary = None;
                                }
                                this.start_export(cx);
                            }),
                        ))
                    })
                    .when(!cancelled_ids.is_empty(), |el| {
                        el.child(
                            outline_button("exp-resume-rem", "Resume remaining").on_click(
                                cx.listener(move |this, _, _, cx| {
                                    if let Some(m) = &mut this.export_modal {
                                        m.entry_ids = cancelled_ids.clone();
                                        m.summary = None;
                                    }
                                    this.start_export(cx);
                                }),
                            ),
                        )
                    })
                    .when_some(reveal_token, |el, token| {
                        el.child(
                            outline_button("exp-reveal", "Show in folder").on_click(
                                cx.listener(move |this, _, _, _| {
                                    let b = this.backend.clone();
                                    let t = token.clone();
                                    this.tokio_rt.spawn(async move {
                                        let _ = b
                                            .invoke(
                                                "darkroom:show-in-folder",
                                                json!([{ "token": t }]),
                                            )
                                            .await;
                                    });
                                }),
                            ),
                        )
                    })
                    .child(primary_button("exp-done", "Done").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.export_modal = None;
                            cx.notify();
                        },
                    ))),
            )
    } else {
        // Idle 2-column configuration form matching ExportDialog.module.css
        let is_lossy_fmt = matches!(opts.format.as_str(), "jpeg" | "webp" | "avif");
        let is_webp = opts.format == "webp";
        let gps_enabled = opts.metadata_mode == "all";

        div()
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            // Prototype warning gate
            .when(active_proto_count > 0, |el| {
                el.child(
                    div()
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(Theme::amber_bg())
                        .border_1()
                        .border_color(Theme::amber_border())
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(Theme::amber_text())
                                .child(format!(
                                    "{active_proto_count} selected photo(s) have unaccepted Prototype jobs. Only accepted edits are exported."
                                )),
                        )
                        .child(checkbox_row(
                            "exp-proto-ack",
                            "Export without waiting for pending Prototype jobs",
                            modal.prototype_acknowledged,
                            move |checked, _, cx| {
                                entity_proto.update(cx, |this, cx| {
                                    if let Some(m) = &mut this.export_modal {
                                        m.prototype_acknowledged = checked;
                                    }
                                    cx.notify();
                                });
                            },
                        )),
                )
            })
            // Format selector
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .text_size(px(10.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(Theme::text_faint())
                            .child("FORMAT"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(4.0))
                            .children(["jpeg", "png", "webp", "avif", "tiff"].into_iter().map(
                                |fmt| {
                                    let f = fmt.to_owned();
                                    let active = opts.format == fmt;
                                    ghost_button(
                                        gpui::ElementId::Name(format!("exp-fmt-{fmt}").into()),
                                        fmt.to_uppercase(),
                                        active,
                                    )
                                    .flex_1()
                                    .border_1()
                                    .border_color(if active {
                                        Theme::accent()
                                    } else {
                                        Theme::border_subtle()
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(m) = &mut this.export_modal {
                                            m.options.format = f.clone();
                                        }
                                        cx.notify();
                                    }))
                                },
                            )),
                    ),
            )
            // Continuous Quality thin_slider (1..100) + WebP lossless toggle
            .when(is_lossy_fmt, |el| {
                let disabled = is_webp && opts.lossless;
                el.child(
                    div()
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
                                        .text_size(px(12.0))
                                        .text_color(Theme::text_muted())
                                        .child("Quality"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(thin_slider(
                                            "exp-quality-slider",
                                            180.0,
                                            opts.quality as f64,
                                            1.0,
                                            100.0,
                                            1.0,
                                            disabled,
                                            move |val, _, cx| {
                                                entity_q.update(cx, |this, cx| {
                                                    if let Some(m) = &mut this.export_modal {
                                                        m.options.quality =
                                                            (val.round() as u8).clamp(1, 100);
                                                    }
                                                    cx.notify();
                                                });
                                            },
                                        ))
                                        .child(
                                            div()
                                                .w(px(36.0))
                                                .text_right()
                                                .text_size(px(11.5))
                                                .font_family(Theme::mono_font())
                                                .text_color(Theme::text())
                                                .child(format!("{}%", opts.quality)),
                                        ),
                                ),
                        )
                        .when(is_webp, |el| {
                            el.child(checkbox_row(
                                "exp-webp-lossless",
                                "Lossless WebP",
                                opts.lossless,
                                move |checked, _, cx| {
                                    entity_wl.update(cx, |this, cx| {
                                        if let Some(m) = &mut this.export_modal {
                                            m.options.lossless = checked;
                                        }
                                        cx.notify();
                                    });
                                },
                            ))
                        }),
                )
            })
            // 2-Column Sizing + Filename Suffix grid
            .child(
                div()
                    .flex()
                    .gap(px(14.0))
                    // Left col: Sizing
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_faint())
                                    .child("RESIZE"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(4.0))
                                    .children(
                                        [
                                            ("original", "Original"),
                                            ("long-edge", "Long edge"),
                                            ("fit", "Fit"),
                                        ]
                                        .into_iter()
                                        .map(|(mode, lbl)| {
                                            let m_str = mode.to_owned();
                                            ghost_button(
                                                gpui::ElementId::Name(
                                                    format!("exp-sz-{mode}").into(),
                                                ),
                                                lbl,
                                                opts.size_mode == mode,
                                            )
                                            .flex_1()
                                            .border_1()
                                            .border_color(Theme::border_subtle())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(m) = &mut this.export_modal {
                                                    m.options.size_mode = m_str.clone();
                                                }
                                                cx.notify();
                                            }))
                                        }),
                                    ),
                            )
                            .when(opts.size_mode == "long-edge", |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(Theme::text_dim())
                                                .child("Long edge (px)"),
                                        )
                                        .child(div().flex_1().child(app.export_edge_input.clone())),
                                )
                            })
                            .when(opts.size_mode == "fit", |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(div().flex_1().child(app.export_width_input.clone()))
                                        .child(div().text_size(px(11.0)).text_color(Theme::text_faint()).child("×"))
                                        .child(div().flex_1().child(app.export_height_input.clone())),
                                )
                            })
                            .when(opts.size_mode != "original", |el| {
                                el.child(checkbox_row(
                                    "exp-never-upscale",
                                    "Never upscale smaller photos",
                                    opts.never_upscale,
                                    move |never_upscale, _, cx| {
                                        entity_up.update(cx, |this, cx| {
                                            if let Some(m) = &mut this.export_modal {
                                                m.options.never_upscale = never_upscale;
                                            }
                                            cx.notify();
                                        });
                                    },
                                ))
                            }),
                    )
                    // Right col: Filename suffix
                    .child(
                        div()
                            .w(px(180.0))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_faint())
                                    .child("FILENAME SUFFIX"),
                            )
                            .child(app.export_suffix_input.clone()),
                    ),
            )
            // Metadata + Always-visible GPS toggle (disabled if metadata != "all")
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(10.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(Theme::text_faint())
                            .child("METADATA"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(4.0))
                            .children(
                                [
                                    ("all", "Camera & description"),
                                    ("copyright", "Copyright only"),
                                    ("none", "None"),
                                ]
                                .into_iter()
                                .map(|(mode, lbl)| {
                                    let m_str = mode.to_owned();
                                    ghost_button(
                                        gpui::ElementId::Name(format!("exp-md-{mode}").into()),
                                        lbl,
                                        opts.metadata_mode == mode,
                                    )
                                    .flex_1()
                                    .border_1()
                                    .border_color(Theme::border_subtle())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(m) = &mut this.export_modal {
                                            m.options.metadata_mode = m_str.clone();
                                        }
                                        cx.notify();
                                    }))
                                }),
                            ),
                    )
                    .child(
                        div()
                            .when(!gps_enabled, |el| el.opacity(0.45))
                            .child(checkbox_row(
                                "exp-gps",
                                "Include GPS location",
                                opts.include_location && gps_enabled,
                                move |checked, _, cx| {
                                    if !gps_enabled {
                                        return;
                                    }
                                    entity.update(cx, |this, cx| {
                                        if let Some(m) = &mut this.export_modal {
                                            m.options.include_location = checked;
                                        }
                                        cx.notify();
                                    });
                                },
                            )),
                    ),
            )
            // Conflict policy
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .text_size(px(10.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(Theme::text_faint())
                            .child("EXISTING FILES"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(4.0))
                            .children(
                                [
                                    ("rename", "Rename (-2, -3…)"),
                                    ("skip", "Skip"),
                                    ("replace", "Replace"),
                                ]
                                .into_iter()
                                .map(|(pol, lbl)| {
                                    let p = pol.to_owned();
                                    ghost_button(
                                        gpui::ElementId::Name(format!("exp-pol-{pol}").into()),
                                        lbl,
                                        opts.conflict_policy == pol,
                                    )
                                    .flex_1()
                                    .border_1()
                                    .border_color(Theme::border_subtle())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(m) = &mut this.export_modal {
                                            m.options.conflict_policy = p.clone();
                                        }
                                        cx.notify();
                                    }))
                                }),
                            ),
                    ),
            )
            .when_some(modal.error.clone(), |el, err| {
                el.child(
                    div()
                        .p(px(8.0))
                        .rounded(px(6.0))
                        .bg(Theme::red_soft_bg())
                        .border_1()
                        .border_color(Theme::red_border())
                        .text_size(px(11.5))
                        .text_color(Theme::red_text())
                        .child(err),
                )
            })
            .child(divider_h())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(Theme::text_faint())
                            .child("8-bit sRGB with embedded ICC profile"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.0))
                            .child(
                                outline_button("exp-cancel", "Cancel").on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.export_modal = None;
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                primary_button(
                                    "exp-start",
                                    format!("Export {count} {photo_lbl}…"),
                                )
                                .when(blocked_by_proto, |el| el.opacity(0.45))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !blocked_by_proto {
                                        this.start_export(cx);
                                    }
                                })),
                            ),
                    ),
            )
    };

    let content = div()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(20.0))
                .py(px(14.0))
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_start()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(Theme::text())
                                .child(format!("Export {count} {photo_lbl}")),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(Theme::text_faint())
                                .child("Developed pixels · destination chosen on start"),
                        ),
                )
                .when(!modal.running, |el| {
                    el.child(
                        ghost_button("exp-close-x", "×", false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.export_modal = None;
                                cx.notify();
                            },
                        )),
                    )
                }),
        )
        .child(body);

    modal_backdrop(
        "export-dialog-backdrop",
        520.0,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                if let Some(m) = &this.export_modal
                    && !m.running
                {
                    this.export_modal = None;
                    cx.notify();
                }
            });
        },
        content,
    )
    .into_any_element()
}
