use darkroom_engine::v3::DevelopDocumentV3;
use gpui::{Context, Div, IntoElement, div, prelude::*, px};
use serde_json::{Value, json};

use crate::state::app_state::DarkroomApp;
use crate::ui::theme::Theme;
use crate::ui::widgets::{
    checkbox_row, danger_button, divider_h, format_bytes, ghost_button, outline_button,
    primary_button, secondary_button,
};

pub fn render_history_panel(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let revs = &app.develop.history_revisions;
    let snapshots = app
        .develop
        .history_refs
        .get("snapshots")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let versions = app
        .develop
        .history_refs
        .get("versions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let active_rev = app
        .develop
        .history_refs
        .get("headRevisionId")
        .and_then(Value::as_str)
        .unwrap_or("");
    let xmp_sync = app
        .workspace
        .metadata_sync_by_entry_id
        .get(&app.develop.entry_id);
    let has_xmp_conflict = xmp_sync
        .and_then(|s| s.get("status").and_then(Value::as_str))
        .is_some_and(|st| st == "conflict" || st == "diverged");

    div()
        .w(px(352.0))
        .h_full()
        .flex_shrink_0()
        .bg(Theme::panel())
        .border_l_1()
        .border_color(Theme::border_subtle())
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(14.0))
                .py(px(12.0))
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(Theme::text())
                        .child("History, Versions & Snapshots"),
                )
                .child(app.history_ref_input.clone())
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(
                            outline_button("hist-snap-create", "+ Snapshot")
                                .flex_1()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    mutate_history_ref(this, "create-snapshot", None, cx);
                                })),
                        )
                        .child(
                            outline_button("hist-ver-create", "+ Version")
                                .flex_1()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    mutate_history_ref(this, "create-version", None, cx);
                                })),
                        ),
                ),
        )
        .child(
            div()
                .id("hist-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                // XMP conflict banner when diverged
                .when(has_xmp_conflict, |el| {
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
                                    .child("XMP sidecar has diverged from catalog edits."),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .child(outline_button("xmp-keep-cat", "Keep catalog").on_click(
                                        cx.listener(|this, _, _, cx| {
                                            publish_xmp_for_active(this, cx);
                                        }),
                                    ))
                                    .child(outline_button("xmp-reread", "Re-read XMP").on_click(
                                        cx.listener(|this, _, _, cx| {
                                            reread_xmp_for_active(this, cx);
                                        }),
                                    )),
                            ),
                    )
                })
                // Named Versions
                .when(!versions.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(px(10.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(Theme::text_faint())
                            .child("VERSIONS"),
                    )
                    .children(versions.iter().enumerate().map(|(i, ver)| {
                        let id = ver["id"].as_str().unwrap_or("").to_owned();
                        let name = ver["name"].as_str().unwrap_or("Version").to_owned();
                        let rev_id = ver["revisionId"].as_str().unwrap_or("").to_owned();
                        let id_del = id.clone();
                        div()
                            .px(px(8.0))
                            .py(px(6.0))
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
                                    .text_size(px(12.0))
                                    .text_color(Theme::text())
                                    .truncate()
                                    .child(name),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(4.0))
                                    .child(
                                        outline_button(
                                            gpui::ElementId::Name(format!("ver-act-{i}").into()),
                                            "Activate",
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            load_history_revision(this, rev_id.clone(), cx);
                                        })),
                                    )
                                    .child(
                                        ghost_button(
                                            gpui::ElementId::Name(format!("ver-del-{i}").into()),
                                            "×",
                                            false,
                                        )
                                        .text_color(Theme::red_text())
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            mutate_history_ref(this, "delete-version", Some(id_del.clone()), cx);
                                        })),
                                    ),
                            )
                    }))
                    .child(divider_h())
                })
                // Named Snapshots
                .when(!snapshots.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(px(10.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(Theme::text_faint())
                            .child("SNAPSHOTS"),
                    )
                    .children(snapshots.iter().enumerate().map(|(i, sn)| {
                        let id = sn["id"].as_str().unwrap_or("").to_owned();
                        let name = sn["name"].as_str().unwrap_or("Snapshot").to_owned();
                        let rev_id = sn["revisionId"].as_str().unwrap_or("").to_owned();
                        let id_del = id.clone();
                        div()
                            .px(px(8.0))
                            .py(px(6.0))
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
                                    .text_size(px(12.0))
                                    .text_color(Theme::text())
                                    .truncate()
                                    .child(name),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(4.0))
                                    .child(
                                        outline_button(
                                            gpui::ElementId::Name(format!("sn-rec-{i}").into()),
                                            "Recall",
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            load_history_revision(this, rev_id.clone(), cx);
                                        })),
                                    )
                                    .child(
                                        ghost_button(
                                            gpui::ElementId::Name(format!("sn-del-{i}").into()),
                                            "×",
                                            false,
                                        )
                                        .text_color(Theme::red_text())
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            mutate_history_ref(this, "delete-snapshot", Some(id_del.clone()), cx);
                                        })),
                                    ),
                            )
                    }))
                    .child(divider_h())
                })
                // Timeline with head dot + timestamps
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_faint())
                        .child(format!("TIMELINE ({})", revs.len())),
                )
                .children(if revs.is_empty() {
                    vec![
                        div()
                            .text_size(px(12.0))
                            .text_color(Theme::text_faint())
                            .child("Edits committed in Develop appear here.")
                            .into_any_element(),
                    ]
                } else {
                    revs.iter()
                        .rev()
                        .take(100)
                        .enumerate()
                        .map(|(i, rev)| {
                            let rev_id = rev["revisionId"]
                                .as_str()
                                .or_else(|| rev["id"].as_str())
                                .unwrap_or("")
                                .to_owned();
                            let is_head = (!active_rev.is_empty() && rev_id == active_rev)
                                || (active_rev.is_empty() && i == 0);
                            let label = rev["label"].as_str().unwrap_or("Edit").to_owned();
                            let ts = rev["createdAt"]
                                .as_i64()
                                .and_then(|ms| chrono::DateTime::from_timestamp_millis(ms))
                                .map(|dt| dt.format("%H:%M:%S").to_string())
                                .unwrap_or_default();
                            div()
                                .id(gpui::ElementId::Name(format!("hist-rev-{i}").into()))
                                .px(px(8.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(if is_head {
                                    Theme::selection()
                                } else {
                                    Theme::panel_raised()
                                })
                                .hover(|s| s.bg(Theme::panel_hover()))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    load_history_revision(this, rev_id.clone(), cx);
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .w(px(6.0))
                                                .h(px(6.0))
                                                .rounded_full()
                                                .bg(if is_head {
                                                    Theme::accent()
                                                } else {
                                                    Theme::text_faint()
                                                })
                                                .flex_shrink_0(),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(if is_head {
                                                    Theme::text()
                                                } else {
                                                    Theme::text_muted()
                                                })
                                                .truncate()
                                                .child(label),
                                        ),
                                )
                                .when(!ts.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .text_size(px(10.0))
                                            .font_family(Theme::mono_font())
                                            .text_color(Theme::text_faint())
                                            .child(ts),
                                    )
                                })
                                .into_any_element()
                        })
                        .collect()
                }),
        )
}

