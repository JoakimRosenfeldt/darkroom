use std::sync::atomic::Ordering;

use gpui::{Context, IntoElement, div, prelude::*, px};
use serde_json::json;

use crate::state::app_state::DarkroomApp;
use crate::ui::theme::Theme;
use crate::ui::widgets::{
    checkbox_row, danger_button, divider_h, ghost_button, modal_backdrop, primary_button,
    secondary_button,
};

pub fn render_export_dialog(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let entity = cx.entity().clone();
    let Some(modal) = app.export_modal.clone() else {
        return div().into_any_element();
    };
    let count = modal.entry_ids.len();
    let opts = modal.options.clone();

    let body = if modal.running {
        let (idx, total, name, phase) = modal
            .progress
            .as_ref()
            .map(|p| (p.index + 1, p.total, p.entry_name.clone(), p.phase.clone()))
            .unwrap_or((1, count, String::new(), "Starting…".into()));
        let pct = (idx as f32 / total.max(1) as f32).clamp(0.0, 1.0);
        div()
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(Theme::text())
                    .child(format!("{phase} ({idx}/{total}) — {name}")),
            )
            .child(
                div()
                    .w_full()
                    .h(px(6.0))
                    .rounded(px(3.0))
                    .bg(Theme::panel_raised())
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
        div()
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .flex()
                    .gap(px(10.0))
                    .children([
                        ("Exported", summary.exported, Theme::pick_text()),
                        ("Skipped", summary.skipped, Theme::text_muted()),
                        ("Failed", summary.failed, Theme::danger()),
                        ("Cancelled", summary.cancelled, Theme::text_dim()),
                    ].into_iter().map(|(lbl, val, col)| {
                        div()
                            .flex_1()
                            .p(px(10.0))
                            .rounded(px(6.0))
                            .bg(Theme::panel_raised())
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(div().text_size(px(18.0)).text_color(col).child(val.to_string()))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(Theme::text_faint())
                                    .child(lbl),
                            )
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .max_h(px(200.0))
                    .children(summary.items.iter().take(12).map(|item| {
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(4.0))
                            .bg(Theme::panel_raised())
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(11.0))
                            .child(div().text_color(Theme::text()).child(item.entry_name.clone()))
                            .child(
                                div()
                                    .text_color(if item.status == "failed" {
                                        Theme::danger()
                                    } else {
                                        Theme::text_muted()
                                    })
                                    .child(
                                        item.message
                                            .clone()
                                            .unwrap_or_else(|| item.status.clone()),
                                    ),
                            )
                    })),
            )
            .child(divider_h())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .when_some(reveal_token, |el, token| {
                        el.child(
                            secondary_button("exp-reveal", "Show in folder").on_click(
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
        // Idle configuration form
        div()
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            // Format selector
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("FORMAT"))
                    .child(
                        div()
                            .flex()
                            .gap(px(4.0))
                            .children(["jpeg", "png", "webp", "avif", "tiff"].into_iter().map(|fmt| {
                                let f = fmt.to_owned();
                                ghost_button(
                                    gpui::ElementId::Name(format!("exp-fmt-{fmt}").into()),
                                    fmt.to_uppercase(),
                                    opts.format == fmt,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(m) = &mut this.export_modal {
                                        m.options.format = f.clone();
                                    }
                                    cx.notify();
                                }))
                            })),
                    ),
            )
            // Quality
            .when(matches!(opts.format.as_str(), "jpeg" | "webp" | "avif"), |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(Theme::text_muted())
                                .child(format!("Quality: {}%", opts.quality)),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(4.0))
                                .children([60u8, 75, 85, 90, 95, 100].into_iter().map(|q| {
                                    ghost_button(
                                        gpui::ElementId::Name(format!("exp-q-{q}").into()),
                                        format!("{q}"),
                                        opts.quality == q,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(m) = &mut this.export_modal {
                                            m.options.quality = q;
                                        }
                                        cx.notify();
                                    }))
                                })),
                        ),
                )
            })
            // Sizing
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("SIZE"))
                    .child(
                        div()
                            .flex()
                            .gap(px(4.0))
                            .children([
                                ("original", "Original"),
                                ("long-edge", "Long edge 2048px"),
                                ("fit", "Fit 1920×1080"),
                            ].into_iter().map(|(mode, lbl)| {
                                let m_str = mode.to_owned();
                                ghost_button(
                                    gpui::ElementId::Name(format!("exp-sz-{mode}").into()),
                                    lbl,
                                    opts.size_mode == mode,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(m) = &mut this.export_modal {
                                        m.options.size_mode = m_str.clone();
                                        if m_str == "fit" {
                                            m.options.max_width = 1920;
                                            m.options.max_height = 1080;
                                        } else if m_str == "long-edge" {
                                            m.options.max_edge = 2048;
                                        }
                                    }
                                    cx.notify();
                                }))
                            })),
                    ),
            )
            // Metadata
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("METADATA"))
                    .child(
                        div()
                            .flex()
                            .gap(px(4.0))
                            .children([
                                ("all", "Camera & description"),
                                ("copyright", "Copyright only"),
                                ("none", "None"),
                            ].into_iter().map(|(mode, lbl)| {
                                let m_str = mode.to_owned();
                                ghost_button(
                                    gpui::ElementId::Name(format!("exp-md-{mode}").into()),
                                    lbl,
                                    opts.metadata_mode == mode,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(m) = &mut this.export_modal {
                                        m.options.metadata_mode = m_str.clone();
                                    }
                                    cx.notify();
                                }))
                            })),
                    )
                    .when(opts.metadata_mode == "all", |el| {
                        let e = entity.clone();
                        el.child(checkbox_row(
                            "exp-gps",
                            "Include GPS location",
                            opts.include_location,
                            move |checked, _, cx| {
                                e.update(cx, |this, cx| {
                                    if let Some(m) = &mut this.export_modal {
                                        m.options.include_location = checked;
                                    }
                                    cx.notify();
                                });
                            },
                        ))
                    }),
            )
            // Conflict policy
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(Theme::text_dim())
                            .child("EXISTING FILES"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(4.0))
                            .children([
                                ("rename", "Rename (-2, -3…)"),
                                ("skip", "Skip"),
                                ("replace", "Replace"),
                            ].into_iter().map(|(pol, lbl)| {
                                let p = pol.to_owned();
                                ghost_button(
                                    gpui::ElementId::Name(format!("exp-pol-{pol}").into()),
                                    lbl,
                                    opts.conflict_policy == pol,
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(m) = &mut this.export_modal {
                                        m.options.conflict_policy = p.clone();
                                    }
                                    cx.notify();
                                }))
                            })),
                    ),
            )
            .when_some(modal.error.clone(), |el, err| {
                el.child(
                    div()
                        .text_size(px(11.5))
                        .text_color(Theme::danger())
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
                                secondary_button("exp-cancel", "Cancel").on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.export_modal = None;
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                primary_button("exp-start", format!("Export {count} photo(s)…"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.start_export(cx);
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
                .text_size(px(14.0))
                .text_color(Theme::text())
                .child(format!("Export ({count} selected)")),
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
