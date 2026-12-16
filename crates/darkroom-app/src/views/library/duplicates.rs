use gpui::{Context, Div, Stateful, div, prelude::*, px};
use serde_json::json;

use crate::state::app_state::DarkroomApp;
use crate::ui::theme::Theme;
use crate::ui::widgets::{danger_button, format_bytes, primary_button, secondary_button};

pub fn render_duplicate_workspace(
    app: &DarkroomApp,
    cx: &mut Context<DarkroomApp>,
) -> Stateful<Div> {
    let groups = &app.duplicate_groups;
    let total_reclaim: u64 = groups.iter().map(|g| g.reclaimable_bytes).sum();

    div()
        .id("duplicates-scroll")
        .size_full()
        .overflow_y_scroll()
        .p(px(20.0))
        .flex()
        .flex_col()
        .gap(px(16.0))
        .child(
            div()
                .p(px(16.0))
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
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(14.0))
                                .text_color(Theme::text())
                                .child(format!(
                                    "Exact Duplicates — {} groups ({} reclaimable)",
                                    groups.len(),
                                    format_bytes(total_reclaim)
                                )),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(Theme::text_muted())
                                .child("Grouped by matching byte size and verified SHA-256 content fingerprint."),
                        ),
                )
                .child(
                    primary_button("dup-build-fingerprints", "Build / refresh fingerprints")
                        .on_click(cx.listener(|this, _, _, cx| {
                            let (Some(cid), Some(sid)) =
                                (this.catalog_id.clone(), this.session_id.clone())
                            else {
                                return;
                            };
                            let backend = this.backend.clone();
                            let rt = this.tokio_rt.clone();
                            this.import_status = Some("Building SHA-256 fingerprints…".into());
                            cx.notify();
                            cx.spawn(async move |this, cx| {
                                let _ = rt
                                    .spawn(async move {
                                        backend
                                            .invoke(
                                                "darkroom:catalog-fingerprint-start",
                                                json!([{ "catalogId": cid, "sessionId": sid }]),
                                            )
                                            .await
                                    })
                                    .await;
                                let _ = this.update(cx, |app, cx| {
                                    app.import_status = None;
                                    app.refresh_active_catalog(cx);
                                    cx.notify();
                                });
                            })
                            .detach();
                        })),
                ),
        )
        .children(if groups.is_empty() {
            vec![
                div()
                    .p(px(32.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(Theme::text_dim())
                    .child("No byte-identical duplicate photos found in this catalog.")
                    .into_any_element(),
            ]
        } else {
            groups
                .iter()
                .enumerate()
                .map(|(gi, group)| {
                    let keeper_id = app
                        .duplicate_keepers
                        .get(&group.key)
                        .cloned()
                        .unwrap_or_else(|| group.default_keeper_id.clone());
                    let dup_ids: Vec<String> = group
                        .member_ids
                        .iter()
                        .filter(|id| **id != keeper_id)
                        .cloned()
                        .collect();
                    let gkey = group.key.clone();
                    let members_stack = group.member_ids.clone();
                    let dup_archive = dup_ids.clone();
                    let dup_trash = dup_ids.clone();
                    let keeper_for_trash = keeper_id.clone();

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
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(Theme::text())
                                        .child(format!(
                                            "{} copies · {} each · {} reclaimable",
                                            group.member_ids.len(),
                                            format_bytes(group.size),
                                            format_bytes(group.reclaimable_bytes)
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.0))
                                        .child(
                                            secondary_button(
                                                gpui::ElementId::Name(format!("dup-stack-{gi}").into()),
                                                "Stack group",
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.selected_entry_ids = members_stack.clone();
                                                this.stack_selected(cx);
                                            })),
                                        )
                                        .child(
                                            secondary_button(
                                                gpui::ElementId::Name(format!("dup-arch-{gi}").into()),
                                                "Archive duplicates",
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.archive_entries(dup_archive.clone(), cx);
                                            })),
                                        )
                                        .child(
                                            danger_button(
                                                gpui::ElementId::Name(format!("dup-trash-{gi}").into()),
                                                "Verify & trash duplicates",
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let (Some(cid), Some(sid)) = (
                                                    this.catalog_id.clone(),
                                                    this.session_id.clone(),
                                                ) else {
                                                    return;
                                                };
                                                let backend = this.backend.clone();
                                                let rt = this.tokio_rt.clone();
                                                let k = keeper_for_trash.clone();
                                                let t = dup_trash.clone();
                                                cx.spawn(async move |this, cx| {
                                                    let res = rt
                                                        .spawn(async move {
                                                            backend
                                                                .invoke(
                                                                    "darkroom:catalog-trash-exact-duplicates",
                                                                    json!([{
                                                                        "catalogId": cid,
                                                                        "sessionId": sid,
                                                                        "keeperId": k,
                                                                        "targetIds": t,
                                                                    }]),
                                                                )
                                                                .await
                                                        })
                                                        .await;
                                                    let _ = this.update(cx, |app, cx| {
                                                        if let Ok(Err(e)) = res {
                                                            app.import_error = Some(e);
                                                        } else {
                                                            app.refresh_active_catalog(cx);
                                                        }
                                                        cx.notify();
                                                    });
                                                })
                                                .detach();
                                            })),
                                        ),
                                ),
                        )
                        .children(group.member_ids.iter().map(|mid| {
                            let is_keeper = *mid == keeper_id;
                            let entry = app.entry_by_id(mid);
                            let path = entry
                                .map(|e| e.relative_path.clone())
                                .unwrap_or_else(|| mid.clone());
                            let gk = gkey.clone();
                            let m_click = mid.clone();
                            div()
                                .id(gpui::ElementId::Name(format!("dup-m-{gi}-{mid}").into()))
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(if is_keeper {
                                    Theme::selection()
                                } else {
                                    Theme::panel_raised()
                                })
                                .flex()
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.duplicate_keepers.insert(gk.clone(), m_click.clone());
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(Theme::text())
                                        .child(path),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(if is_keeper {
                                            Theme::pick_text()
                                        } else {
                                            Theme::danger()
                                        })
                                        .child(if is_keeper { "KEEP" } else { "DUPLICATE" }),
                                )
                        }))
                        .into_any_element()
                })
                .collect()
        })
}