fn mutate_history_ref(
    app: &mut DarkroomApp,
    action: &str,
    ref_id: Option<String>,
    cx: &mut Context<DarkroomApp>,
) {
    let (Some(cid), Some(sid)) = (app.catalog_id.clone(), app.session_id.clone()) else {
        return;
    };
    let custom_name = app.history_ref_input.read(cx).value().trim().to_owned();
    let name = if custom_name.is_empty() {
        format!(
            "{} {}",
            if action.contains("version") {
                "Version"
            } else {
                "Snapshot"
            },
            chrono::Local::now().format("%H:%M:%S")
        )
    } else {
        app.history_ref_input.update(cx, |i, cx| i.clear(cx));
        custom_name
    };
    let eid = app.develop.entry_id.clone();
    let b = app.backend.clone();
    let rt = app.tokio_rt.clone();
    let act = action.to_owned();
    cx.spawn(async move |this, cx| {
        let mut payload = json!({
            "catalogId": cid,
            "sessionId": sid,
            "entryId": eid,
            "action": act,
            "name": name,
        });
        if let Some(id) = ref_id {
            payload["id"] = json!(id);
        }
        let _ = rt
            .spawn(async move {
                b.invoke("darkroom:develop-history-ref-mutate", json!([payload]))
                    .await
            })
            .await;
        let _ = this.update(cx, |app, cx| {
            app.refresh_develop_side_data(cx);
        });
    })
    .detach();
}

