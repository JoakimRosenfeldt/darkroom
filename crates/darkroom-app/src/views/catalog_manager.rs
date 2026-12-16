use gpui::{Context, IntoElement, div, prelude::*, px};
use serde_json::{Value, json};

use crate::state::app_state::DarkroomApp;
use crate::ui::theme::Theme;
use crate::ui::widgets::{
    danger_button, divider_h, modal_backdrop, pill_badge, primary_button, secondary_button,
};

pub fn render_catalog_manager(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let active_name = app
        .folder_name
        .clone()
        .unwrap_or_else(|| "No active catalog".into());
    let has_active = app.catalog_id.is_some();

    let content = div()
        .flex()
        .flex_col()
        .max_h(px(740.0))
        // Header
        .child(
            div()
                .px(px(20.0))
                .py(px(14.0))
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(Theme::text())
                        .child("Catalog Manager"),
                )
                .child(
                    secondary_button("cat-mgr-close", "Done").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.catalog_manager_open = false;
                            cx.notify();
                        },
                    )),
                ),
        )
        // Scrollable body
        .child(
            div()
                .id("cat-mgr-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(16.0))
                // Active Catalog & Roots
                .child(
                    div()
                        .p(px(14.0))
                        .rounded(px(8.0))
                        .bg(Theme::panel_raised())
                        .border_1()
                        .border_color(Theme::border_subtle())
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
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .text_color(Theme::text())
                                                .child(active_name),
                                        )
                                        .when(has_active, |el| el.child(pill_badge("Healthy"))),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.0))
                                        .child(
                                            primary_button("cm-add-root", "Add photo folder…")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.create_or_add_folder_dialog(cx);
                                                })),
                                        )
                                        .when(has_active, |el| {
                                            el.child(
                                                secondary_button("cm-rescan", "Rescan").on_click(
                                                    cx.listener(|this, _, _, cx| {
                                                        this.start_catalog_scan(cx);
                                                    }),
                                                ),
                                            )
                                            .child(
                                                secondary_button("cm-close-cat", "Close").on_click(
                                                    cx.listener(|this, _, _, cx| {
                                                        this.close_catalog(cx);
                                                    }),
                                                ),
                                            )
                                        }),
                                ),
                        )
                        // Linked roots list
                        .children(app.catalog_roots.iter().enumerate().map(|(idx, root)| {
                            let path = root["canonicalPath"]
                                .as_str()
                                .or_else(|| root["path"].as_str())
                                .unwrap_or("(root)");
                            let health = root["health"].as_str().unwrap_or("online");
                            let root_id = root["rootId"]
                                .as_str()
                                .or_else(|| root["id"].as_str())
                                .unwrap_or("")
                                .to_owned();
                            div()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(Theme::panel())
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(11.5))
                                .child(
                                    div()
                                        .text_color(Theme::text_muted())
                                        .truncate()
                                        .child(format!("{path} ({health})")),
                                )
                                .child(
                                    secondary_button(
                                        gpui::ElementId::Name(format!("cm-relink-{idx}").into()),
                                        "Relink…",
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let (Some(cid), Some(sid)) =
                                            (this.catalog_id.clone(), this.session_id.clone())
                                        else {
                                            return;
                                        };
                                        let backend = this.backend.clone();
                                        let rt = this.tokio_rt.clone();
                                        let rid = root_id.clone();
                                        cx.spawn(async move |this, cx| {
                                            let _ = rt
                                                .spawn(async move {
                                                    backend
                                                        .invoke_with_dialogs(
                                                            "darkroom:catalog-relink-root",
                                                            json!([{
                                                                "catalogId": cid,
                                                                "sessionId": sid,
                                                                "rootId": rid,
                                                            }]),
                                                        )
                                                        .await
                                                })
                                                .await;
                                            let _ = this.update(cx, |app, cx| {
                                                app.refresh_active_catalog(cx);
                                            });
                                        })
                                        .detach();
                                    })),
                                )
                        })),
                )
                // Recent Catalogs
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(Theme::text_dim())
                                .child("RECENT CATALOGS"),
                        )
                        .children(app.catalogs.iter().enumerate().map(|(idx, cat)| {
                            let cid = cat["catalogId"]
                                .as_str()
                                .or_else(|| cat["id"].as_str())
                                .unwrap_or("")
                                .to_owned();
                            let name = cat["name"].as_str().unwrap_or("Catalog").to_owned();
                            let is_active = app.catalog_id.as_deref() == Some(cid.as_str());
                            let cid_open = cid.clone();
                            let cid_rem = cid.clone();
                            div()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(Theme::panel_raised())
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(if is_active {
                                            Theme::accent()
                                        } else {
                                            Theme::text()
                                        })
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.0))
                                        .when(!is_active, |el| {
                                            el.child(
                                                secondary_button(
                                                    gpui::ElementId::Name(
                                                        format!("cm-open-{idx}").into(),
                                                    ),
                                                    "Open",
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.switch_catalog(cid_open.clone(), cx);
                                                })),
                                            )
                                        })
                                        .when(!is_active, |el| {
                                            el.child(
                                                danger_button(
                                                    gpui::ElementId::Name(
                                                        format!("cm-rm-{idx}").into(),
                                                    ),
                                                    "Remove",
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let backend = this.backend.clone();
                                                    let rt = this.tokio_rt.clone();
                                                    let c = cid_rem.clone();
                                                    cx.spawn(async move |this, cx| {
                                                        let _ = rt
                                                            .spawn(async move {
                                                                backend
                                                                    .invoke(
                                                                        "darkroom:catalog-remove",
                                                                        json!([{ "catalogId": c }]),
                                                                    )
                                                                    .await
                                                            })
                                                            .await;
                                                        let _ = this.update(cx, |app, cx| {
                                                            app.bootstrap_catalog(cx);
                                                        });
                                                    })
                                                    .detach();
                                                })),
                                            )
                                        }),
                                )
                        })),
                )
                .child(divider_h())
                // Administration (Backup, Export Package, Validate, Optimize, Fingerprints, Metadata Analysis)
                .when(has_active, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(Theme::text_dim())
                                    .child("ADMINISTRATION & MAINTENANCE"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(8.0))
                                    .child(
                                        secondary_button("cm-inspect", "Inspect").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                run_admin_action(this, "darkroom:catalog-admin-inspect", false, cx);
                                            }),
                                        ),
                                    )
                                    .child(
                                        secondary_button("cm-backup", "Backup now").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                run_admin_action(this, "darkroom:catalog-admin-backup", false, cx);
                                            }),
                                        ),
                                    )
                                    .child(
                                        secondary_button("cm-export-pkg", "Export package…")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                run_admin_action(this, "darkroom:catalog-admin-export", true, cx);
                                            })),
                                    )
                                    .child(
                                        secondary_button("cm-validate-pkg", "Validate package…")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                run_admin_action(this, "darkroom:catalog-admin-validate-package", true, cx);
                                            })),
                                    )
                                    .child(
                                        secondary_button("cm-optimize", "Optimize catalog")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                run_admin_action(this, "darkroom:catalog-admin-optimize", false, cx);
                                            })),
                                    )
                                    .child(
                                        secondary_button("cm-analyze-meta", "Analyze EXIF/XMP")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                run_admin_action(this, "darkroom:catalog-analyze-metadata", false, cx);
                                            })),
                                    ),
                            )
                            .when_some(app.catalog_manager.admin_message.clone(), |el, msg| {
                                el.child(
                                    div()
                                        .p(px(10.0))
                                        .rounded(px(6.0))
                                        .bg(Theme::panel_raised())
                                        .text_size(px(11.0))
                                        .text_color(Theme::text_muted())
                                        .child(msg),
                                )
                            }),
                    )
                })
                .child(divider_h())
                // Support / Formats & Native GPU Info
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(Theme::text_dim())
                                .child("SUPPORT / FORMATS & GPU"),
                        )
                        .child(
                            div()
                                .p(px(10.0))
                                .rounded(px(6.0))
                                .bg(Theme::panel_raised())
                                .text_size(px(11.0))
                                .text_color(Theme::text_muted())
                                .child(format_support_summary(&app.catalog_manager.format_report)),
                        ),
                ),
        );

    modal_backdrop(
        "catalog-manager-backdrop",
        672.0,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.catalog_manager_open = false;
                cx.notify();
            });
        },
        content,
    )
}

