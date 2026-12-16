use gpui::{Context, IntoElement, div, prelude::*, px};
use serde_json::{Value, json};

use crate::state::app_state::DarkroomApp;
use crate::ui::theme::Theme;
use crate::ui::widgets::{
    checkbox_row, danger_button, divider_h, ghost_button, modal_backdrop, outline_button,
    pill_badge, primary_button,
};

pub fn render_catalog_manager(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let e_sched = cx.entity().clone();
    let cm = &app.catalog_manager;
    let active_name = app
        .folder_name
        .clone()
        .unwrap_or_else(|| "No active catalog".into());
    let has_active = app.catalog_id.is_some();
    let unresolved_count = app.unresolved_entries.len();
    let health_label = if unresolved_count > 0 {
        format!("{unresolved_count} unresolved")
    } else {
        "Healthy".into()
    };

    // Fingerprint coverage summary
    let total_assets = app.entries.len();
    let valid_fps = app
        .entries
        .iter()
        .filter(|e| e.fingerprint_status.as_deref() == Some("valid"))
        .count();

    let content = div()
        .flex()
        .flex_col()
        .max_h(px(740.0))
        // Header matching CatalogManager.tsx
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
                                .child("Catalogs"),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(Theme::text_faint())
                                .child("Manage local photo catalogs, linked folders, imports, and maintenance."),
                        ),
                )
                .child(
                    outline_button("cat-mgr-close", "Close").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.catalog_manager_open = false;
                            cx.notify();
                        },
                    )),
                ),
        )
        // Single scrollable stack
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
                // 1. Create Catalog input + button
                .child(
                    div()
                        .p(px(14.0))
                        .rounded(px(8.0))
                        .bg(Theme::panel())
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
                                .child("CREATE CATALOG"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(div().flex_1().child(app.catalog_new_name_input.clone()))
                                .child(
                                    primary_button("cm-create-cat", "Create & choose folder…")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let name = this
                                                .catalog_new_name_input
                                                .read(cx)
                                                .value()
                                                .trim()
                                                .to_owned();
                                            let name = if name.is_empty() {
                                                "My Darkroom Library".into()
                                            } else {
                                                name
                                            };
                                            let backend = this.backend.clone();
                                            let rt = this.tokio_rt.clone();
                                            this.catalog_new_name_input
                                                .update(cx, |i, cx| i.clear(cx));
                                            cx.spawn(async move |this, cx| {
                                                let res = rt
                                                    .spawn(async move {
                                                        backend
                                                            .invoke_with_dialogs(
                                                                "darkroom:catalog-create",
                                                                json!([{ "displayName": name }]),
                                                            )
                                                            .await
                                                    })
                                                    .await;
                                                let _ = this.update(cx, |app, cx| {
                                                    if let Ok(Ok(val)) = res
                                                        && !val.is_null()
                                                    {
                                                        app.apply_catalog_snapshot(&val);
                                                        app.start_catalog_scan(cx);
                                                    }
                                                    cx.notify();
                                                });
                                            })
                                            .detach();
                                        })),
                                ),
                        ),
                )
                // 2. Active Catalog + Inline Rename + Roots
                .child(
                    div()
                        .p(px(14.0))
                        .rounded(px(8.0))
                        .bg(Theme::panel())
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
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(13.5))
                                                .font_weight(gpui::FontWeight::MEDIUM)
                                                .text_color(Theme::text())
                                                .child(active_name),
                                        )
                                        .when(has_active, |el| {
                                            el.child(pill_badge(health_label).text_color(
                                                if unresolved_count > 0 {
                                                    Theme::amber_text()
                                                } else {
                                                    Theme::emerald_text()
                                                },
                                            ))
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.0))
                                        .child(
                                            primary_button("cm-add-root", "Add folder…")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.create_or_add_folder_dialog(cx);
                                                })),
                                        )
                                        .when(has_active, |el| {
                                            el.child(
                                                outline_button("cm-rescan", "Rescan").on_click(
                                                    cx.listener(|this, _, _, cx| {
                                                        this.start_catalog_scan(cx);
                                                    }),
                                                ),
                                            )
                                            .child(
                                                outline_button("cm-close-cat", "Close").on_click(
                                                    cx.listener(|this, _, _, cx| {
                                                        this.close_catalog(cx);
                                                    }),
                                                ),
                                            )
                                        }),
                                ),
                        )
                        // Inline Rename active catalog
                        .when(has_active, |el| {
                            el.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(div().flex_1().child(app.catalog_rename_input.clone()))
                                    .child(
                                        outline_button("cm-rename-btn", "Rename").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                let next = this
                                                    .catalog_rename_input
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_owned();
                                                let (Some(cid), Some(sid)) = (
                                                    this.catalog_id.clone(),
                                                    this.session_id.clone(),
                                                ) else {
                                                    return;
                                                };
                                                if next.is_empty() {
                                                    return;
                                                }
                                                let b = this.backend.clone();
                                                let rt = this.tokio_rt.clone();
                                                this.folder_name = Some(next.clone());
                                                this.catalog_rename_input
                                                    .update(cx, |i, cx| i.clear(cx));
                                                cx.notify();
                                                cx.spawn(async move |this, cx| {
                                                    let _ = rt
                                                        .spawn(async move {
                                                            b.invoke(
                                                                "darkroom:catalog-rename",
                                                                json!([{
                                                                    "catalogId": cid,
                                                                    "sessionId": sid,
                                                                    "displayName": next,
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
                                            }),
                                        ),
                                    ),
                            )
                        })
                        // Linked roots with scanState / watchState / unresolved count
                        .children(app.catalog_roots.iter().enumerate().map(|(idx, root)| {
                            let path = root["canonicalPath"]
                                .as_str()
                                .or_else(|| root["path"].as_str())
                                .unwrap_or("(root)");
                            let health = root["health"].as_str().unwrap_or("online");
                            let scan_state = root["scanState"].as_str().unwrap_or("idle");
                            let watch_state = root["watchState"].as_str().unwrap_or("watching");
                            let root_id = root["rootId"]
                                .as_str()
                                .or_else(|| root["id"].as_str())
                                .unwrap_or("")
                                .to_owned();
                            div()
                                .px(px(10.0))
                                .py(px(8.0))
                                .rounded(px(6.0))
                                .bg(Theme::panel_raised())
                                .border_1()
                                .border_color(Theme::border_subtle())
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .font_family(Theme::mono_font())
                                                .text_color(Theme::text())
                                                .truncate()
                                                .child(path.to_owned()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.0))
                                                .font_family(Theme::mono_font())
                                                .text_color(Theme::text_faint())
                                                .child(format!(
                                                    "Health: {health} · Scan: {scan_state} · Watch: {watch_state}"
                                                )),
                                        ),
                                )
                                .child(
                                    outline_button(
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
                // 3. Relink missing files card (only when unresolved > 0)
                .when(unresolved_count > 0 && has_active, |el| {
                    el.child(
                        div()
                            .p(px(14.0))
                            .rounded(px(8.0))
                            .bg(Theme::amber_bg())
                            .border_1()
                            .border_color(Theme::amber_border())
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .text_color(Theme::amber_text())
                                            .child(format!(
                                                "{unresolved_count} unresolved catalog file(s)"
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(Theme::text_muted())
                                            .child("Relink moved folders or preview candidate matches by filename/fingerprint."),
                                    ),
                            )
                            .child(
                                outline_button("cm-relink-assets", "Preview relink…").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        run_admin_action(
                                            this,
                                            "darkroom:catalog-relink-assets",
                                            true,
                                            cx,
                                        );
                                    }),
                                ),
                            ),
                    )
                })
                // 4. File Fingerprints status card
                .when(has_active, |el| {
                    el.child(
                        div()
                            .p(px(12.0))
                            .rounded(px(8.0))
                            .bg(Theme::panel())
                            .border_1()
                            .border_color(Theme::border_subtle())
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(Theme::text())
                                            .child("File Fingerprints (SHA-256)"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_family(Theme::mono_font())
                                            .text_color(Theme::text_faint())
                                            .child(format!("{valid_fps} / {total_assets} assets indexed")),
                                    ),
                            )
                            .child(
                                outline_button("cm-fp-start", "Build / refresh").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        run_admin_action(
                                            this,
                                            "darkroom:catalog-fingerprint-start",
                                            false,
                                            cx,
                                        );
                                    }),
                                ),
                            ),
                    )
                })
                // 5. Collapsible Manual Import panel
                .when(has_active, |el| {
                    el.child(
                        div()
                            .p(px(12.0))
                            .rounded(px(8.0))
                            .bg(Theme::panel())
                            .border_1()
                            .border_color(Theme::border_subtle())
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("cm-man-imp-tog")
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.catalog_manager.manual_import_open =
                                            !this.catalog_manager.manual_import_open;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(Theme::text())
                                            .child("Manual Import (Add / Copy / Move)"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(Theme::text_dim())
                                            .child(if cm.manual_import_open { "▾" } else { "▸" }),
                                    ),
                            )
                            .when(cm.manual_import_open, |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .gap(px(4.0))
                                        .children(
                                            [("add", "Add in place"), ("copy", "Copy"), ("move", "Move")]
                                                .into_iter()
                                                .map(|(k, lbl)| {
                                                    let ko = k.to_owned();
                                                    ghost_button(
                                                        gpui::ElementId::Name(
                                                            format!("cm-imp-act-{k}").into(),
                                                        ),
                                                        lbl,
                                                        cm.import_action == k,
                                                    )
                                                    .flex_1()
                                                    .border_1()
                                                    .border_color(Theme::border_subtle())
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.catalog_manager.import_action =
                                                            ko.clone();
                                                        cx.notify();
                                                    }))
                                                }),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .flex()
                                                .gap(px(4.0))
                                                .child(
                                                    ghost_button(
                                                        "cm-imp-dup-skip",
                                                        "Skip dupes",
                                                        cm.import_duplicates == "skip",
                                                    )
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.catalog_manager.import_duplicates =
                                                            "skip".into();
                                                        cx.notify();
                                                    })),
                                                )
                                                .child(
                                                    ghost_button(
                                                        "cm-imp-dup-keep",
                                                        "Keep dupes",
                                                        cm.import_duplicates == "keep",
                                                    )
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.catalog_manager.import_duplicates =
                                                            "keep".into();
                                                        cx.notify();
                                                    })),
                                                ),
                                        )
                                        .child(
                                            primary_button("cm-imp-run", "Choose source & import…")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    run_admin_action(
                                                        this,
                                                        "darkroom:catalog-manual-import",
                                                        true,
                                                        cx,
                                                    );
                                                })),
                                        ),
                                )
                            }),
                    )
                })
                // 6. Collapsible Auto Import · Copy panel
                .when(has_active, |el| {
                    el.child(
                        div()
                            .p(px(12.0))
                            .rounded(px(8.0))
                            .bg(Theme::panel())
                            .border_1()
                            .border_color(Theme::border_subtle())
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("cm-auto-imp-tog")
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.catalog_manager.auto_import_open =
                                            !this.catalog_manager.auto_import_open;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(Theme::text())
                                            .child("Auto Import · Copy"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(Theme::text_dim())
                                            .child(if cm.auto_import_open { "▾" } else { "▸" }),
                                    ),
                            )
                            .when(cm.auto_import_open, |el| {
                                el.child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(Theme::text_muted())
                                        .child("Watch a source folder and copy newly arriving photos into your catalog automatically."),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(6.0))
                                        .child(outline_button("cm-ai-cfg", "Configure watched folder…").on_click(cx.listener(|this, _, _, cx| {
                                            run_admin_action(this, "darkroom:catalog-auto-import-configure", true, cx);
                                        })))
                                        .child(outline_button("cm-ai-status", "Refresh status").on_click(cx.listener(|this, _, _, cx| {
                                            run_admin_action(this, "darkroom:catalog-auto-import-status", false, cx);
                                        })))
                                        .child(outline_button("cm-ai-clear", "Clear completed").on_click(cx.listener(|this, _, _, cx| {
                                            run_admin_action(this, "darkroom:catalog-auto-import-clear", false, cx);
                                        }))),
                                )
                            }),
                    )
                })
                // 7. Recent Catalogs with displayName + Delete confirmation
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(Theme::text_faint())
                                .child("RECENT CATALOGS"),
                        )
                        .children(app.catalogs.iter().enumerate().map(|(idx, cat)| {
                            let cid = cat["catalogId"]
                                .as_str()
                                .or_else(|| cat["id"].as_str())
                                .unwrap_or("")
                                .to_owned();
                            let name = cat["displayName"]
                                .as_str()
                                .or_else(|| cat["name"].as_str())
                                .unwrap_or("Catalog")
                                .to_owned();
                            let is_active = app.catalog_id.as_deref() == Some(cid.as_str());
                            let cid_open = cid.clone();
                            let cid_del = cid.clone();
                            let name_del = name.clone();
                            div()
                                .px(px(10.0))
                                .py(px(7.0))
                                .rounded(px(6.0))
                                .bg(Theme::panel())
                                .border_1()
                                .border_color(if is_active {
                                    Theme::accent()
                                } else {
                                    Theme::border_subtle()
                                })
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
                                                .text_size(px(12.0))
                                                .text_color(if is_active {
                                                    Theme::accent()
                                                } else {
                                                    Theme::text()
                                                })
                                                .child(name),
                                        )
                                        .when(is_active, |el| el.child(pill_badge("Active"))),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.0))
                                        .when(!is_active, |el| {
                                            el.child(
                                                outline_button(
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
                                                    "Delete…",
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.catalog_manager.delete_catalog_id =
                                                        Some(cid_del.clone());
                                                    this.catalog_manager.delete_catalog_name =
                                                        name_del.clone();
                                                    cx.notify();
                                                })),
                                            )
                                        }),
                                )
                        }))
                        // Inline Delete catalog confirmation card
                        .when_some(cm.delete_catalog_id.clone(), |el, del_id| {
                            let del_name = cm.delete_catalog_name.clone();
                            el.child(
                                div()
                                    .p(px(12.0))
                                    .rounded(px(8.0))
                                    .bg(Theme::red_soft_bg())
                                    .border_1()
                                    .border_color(Theme::red_border())
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(Theme::red_text())
                                            .child(format!(
                                                "Delete catalog “{del_name}”? Photo files on disk are not deleted."
                                            )),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .gap(px(6.0))
                                            .child(
                                                outline_button("cm-del-cancel", "Cancel").on_click(
                                                    cx.listener(|this, _, _, cx| {
                                                        this.catalog_manager.delete_catalog_id = None;
                                                        cx.notify();
                                                    }),
                                                ),
                                            )
                                            .child(
                                                danger_button("cm-del-confirm", "Confirm delete")
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.catalog_manager.delete_catalog_id = None;
                                                        let backend = this.backend.clone();
                                                        let rt = this.tokio_rt.clone();
                                                        let c = del_id.clone();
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
                                            ),
                                    ),
                            )
                        }),
                )
                .child(divider_h())
                // 8. Collapsible Catalog Administration
                .when(has_active, |el| {
                    el.child(
                        div()
                            .p(px(12.0))
                            .rounded(px(8.0))
                            .bg(Theme::panel())
                            .border_1()
                            .border_color(Theme::border_subtle())
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .id("cm-admin-tog")
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.catalog_manager.admin_open =
                                            !this.catalog_manager.admin_open;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(gpui::FontWeight::MEDIUM)
                                            .text_color(Theme::text())
                                            .child("Catalog Administration & Maintenance"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(Theme::text_dim())
                                            .child(if cm.admin_open { "▾" } else { "▸" }),
                                    ),
                            )
                            .when(cm.admin_open, |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .gap(px(6.0))
                                        .child(outline_button("cm-inspect", "Inspect").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                run_admin_action(this, "darkroom:catalog-admin-inspect", false, cx);
                                            }),
                                        ))
                                        .child(outline_button("cm-backup", "Backup now").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                run_admin_action(this, "darkroom:catalog-admin-backup", false, cx);
                                            }),
                                        ))
                                        .child(outline_button("cm-export-pkg", "Export package…").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                run_admin_action(this, "darkroom:catalog-admin-export", true, cx);
                                            }),
                                        ))
                                        .child(outline_button("cm-import-new", "Import as new…").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                run_admin_action(this, "darkroom:catalog-admin-import-package", true, cx);
                                            }),
                                        ))
                                        .child(outline_button("cm-validate-pkg", "Validate package…").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                run_admin_action(this, "darkroom:catalog-admin-validate-package", true, cx);
                                            }),
                                        ))
                                        .child(outline_button("cm-opt-prev", "Preview optimize").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.catalog_manager.optimize_preview =
                                                    Some(json!({ "ready": true }));
                                                run_admin_action(this, "darkroom:catalog-admin-inspect", false, cx);
                                            }),
                                        ))
                                        .when(cm.optimize_preview.is_some(), |el| {
                                            el.child(
                                                primary_button("cm-opt-confirm", "Confirm optimize")
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.catalog_manager.optimize_preview = None;
                                                        run_admin_action(
                                                            this,
                                                            "darkroom:catalog-admin-optimize",
                                                            false,
                                                            cx,
                                                        );
                                                    })),
                                            )
                                        })
                                        .child(outline_button("cm-analyze-meta", "Analyze EXIF/XMP").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                run_admin_action(this, "darkroom:catalog-analyze-metadata", false, cx);
                                            }),
                                        )),
                                )
                                .child(checkbox_row(
                                    "cm-sched-backup",
                                    "Enable automatic scheduled catalog backups",
                                    cm.scheduled_backup_enabled,
                                    move |checked, _, cx| {
                                        e_sched.update(cx, |this, cx| {
                                            this.catalog_manager.scheduled_backup_enabled = checked;
                                            cx.notify();
                                        });
                                    },
                                ))
                                .when_some(cm.admin_message.clone(), |el, msg| {
                                    el.child(
                                        div()
                                            .p(px(10.0))
                                            .rounded(px(6.0))
                                            .bg(Theme::panel_raised())
                                            .border_1()
                                            .border_color(Theme::border_subtle())
                                            .text_size(px(11.0))
                                            .font_family(Theme::mono_font())
                                            .text_color(Theme::text_muted())
                                            .child(msg),
                                    )
                                })
                            }),
                    )
                })
                // 9. Collapsible Support / Formats & Native GPU Info
                .child(
                    div()
                        .p(px(12.0))
                        .rounded(px(8.0))
                        .bg(Theme::panel())
                        .border_1()
                        .border_color(Theme::border_subtle())
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("cm-support-tog")
                                .flex()
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.catalog_manager.support_open =
                                        !this.catalog_manager.support_open;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(Theme::text())
                                        .child("Support / Formats & GPU Runtime"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(Theme::text_dim())
                                        .child(if cm.support_open { "▾" } else { "▸" }),
                                ),
                        )
                        .when(cm.support_open, |el| {
                            el.child(
                                div()
                                    .p(px(10.0))
                                    .rounded(px(6.0))
                                    .bg(Theme::panel_raised())
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.0))
                                    .text_size(px(11.0))
                                    .font_family(Theme::mono_font())
                                    .text_color(Theme::text_muted())
                                    .children(format_support_lines(&cm.format_report).into_iter().map(|line| {
                                        div().child(line)
                                    })),
                            )
                        }),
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

fn format_support_lines(report: &Option<Value>) -> Vec<String> {
    let gpu = darkroom_engine::gpu_info_sync()
        .map(|g| format!("GPU: {} ({}, {})", g.adapter, g.backend, g.device_type))
        .unwrap_or_else(|e| format!("GPU: CPU fallback ({e})"));
    let nikon = report
        .as_ref()
        .and_then(|r| r.get("nikon"))
        .and_then(|n| n.get("status").and_then(Value::as_str))
        .unwrap_or("LibRaw 0.22.1 native (NEF lossless & compressed)");
    vec![
        gpu,
        format!("Nikon RAW: {nikon}"),
        "Input formats: NEF, JPEG, PNG, WebP".into(),
        "Export formats: JPEG, PNG, WebP (lossy & lossless), AVIF, TIFF (8/16-bit)".into(),
        "Operations: v3 GPU pipeline, ONNX AI Masking (offline), XMP sidecar sync".into(),
    ]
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
    app.catalog_manager.admin_open = true;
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
                    let truncated: String = text.chars().take(320).collect();
                    app.catalog_manager.admin_message = Some(format!("Completed: {truncated}"));
                    app.refresh_active_catalog(cx);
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
