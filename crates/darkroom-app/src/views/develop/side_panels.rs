use darkroom_engine::v3::DevelopDocumentV3;
use gpui::{Context, Div, IntoElement, div, prelude::*, px};
use serde_json::{Value, json};

use crate::state::app_state::DarkroomApp;
use crate::ui::theme::Theme;
use crate::ui::widgets::{
    checkbox_row, danger_button, divider_h, format_bytes, ghost_button, modal_backdrop,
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
                .child(div().text_size(px(13.0)).text_color(Theme::text()).child("History & Snapshots"))
                .child(
                    secondary_button("hist-snap-create", "+ Snapshot").on_click(cx.listener(
                        |this, _, _, cx| {
                            let (Some(cid), Some(sid)) =
                                (this.catalog_id.clone(), this.session_id.clone())
                            else {
                                return;
                            };
                            let eid = this.develop.entry_id.clone();
                            let b = this.backend.clone();
                            let rt = this.tokio_rt.clone();
                            cx.spawn(async move |this, cx| {
                                let _ = rt
                                    .spawn(async move {
                                        b.invoke(
                                            "darkroom:develop-history-ref-mutate",
                                            json!([{
                                                "catalogId": cid,
                                                "sessionId": sid,
                                                "entryId": eid,
                                                "action": "create-snapshot",
                                                "name": format!("Snapshot {}", chrono::Local::now().format("%H:%M:%S")),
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
        .child(
            div()
                .id("hist-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .when(!snapshots.is_empty(), |el| {
                    el.child(div().text_size(px(10.5)).text_color(Theme::text_faint()).child("SNAPSHOTS"))
                        .children(snapshots.iter().enumerate().map(|(i, sn)| {
                            let name = sn["name"].as_str().unwrap_or("Snapshot").to_owned();
                            let rev_id = sn["revisionId"].as_str().unwrap_or("").to_owned();
                            div()
                                .px(px(8.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(Theme::panel_raised())
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_size(px(12.0)).text_color(Theme::text()).child(name))
                                .child(
                                    secondary_button(
                                        gpui::ElementId::Name(format!("sn-rec-{i}").into()),
                                        "Recall",
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        load_history_revision(this, rev_id.clone(), cx);
                                    })),
                                )
                        }))
                        .child(divider_h())
                })
                .child(div().text_size(px(10.5)).text_color(Theme::text_faint()).child(format!("TIMELINE ({})", revs.len())))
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
                            let label = rev["label"].as_str().unwrap_or("Edit").to_owned();
                            div()
                                .id(gpui::ElementId::Name(format!("hist-rev-{i}").into()))
                                .px(px(8.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(Theme::panel_raised())
                                .hover(|s| s.bg(Theme::panel_hover()))
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .text_color(Theme::text_muted())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    load_history_revision(this, rev_id.clone(), cx);
                                }))
                                .child(label)
                                .into_any_element()
                        })
                        .collect()
                }),
        )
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
                .text_size(px(13.0))
                .text_color(Theme::text())
                .child("Develop Defaults"),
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
                .gap(px(8.0))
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
                            let name = r["name"].as_str().unwrap_or("Default Rule").to_owned();
                            let enabled = r["enabled"].as_bool().unwrap_or(true);
                            let prio = r["priority"].as_i64().unwrap_or(0);
                            div()
                                .p(px(8.0))
                                .rounded(px(6.0))
                                .bg(Theme::panel_raised())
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
                                                .child(format!("P{prio} · {}", if enabled { "Enabled" } else { "Disabled" })),
                                        ),
                                )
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
                                .into_any_element()
                        })
                        .collect()
                }),
        )
}