fn format_support_summary(report: &Option<Value>) -> String {
    let gpu = darkroom_engine::gpu_info_sync()
        .map(|g| format!("GPU: {} ({}, {})", g.adapter, g.backend, g.device_type))
        .unwrap_or_else(|e| format!("GPU: CPU fallback ({e})"));
    let nikon = report
        .as_ref()
        .and_then(|r| r.get("nikon"))
        .and_then(|n| n.get("status").and_then(Value::as_str))
        .unwrap_or("LibRaw 0.22.1 native");
    format!("{gpu} · Nikon RAW runtime: {nikon} · Formats: NEF, JPEG, PNG, WebP (Export: JPEG, PNG, WebP, AVIF, TIFF)")
}

fn run_admin_action(
    app: &mut DarkroomApp,
    channel: &'static str,
    with_dialogs: bool,
    cx: &mut Context<DarkroomApp>,
) {
    let (Some(cid), Some(sid)) = (app.catalog_id.clone(), app.session_id.clone()) else {
        return;
    };
    let backend = app.backend.clone();
    let rt = app.tokio_rt.clone();
    app.catalog_manager.admin_message = Some(format!("Running {channel}…"));
    cx.notify();

    cx.spawn(async move |this, cx| {
        let args = if channel == "darkroom:catalog-admin-validate-package" {
            json!([])
        } else {
            json!([{ "catalogId": cid, "sessionId": sid }])
        };
        let res = rt
            .spawn(async move {
                if with_dialogs {
                    backend.invoke_with_dialogs(channel, args).await
                } else {
                    backend.invoke(channel, args).await
                }
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r);

        let _ = this.update(cx, |app, cx| {
            match res {
                Ok(val) => {
                    let text = serde_json::to_string(&val).unwrap_or_else(|_| "Done".into());
                    let truncated: String = text.chars().take(280).collect();
                    app.catalog_manager.admin_message = Some(format!("Completed: {truncated}"));
                }
                Err(err) => {
                    app.catalog_manager.admin_message = Some(format!("Error: {err}"));
                }
            }
            cx.notify();
        });
    })
    .detach();
}