fn load_history_revision(app: &mut DarkroomApp, revision_id: String, cx: &mut Context<DarkroomApp>) {
    let (Some(cid), Some(sid)) = (app.catalog_id.clone(), app.session_id.clone()) else {
        return;
    };
    let eid = app.develop.entry_id.clone();
    let b = app.backend.clone();
    let rt = app.tokio_rt.clone();
    cx.spawn(async move |this, cx| {
        let res = rt
            .spawn(async move {
                b.invoke(
                    "darkroom:develop-history-load",
                    json!([{
                        "catalogId": cid,
                        "sessionId": sid,
                        "entryId": eid,
                        "revisionId": revision_id,
                    }]),
                )
                .await
            })
            .await;
        if let Ok(Ok(val)) = res
            && let Some(doc_val) = val.get("document")
            && let Ok(parsed) = DevelopDocumentV3::from_json(doc_val)
        {
            let _ = this.update(cx, |app, cx| {
                app.update_develop_doc(true, |d| *d = parsed, cx);
            });
        }
    })
    .detach();
}

pub fn render_defaults_panel(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let rules = &app.develop.defaults_rules;
    let an = app.workspace.analysis_by_entry_id.get(&app.develop.entry_id);
    let cur_camera = an
        .and_then(|a| a.get("camera").and_then(Value::as_str))
        .unwrap_or("Unknown camera");
    let cur_iso = an
        .and_then(|a| a.get("iso").and_then(Value::as_u64))
        .map(|i| format!("ISO {i}"))
        .unwrap_or_else(|| "ISO —".into());

    div()
        .w(px(352.0))
        .h_full()
        .flex_shrink_0()
        .bg(Theme::panel())
        .border_l_1()
        .border_color(Theme::border_subtle())
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(14.0))
                .py(px(12.0))
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(Theme::text())
                        .child("Develop Defaults"),
                )
                .child(
                    outline_button("def-new-rule", "+ New rule").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.develop.defaults_editor_open = !this.develop.defaults_editor_open;
                            this.develop.defaults_edit_id = None;
                            this.defaults_name_input.update(cx, |i, cx| i.clear(cx));
                            cx.notify();
                        },
                    )),
                ),
        )
        .child(
            div()
                .id("defaults-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                // Current photo match preview card + Reset to default
                .child(
                    div()
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(Theme::panel_raised())
                        .border_1()
                        .border_color(Theme::border_subtle())
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(10.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(Theme::text_faint())
                                .child("CURRENT PHOTO MATCH"),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_family(Theme::mono_font())
                                .text_color(Theme::text_muted())
                                .child(format!("{cur_camera} · {cur_iso}")),
                        )
                        .child(
                            outline_button("def-reset-to-default", "Reset photo to default")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.update_develop_doc(
                                        true,
                                        |d| *d = DevelopDocumentV3::default(),
                                        cx,
                                    );
                                })),
                        ),
                )
                // Inline Rule Creator / Editor
                .when(app.develop.defaults_editor_open, |el| {
                    el.child(
                        div()
                            .p(px(10.0))
                            .rounded(px(8.0))
                            .bg(Theme::panel_raised())
                            .border_1()
                            .border_color(Theme::accent())
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(Theme::accent())
                                    .child("CREATE DEFAULT RULE"),
                            )
                            .child(app.defaults_name_input.clone())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_size(px(11.0))
                                    .text_color(Theme::text_muted())
                                    .child(format!("Priority: P{}", app.develop.defaults_edit_priority))
                                    .child(
                                        div()
                                            .flex()
                                            .gap(px(4.0))
                                            .child(ghost_button("def-p-dn", "−", false).on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.develop.defaults_edit_priority =
                                                        (this.develop.defaults_edit_priority - 5).max(0);
                                                    cx.notify();
                                                }),
                                            ))
                                            .child(ghost_button("def-p-up", "+", false).on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.develop.defaults_edit_priority += 5;
                                                    cx.notify();
                                                }),
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .justify_end()
                                    .gap(px(6.0))
                                    .child(outline_button("def-ed-cancel", "Cancel").on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.develop.defaults_editor_open = false;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(
                                        primary_button("def-ed-save", "Save rule").on_click(
                                            cx.listener(|this, _, _, cx| {
                                                let name = this
                                                    .defaults_name_input
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_owned();
                                                let name = if name.is_empty() {
                                                    format!("Rule {}", this.develop.defaults_rules.len() + 1)
                                                } else {
                                                    name
                                                };
                                                let prio = this.develop.defaults_edit_priority;
                                                let doc = this.develop.doc.to_json();
                                                let b = this.backend.clone();
                                                let rt = this.tokio_rt.clone();
                                                this.develop.defaults_editor_open = false;
                                                cx.spawn(async move |this, cx| {
                                                    let _ = rt
                                                        .spawn(async move {
                                                            b.invoke(
                                                                "darkroom:develop-defaults-create",
                                                                json!([{
                                                                    "name": name,
                                                                    "priority": prio,
                                                                    "enabled": true,
                                                                    "document": doc,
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
                            ),
                    )
                })
                // Rules list
                .children(if rules.is_empty() {
                    vec![
                        div()
                            .text_size(px(12.0))
                            .text_color(Theme::text_faint())
                            .child("No automatic camera/ISO default rules configured.")
                            .into_any_element(),
                    ]
                } else {
                    rules
                        .iter()
                        .enumerate()
                        .map(|(i, r)| {
                            let id = r["id"].as_str().unwrap_or("").to_owned();
                            let id_del = id.clone();
                            let name = r["name"].as_str().unwrap_or("Default Rule").to_owned();
                            let enabled = r["enabled"].as_bool().unwrap_or(true);
                            let prio = r["priority"].as_i64().unwrap_or(0);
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
                                                .font_family(Theme::mono_font())
                                                .text_color(Theme::text_faint())
                                                .child(format!(
                                                    "P{prio} · {}",
                                                    if enabled { "Enabled" } else { "Disabled" }
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(3.0))
                                        .child(
                                            ghost_button(
                                                gpui::ElementId::Name(format!("def-tog-{i}").into()),
                                                if enabled { "Disable" } else { "Enable" },
                                                enabled,
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let b = this.backend.clone();
                                                let rt = this.tokio_rt.clone();
                                                let rid = id.clone();
                                                cx.spawn(async move |this, cx| {
                                                    let _ = rt
                                                        .spawn(async move {
                                                            b.invoke(
                                                                "darkroom:develop-defaults-enabled",
                                                                json!([{ "id": rid, "enabled": !enabled }]),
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
                                                gpui::ElementId::Name(format!("def-del-{i}").into()),
                                                "×",
                                                false,
                                            )
                                            .text_color(Theme::red_text())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let b = this.backend.clone();
                                                let rt = this.tokio_rt.clone();
                                                let rid = id_del.clone();
                                                cx.spawn(async move |this, cx| {
                                                    let _ = rt
                                                        .spawn(async move {
                                                            b.invoke(
                                                                "darkroom:develop-defaults-delete",
                                                                json!([{ "id": rid }]),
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
                                        ),
                                )
                                .into_any_element()
                        })
                        .collect()
                }),
        )
}

fn publish_xmp_for_active(app: &mut DarkroomApp, cx: &mut Context<DarkroomApp>) {
    let (Some(cid), Some(sid)) = (app.catalog_id.clone(), app.session_id.clone()) else {
        return;
    };
    let eid = app.develop.entry_id.clone();
    let ov = app
        .workspace
        .metadata_overrides_by_entry_id
        .get(&eid)
        .cloned()
        .unwrap_or_else(|| json!({}));
    let b = app.backend.clone();
    let rt = app.tokio_rt.clone();
    app.develop.save_status = "Publishing XMP…".into();
    cx.notify();
    cx.spawn(async move |this, cx| {
        let res = rt
            .spawn(async move {
                b.invoke(
                    "darkroom:metadata-xmp-write",
                    json!([{ "catalogId": cid, "sessionId": sid, "entryId": eid, "metadata": ov }]),
                )
                .await
            })
            .await;
        let _ = this.update(cx, |app, cx| {
            app.develop.save_status = match res {
                Ok(Ok(_)) => "XMP published".into(),
                _ => "XMP publish failed".into(),
            };
            cx.notify();
        });
    })
    .detach();
}

fn reread_xmp_for_active(app: &mut DarkroomApp, cx: &mut Context<DarkroomApp>) {
    let (Some(cid), Some(sid)) = (app.catalog_id.clone(), app.session_id.clone()) else {
        return;
    };
    let eid = app.develop.entry_id.clone();
    let b = app.backend.clone();
    let rt = app.tokio_rt.clone();
    app.develop.save_status = "Re-reading XMP…".into();
    cx.notify();
    cx.spawn(async move |this, cx| {
        let _ = rt
            .spawn(async move {
                b.invoke(
                    "darkroom:metadata-xmp-read",
                    json!([{ "catalogId": cid, "sessionId": sid, "entryId": eid }]),
                )
                .await
            })
            .await;
        let _ = this.update(cx, |app, cx| {
            app.develop.save_status = "XMP refreshed".into();
            app.refresh_active_catalog(cx);
            cx.notify();
        });
    })
    .detach();
}

pub fn render_info_panel(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let entry = app.entry_by_id(&app.develop.entry_id);
    let an = app.workspace.analysis_by_entry_id.get(&app.develop.entry_id);
    let ov = app.workspace.metadata_overrides_by_entry_id.get(&app.develop.entry_id);
    let sync = app.workspace.metadata_sync_by_entry_id.get(&app.develop.entry_id);
    let sync_status = sync
        .and_then(|s| s.get("status").and_then(Value::as_str))
        .unwrap_or("catalog-only");

    let kv = |k: &str, v: String| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .text_size(px(11.5))
            .child(div().text_color(Theme::text_faint()).child(k.to_owned()))
            .child(
                div()
                    .font_family(Theme::mono_font())
                    .text_size(px(11.0))
                    .text_color(Theme::text_muted())
                    .truncate()
                    .child(v),
            )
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
        .child(
            div()
                .px(px(14.0))
                .py(px(12.0))
                .border_b_1()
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
                                .text_size(px(13.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(Theme::text())
                                .child("Info & Metadata"),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .font_family(Theme::mono_font())
                                .text_color(Theme::text_faint())
                                .child(format!("XMP: {sync_status}")),
                        ),
                )
                .child(
                    outline_button("info-edit-meta", "Edit…").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.metadata_batch.status = None;
                            this.metadata_batch.error = None;
                            this.metadata_batch_open = true;
                            cx.notify();
                        },
                    )),
                ),
        )
        .child(
            div()
                .id("info-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                // 1. File + Decoder Provenance
                .when_some(entry, |el, e| {
                    let dims = match (e.width, e.height) {
                        (Some(w), Some(h)) => format!("{w} × {h}"),
                        _ => app
                            .develop
                            .source
                            .as_ref()
                            .map(|s| format!("{} × {}", s.width, s.height))
                            .unwrap_or_else(|| "—".into()),
                    };
                    el.child(
                        div()
                            .text_size(px(10.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(Theme::text_faint())
                            .child("FILE"),
                    )
                    .child(kv("Name", e.name.clone()))
                    .child(kv("Path", e.relative_path.clone()))
                    .child(kv("Format", if e.is_raw() { "RAW (NEF)".into() } else { e.extension.to_uppercase() }))
                    .child(kv("Size", format_bytes(e.size)))
                    .child(kv("Dimensions", dims))
                    .child(kv("Health", e.health.clone()))
                    .child(kv(
                        "Fingerprint",
                        e.fingerprint_status
                            .clone()
                            .unwrap_or_else(|| "pending".into()),
                    ))
                })
                .child(divider_h())
                // 2. Capture (Full EXIF)
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_faint())
                        .child("CAPTURE"),
                )
                .child(kv(
                    "Camera",
                    an.and_then(|a| a.get("camera").and_then(Value::as_str))
                        .unwrap_or("—")
                        .to_owned(),
                ))
                .child(kv(
                    "Lens",
                    an.and_then(|a| a.get("lens").and_then(Value::as_str))
                        .unwrap_or("—")
                        .to_owned(),
                ))
                .child(kv(
                    "ISO",
                    an.and_then(|a| a.get("iso").and_then(Value::as_u64))
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "—".into()),
                ))
                .child(kv(
                    "Focal length",
                    an.and_then(|a| a.get("focalLength").and_then(Value::as_f64))
                        .map(|v| format!("{v:.0} mm"))
                        .unwrap_or_else(|| "—".into()),
                ))
                .child(kv(
                    "Aperture",
                    an.and_then(|a| a.get("aperture").and_then(Value::as_f64))
                        .map(|v| format!("f/{v:.1}"))
                        .unwrap_or_else(|| "—".into()),
                ))
                .child(kv(
                    "Shutter",
                    an.and_then(|a| a.get("shutterSpeed").and_then(Value::as_str))
                        .unwrap_or("—")
                        .to_owned(),
                ))
                .child(divider_h())
                // 3. Description
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_faint())
                        .child("DESCRIPTION"),
                )
                .child(kv(
                    "Title",
                    ov.and_then(|o| o.get("title").and_then(Value::as_str))
                        .or_else(|| an.and_then(|a| a.get("title").and_then(Value::as_str)))
                        .unwrap_or("—")
                        .to_owned(),
                ))
                .child(kv(
                    "Caption",
                    ov.and_then(|o| o.get("caption").and_then(Value::as_str))
                        .or_else(|| an.and_then(|a| a.get("caption").and_then(Value::as_str)))
                        .unwrap_or("—")
                        .to_owned(),
                ))
                .child(kv(
                    "Copyright",
                    ov.and_then(|o| o.get("copyright").and_then(Value::as_str))
                        .unwrap_or("—")
                        .to_owned(),
                ))
                .child(divider_h())
                // 4. Location
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_faint())
                        .child("LOCATION"),
                )
                .child(kv(
                    "Latitude",
                    ov.and_then(|o| o.get("latitude").and_then(Value::as_f64))
                        .or_else(|| an.and_then(|a| a.get("latitude").and_then(Value::as_f64)))
                        .map(|v| format!("{v:.5}"))
                        .unwrap_or_else(|| "—".into()),
                ))
                .child(kv(
                    "Longitude",
                    ov.and_then(|o| o.get("longitude").and_then(Value::as_f64))
                        .or_else(|| an.and_then(|a| a.get("longitude").and_then(Value::as_f64)))
                        .map(|v| format!("{v:.5}"))
                        .unwrap_or_else(|| "—".into()),
                ))
                .child(divider_h())
                // 5. Develop & XMP Sync actions
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_faint())
                        .child("DEVELOP & XMP SYNC"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(
                            outline_button("info-xmp-reread", "Re-read XMP")
                                .flex_1()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    reread_xmp_for_active(this, cx);
                                })),
                        )
                        .child(
                            outline_button("info-xmp-publish", "Publish to XMP")
                                .flex_1()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    publish_xmp_for_active(this, cx);
                                })),
                        ),
                )
                .child(divider_h())
                // 6. Diagnostics
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_faint())
                        .child("DIAGNOSTICS"),
                )
                .child(kv("Process", app.develop.doc.process.clone()))
                .child(kv(
                    "Renderer",
                    format!(
                        "{} ({:.1} ms)",
                        if app.develop.last_used_gpu {
                            "GPU wgpu"
                        } else {
                            "CPU fallback"
                        },
                        app.develop.last_render_ms
                    ),
                )),
        )
}

/// Right-aligned 620px slide-over Batch Develop drawer matching `BatchDevelopDrawer.tsx`.
pub fn render_batch_drawer(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let entity = cx.entity().clone();
    let entity_auto = cx.entity().clone();
    let sel_count = app.selected_entry_ids.len();
    let mode = app.develop.batch_mode.clone();

    // Exact Tauri/Rust v3 field group keys!
    let groups = [
        ("basic", "Basic"),
        ("mixer", "Color mixer"),
        ("effects", "Effects"),
        ("tone-curves", "Tone curves"),
        ("camera-profile", "Camera profile"),
        ("crop", "Crop"),
        ("manual-masks", "Manual masks"),
        ("ai-masks", "AI masks"),
    ];

    let run_label = match mode.as_str() {
        "previous" => "Apply Previous to active".into(),
        "batch" => format!("Run Batch on {sel_count} photo(s)"),
        _ => format!("Sync to {sel_count} photo(s)"),
    };

    div()
        .id("batch-drawer-backdrop")
        .absolute()
        .inset_0()
        .bg(Theme::backdrop_60())
        .flex()
        .justify_end()
        .on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
            e_close.update(cx, |this, cx| {
                this.batch_drawer_open = false;
                cx.notify();
            });
        })
        .child(
            div()
                .w(px(620.0))
                .h_full()
                .bg(Theme::panel_raised())
                .border_l_1()
                .border_color(Theme::border())
                .shadow_lg()
                .flex()
                .flex_col()
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                // Header
                .child(
                    div()
                        .px(px(20.0))
                        .py(px(16.0))
                        .border_b_1()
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
                                        .text_size(px(14.5))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(Theme::text())
                                        .child(format!("Batch Develop ({sel_count} selected)")),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(Theme::text_faint())
                                        .child("Sync settings, apply Previous, or run durable batch jobs."),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    outline_button("batch-refresh", "Refresh").on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.refresh_develop_batches(cx);
                                        },
                                    )),
                                )
                                .child(
                                    outline_button("batch-close", "Close").on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.batch_drawer_open = false;
                                            cx.notify();
                                        },
                                    )),
                                ),
                        ),
                )
                // Scrollable body
                .child(
                    div()
                        .id("batch-body-scroll")
                        .flex_1()
                        .overflow_y_scroll()
                        .p(px(20.0))
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        // Mode tabs: Previous / Sync / Batch Develop
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .children(
                                    [
                                        ("previous", "Previous"),
                                        ("sync", "Sync"),
                                        ("batch", "Batch Develop"),
                                    ]
                                    .into_iter()
                                    .map(|(m, lbl)| {
                                        let ms = m.to_owned();
                                        ghost_button(
                                            gpui::ElementId::Name(format!("bm-{m}").into()),
                                            lbl,
                                            mode == m,
                                        )
                                        .flex_1()
                                        .border_1()
                                        .border_color(if mode == m {
                                            Theme::accent()
                                        } else {
                                            Theme::border_subtle()
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.develop.batch_mode = ms.clone();
                                            cx.notify();
                                        }))
                                    }),
                                ),
                        )
                        // Auto Sync toggle
                        .child(checkbox_row(
                            "batch-auto-sync",
                            "Auto Sync (mirror edits across selected photos)",
                            app.develop.auto_sync,
                            move |checked, _, cx| {
                                entity_auto.update(cx, |this, cx| {
                                    this.develop.auto_sync = checked;
                                    cx.notify();
                                });
                            },
                        ))
                        // Field group checkboxes
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(8.0))
                                .children(groups.into_iter().map(|(key, lbl)| {
                                    let checked = app.develop.batch_groups.contains(key);
                                    let k = key.to_owned();
                                    let e = entity.clone();
                                    checkbox_row(
                                        gpui::ElementId::Name(format!("bg-{key}").into()),
                                        lbl,
                                        checked,
                                        move |next, _, cx| {
                                            e.update(cx, |this, cx| {
                                                if next {
                                                    this.develop.batch_groups.insert(k.clone());
                                                } else {
                                                    this.develop.batch_groups.remove(&k);
                                                }
                                                cx.notify();
                                            });
                                        },
                                    )
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(8.0))
                                .child(
                                    primary_button("batch-run-btn", run_label).on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            let (Some(cid), Some(sid)) =
                                                (this.catalog_id.clone(), this.session_id.clone())
                                            else {
                                                return;
                                            };
                                            let doc = this.develop.doc.to_json();
                                            let targets = if this.develop.batch_mode == "previous" {
                                                vec![this.develop.entry_id.clone()]
                                            } else {
                                                this.selected_entry_ids.clone()
                                            };
                                            let op = if this.develop.batch_mode == "previous" {
                                                "previous"
                                            } else {
                                                "sync"
                                            };
                                            let groups: Vec<String> =
                                                this.develop.batch_groups.iter().cloned().collect();
                                            let b = this.backend.clone();
                                            let rt = this.tokio_rt.clone();
                                            cx.spawn(async move |this, cx| {
                                                let _ = rt
                                                    .spawn(async move {
                                                        b.invoke(
                                                            "darkroom:develop-batch-start",
                                                            json!([{
                                                                "catalogId": cid,
                                                                "sessionId": sid,
                                                                "operation": op,
                                                                "sourceDocument": doc,
                                                                "targetEntryIds": targets,
                                                                "selectedGroups": groups,
                                                            }]),
                                                        )
                                                        .await
                                                    })
                                                    .await;
                                                let _ = this.update(cx, |app, cx| {
                                                    app.refresh_develop_batches(cx);
                                                    app.refresh_active_catalog(cx);
                                                });
                                            })
                                            .detach();
                                        }),
                                    ),
                                ),
                        )
                        .child(divider_h())
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(Theme::text_faint())
                                .child(format!(
                                    "RECENT BATCH JOBS ({})",
                                    app.develop.batch_jobs.len()
                                )),
                        )
                        .children(app.develop.batch_jobs.iter().take(10).enumerate().map(|(i, job)| {
                            let jid = job["batchId"].as_str().unwrap_or("").to_owned();
                            let state = job["state"].as_str().unwrap_or("done").to_owned();
                            let op = job["operation"].as_str().unwrap_or("batch").to_owned();
                            let completed = job["completedCount"].as_u64().unwrap_or(0);
                            let total = job["totalCount"].as_u64().unwrap_or(0);
                            let jid_cancel = jid.clone();
                            let jid_undo = jid.clone();
                            div()
                                .px(px(10.0))
                                .py(px(8.0))
                                .rounded(px(6.0))
                                .bg(Theme::panel())
                                .border_1()
                                .border_color(Theme::border_subtle())
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(Theme::text())
                                                .child(format!("{op} · {state}")),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.0))
                                                .font_family(Theme::mono_font())
                                                .text_color(Theme::text_faint())
                                                .child(format!("{completed}/{total} items")),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(4.0))
                                        .when(state == "running" || state == "queued", |el| {
                                            el.child(
                                                secondary_button(
                                                    gpui::ElementId::Name(format!("b-can-{i}").into()),
                                                    "Cancel",
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let (Some(cid), Some(sid)) =
                                                        (this.catalog_id.clone(), this.session_id.clone())
                                                    else {
                                                        return;
                                                    };
                                                    let b = this.backend.clone();
                                                    let rt = this.tokio_rt.clone();
                                                    let id = jid_cancel.clone();
                                                    cx.spawn(async move |this, cx| {
                                                        let _ = rt
                                                            .spawn(async move {
                                                                b.invoke(
                                                                    "darkroom:develop-batch-cancel",
                                                                    json!([{ "catalogId": cid, "sessionId": sid, "batchId": id }]),
                                                                )
                                                                .await
                                                            })
                                                            .await;
                                                        let _ = this.update(cx, |app, cx| {
                                                            app.refresh_develop_batches(cx);
                                                        });
                                                    })
                                                    .detach();
                                                })),
                                            )
                                        })
                                        .child(
                                            danger_button(
                                                gpui::ElementId::Name(format!("b-undo-{i}").into()),
                                                "Undo batch",
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let (Some(cid), Some(sid)) =
                                                    (this.catalog_id.clone(), this.session_id.clone())
                                                else {
                                                    return;
                                                };
                                                let b = this.backend.clone();
                                                let rt = this.tokio_rt.clone();
                                                let id = jid_undo.clone();
                                                cx.spawn(async move |this, cx| {
                                                    let _ = rt
                                                        .spawn(async move {
                                                            b.invoke(
                                                                "darkroom:develop-batch-undo",
                                                                json!([{ "catalogId": cid, "sessionId": sid, "batchId": id }]),
                                                            )
                                                            .await
                                                        })
                                                        .await;
                                                    let _ = this.update(cx, |app, cx| {
                                                        app.refresh_develop_batches(cx);
                                                        app.refresh_active_catalog(cx);
                                                    });
                                                })
                                                .detach();
                                            })),
                                        ),
                                )
                        })),
                ),
        )
}