pub fn render_info_panel(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let entry = app.entry_by_id(&app.develop.entry_id);
    let an = app.workspace.analysis_by_entry_id.get(&app.develop.entry_id);
    let ov = app.workspace.metadata_overrides_by_entry_id.get(&app.develop.entry_id);

    let kv = |k: &str, v: String| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .text_size(px(11.5))
            .child(div().text_color(Theme::text_faint()).child(k.to_owned()))
            .child(div().text_color(Theme::text_muted()).truncate().child(v))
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
                .child(div().text_size(px(13.0)).text_color(Theme::text()).child("Info & Metadata"))
                .child(
                    secondary_button("info-edit-meta", "Edit…").on_click(cx.listener(
                        |this, _, _, cx| {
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
                    el.child(div().text_size(px(10.5)).text_color(Theme::text_faint()).child("FILE"))
                        .child(kv("Name", e.name.clone()))
                        .child(kv("Path", e.relative_path.clone()))
                        .child(kv("Format", if e.is_raw() { "RAW (NEF)".into() } else { e.extension.to_uppercase() }))
                        .child(kv("Size", format_bytes(e.size)))
                        .child(kv("Dimensions", dims))
                })
                .child(divider_h())
                .child(div().text_size(px(10.5)).text_color(Theme::text_faint()).child("CAPTURE"))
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
                .child(divider_h())
                .child(div().text_size(px(10.5)).text_color(Theme::text_faint()).child("DESCRIPTION"))
                .child(kv(
                    "Title",
                    ov.and_then(|o| o.get("title").and_then(Value::as_str))
                        .unwrap_or("—")
                        .to_owned(),
                ))
                .child(kv(
                    "Caption",
                    ov.and_then(|o| o.get("caption").and_then(Value::as_str))
                        .unwrap_or("—")
                        .to_owned(),
                ))
                .child(kv(
                    "Copyright",
                    ov.and_then(|o| o.get("copyright").and_then(Value::as_str))
                        .unwrap_or("—")
                        .to_owned(),
                )),
        )
}

pub fn render_batch_drawer(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let entity = cx.entity().clone();
    let sel_count = app.selected_entry_ids.len();
    let mode = app.develop.batch_mode.clone();

    let groups = [
        ("basic", "Basic"),
        ("mixer", "Color mixer"),
        ("effects", "Effects"),
        ("curve", "Tone curves"),
        ("profile", "Camera profile"),
        ("crop", "Crop"),
        ("masks", "Manual masks"),
        ("aiMasks", "AI masks"),
    ];

    let content = div()
        .p(px(20.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(Theme::text())
                        .child(format!("Batch Develop ({sel_count} selected)")),
                )
                .child(
                    secondary_button("batch-close", "Close").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.batch_drawer_open = false;
                            cx.notify();
                        },
                    )),
                ),
        )
        .child(
            div()
                .flex()
                .gap(px(6.0))
                .children([
                    ("previous", "Previous"),
                    ("sync", "Sync"),
                    ("batch", "Batch Develop"),
                ].into_iter().map(|(m, lbl)| {
                    let ms = m.to_owned();
                    ghost_button(
                        gpui::ElementId::Name(format!("bm-{m}").into()),
                        lbl,
                        mode == m,
                    )
                    .flex_1()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.develop.batch_mode = ms.clone();
                        cx.notify();
                    }))
                })),
        )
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
                    primary_button("batch-run-btn", format!("Sync to {sel_count} photo(s)"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let (Some(cid), Some(sid)) =
                                (this.catalog_id.clone(), this.session_id.clone())
                            else {
                                return;
                            };
                            let doc = this.develop.doc.to_json();
                            let targets = this.selected_entry_ids.clone();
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
                                                "operation": "sync",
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
                        })),
                ),
        )
        .child(divider_h())
        .child(
            div()
                .text_size(px(11.0))
                .text_color(Theme::text_dim())
                .child(format!("RECENT BATCH JOBS ({})", app.develop.batch_jobs.len())),
        )
        .children(app.develop.batch_jobs.iter().take(6).enumerate().map(|(i, job)| {
            let jid = job["batchId"].as_str().unwrap_or("").to_owned();
            let state = job["state"].as_str().unwrap_or("done").to_owned();
            let op = job["operation"].as_str().unwrap_or("batch").to_owned();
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
                        .text_size(px(11.5))
                        .text_color(Theme::text_muted())
                        .child(format!("{op} · {state}")),
                )
                .child(
                    danger_button(gpui::ElementId::Name(format!("b-undo-{i}").into()), "Undo batch")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let (Some(cid), Some(sid)) =
                                (this.catalog_id.clone(), this.session_id.clone())
                            else {
                                return;
                            };
                            let b = this.backend.clone();
                            let rt = this.tokio_rt.clone();
                            let id = jid.clone();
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
                )
        }));

    modal_backdrop(
        "batch-drawer-backdrop",
        620.0,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.batch_drawer_open = false;
                cx.notify();
            });
        },
        content,
    )
}
