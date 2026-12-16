use gpui::{Context, Div, ImageSource, ObjectFit, Stateful, div, img, prelude::*, px};
use serde_json::json;

use crate::state::app_state::DarkroomApp;
use crate::ui::theme::Theme;
use crate::ui::widgets::{
    danger_button, format_bytes, outline_button, primary_button, secondary_button,
};

pub fn render_duplicate_workspace(
    app: &mut DarkroomApp,
    cx: &mut Context<DarkroomApp>,
) -> Stateful<Div> {
    let groups = app.duplicate_groups.clone();
    let total_reclaim: u64 = groups.iter().map(|g| g.reclaimable_bytes).sum();

    // Extract fingerprint coverage details
    let cov = app.fingerprint_coverage.as_ref();
    let total_assets = cov
        .and_then(|c| c.get("presentAssets").or_else(|| c.get("totalAssets")))
        .and_then(|v| v.as_u64())
        .unwrap_or(app.entries.len() as u64);
    let valid_fps = cov
        .and_then(|c| c.get("validFingerprints").or_else(|| c.get("fingerprintedAssets")))
        .and_then(|v| v.as_u64())
        .unwrap_or_else(|| {
            app.entries
                .iter()
                .filter(|e| e.fingerprint_status.as_deref() == Some("valid"))
                .count() as u64
        });
    let coverage_pct = if total_assets > 0 {
        ((valid_fps as f64 / total_assets as f64) * 100.0).clamp(0.0, 100.0)
    } else {
        100.0
    };
    let partial_coverage = total_assets > 0 && valid_fps < total_assets;

    // Warm 128px thumbnails for duplicate members
    for group in &groups {
        for mid in &group.member_ids {
            app.ensure_thumbnail(mid, 128, cx);
        }
    }

    let ledger = app.duplicate_action_ledger.clone();

    div()
        .id("duplicates-scroll")
        .size_full()
        .overflow_y_scroll()
        .p(px(20.0))
        .child(
            div()
                .w_full()
                .max_w(px(1024.0))
                .mx_auto()
                .flex()
                .flex_col()
                .gap(px(16.0))
                // Fingerprint Backfill status & coverage card
                .child(
                    div()
                        .p(px(16.0))
                        .rounded(px(10.0))
                        .bg(Theme::panel())
                        .border_1()
                        .border_color(Theme::border_subtle())
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(3.0))
                                        .child(
                                            div()
                                                .text_size(px(14.5))
                                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                                .text_color(Theme::text())
                                                .child(format!(
                                                    "Exact Duplicates — {} group(s) ({} reclaimable)",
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
                                    primary_button(
                                        "dup-build-fingerprints",
                                        "Build / refresh fingerprints",
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let (Some(cid), Some(sid)) =
                                            (this.catalog_id.clone(), this.session_id.clone())
                                        else {
                                            return;
                                        };
                                        let backend = this.backend.clone();
                                        let rt = this.tokio_rt.clone();
                                        this.import_status =
                                            Some("Building SHA-256 fingerprints…".into());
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
                        // Coverage progress bar
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .text_size(px(11.0))
                                        .child(
                                            div()
                                                .text_color(Theme::text_dim())
                                                .child("Fingerprint coverage"),
                                        )
                                        .child(
                                            div()
                                                .font_family(Theme::mono_font())
                                                .text_color(Theme::text_muted())
                                                .child(format!(
                                                    "{valid_fps}/{total_assets} ({coverage_pct:.0}%)"
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(5.0))
                                        .rounded_full()
                                        .bg(Theme::panel_raised())
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(gpui::relative((coverage_pct as f32) / 100.0))
                                                .bg(Theme::accent()),
                                        ),
                                ),
                        )
                        .when(partial_coverage, |el| {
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
                                        "{} asset(s) are not fingerprinted yet. Build fingerprints to detect all exact duplicates.",
                                        total_assets.saturating_sub(valid_fps)
                                    )),
                            )
                        }),
                )
                // Groups list
                .children(if groups.is_empty() {
                    vec![
                        div()
                            .p(px(36.0))
                            .rounded(px(10.0))
                            .bg(Theme::panel())
                            .border_1()
                            .border_color(Theme::border_subtle())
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
                            let gkey_trash = group.key.clone();
                            let members_stack = group.member_ids.clone();
                            let dup_archive = dup_ids.clone();
                            let dup_hide = dup_ids.clone();
                            let sha_short = group
                                .sha256
                                .chars()
                                .take(12)
                                .collect::<String>();

                            div()
                                .p(px(14.0))
                                .rounded(px(10.0))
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
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_size(px(12.5))
                                                        .font_weight(gpui::FontWeight::MEDIUM)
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
                                                        .text_size(px(10.0))
                                                        .font_family(Theme::mono_font())
                                                        .text_color(Theme::text_faint())
                                                        .child(format!("sha256:{sha_short}…")),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap(px(6.0))
                                                .child(
                                                    outline_button(
                                                        gpui::ElementId::Name(
                                                            format!("dup-stack-{gi}").into(),
                                                        ),
                                                        "Stack group",
                                                    )
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            let n = members_stack.len();
                                                            this.selected_entry_ids =
                                                                members_stack.clone();
                                                            this.stack_selected(cx);
                                                            this.duplicate_action_ledger.insert(
                                                                0,
                                                                format!("Stacked {n} duplicate members."),
                                                            );
                                                            cx.notify();
                                                        },
                                                    )),
                                                )
                                                .child(
                                                    outline_button(
                                                        gpui::ElementId::Name(
                                                            format!("dup-hide-{gi}").into(),
                                                        ),
                                                        "Hide from catalog",
                                                    )
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            let n = dup_hide.len();
                                                            this.hide_entries_from_catalog(
                                                                &dup_hide,
                                                                cx,
                                                            );
                                                            this.duplicate_action_ledger.insert(
                                                                0,
                                                                format!("Hid {n} duplicate(s) from catalog."),
                                                            );
                                                            cx.notify();
                                                        },
                                                    )),
                                                )
                                                .child(
                                                    secondary_button(
                                                        gpui::ElementId::Name(
                                                            format!("dup-arch-{gi}").into(),
                                                        ),
                                                        "Archive duplicates",
                                                    )
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            let n = dup_archive.len();
                                                            this.archive_entries(
                                                                dup_archive.clone(),
                                                                cx,
                                                            );
                                                            this.duplicate_action_ledger.insert(
                                                                0,
                                                                format!("Archived {n} duplicate(s)."),
                                                            );
                                                            cx.notify();
                                                        },
                                                    )),
                                                )
                                                .child(
                                                    danger_button(
                                                        gpui::ElementId::Name(
                                                            format!("dup-trash-{gi}").into(),
                                                        ),
                                                        "Verify & trash…",
                                                    )
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            this.duplicate_confirm_group_id =
                                                                Some(gkey_trash.clone());
                                                            cx.notify();
                                                        },
                                                    )),
                                                ),
                                        ),
                                )
                                // Member rows with 48x48 thumb + radio + mono path + metadata + KEEP/DUPLICATE
                                .children(group.member_ids.iter().map(|mid| {
                                    let is_keeper = *mid == keeper_id;
                                    let entry = app.entry_by_id(mid);
                                    let path = entry
                                        .map(|e| e.relative_path.clone())
                                        .unwrap_or_else(|| mid.clone());
                                    let meta = app.entry_metadata.get(mid);
                                    let rating = meta.map_or(0, |m| m.rating);
                                    let pick = meta.map_or("none", |m| m.pick.as_str());
                                    let album_cnt = app
                                        .workspace
                                        .collections
                                        .iter()
                                        .filter(|c| {
                                            c.kind == "album" && c.entry_ids.contains(mid)
                                        })
                                        .count();
                                    let mut meta_parts = Vec::new();
                                    if rating > 0 {
                                        meta_parts.push(format!("{rating}★"));
                                    }
                                    if pick != "none" {
                                        meta_parts.push(pick.to_uppercase());
                                    }
                                    if album_cnt > 0 {
                                        meta_parts.push(format!("{album_cnt} album(s)"));
                                    }
                                    let meta_line = if meta_parts.is_empty() {
                                        "No curation metadata".into()
                                    } else {
                                        meta_parts.join(" · ")
                                    };
                                    let thumb = app.thumbnail_for(mid, 128);
                                    let gk = gkey.clone();
                                    let m_click = mid.clone();

                                    div()
                                        .id(gpui::ElementId::Name(
                                            format!("dup-m-{gi}-{mid}").into(),
                                        ))
                                        .px(px(10.0))
                                        .py(px(8.0))
                                        .rounded(px(8.0))
                                        .bg(if is_keeper {
                                            Theme::selection()
                                        } else {
                                            Theme::panel_raised()
                                        })
                                        .border_1()
                                        .border_color(if is_keeper {
                                            Theme::accent()
                                        } else {
                                            Theme::border_subtle()
                                        })
                                        .flex()
                                        .items_center()
                                        .gap(px(12.0))
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.duplicate_keepers
                                                .insert(gk.clone(), m_click.clone());
                                            cx.notify();
                                        }))
                                        // Radio indicator
                                        .child(
                                            div()
                                                .w(px(15.0))
                                                .h(px(15.0))
                                                .rounded_full()
                                                .border_2()
                                                .border_color(if is_keeper {
                                                    Theme::accent()
                                                } else {
                                                    Theme::border()
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .flex_shrink_0()
                                                .when(is_keeper, |el| {
                                                    el.child(
                                                        div()
                                                            .w(px(7.0))
                                                            .h(px(7.0))
                                                            .rounded_full()
                                                            .bg(Theme::accent()),
                                                    )
                                                }),
                                        )
                                        // 48x48 thumbnail
                                        .child(
                                            div()
                                                .w(px(48.0))
                                                .h(px(48.0))
                                                .rounded(px(5.0))
                                                .bg(Theme::canvas())
                                                .overflow_hidden()
                                                .flex_shrink_0()
                                                .child(if let Some(ri) = thumb {
                                                    img(ImageSource::Render(ri))
                                                        .size_full()
                                                        .object_fit(ObjectFit::Cover)
                                                        .into_any_element()
                                                } else {
                                                    div().size_full().into_any_element()
                                                }),
                                        )
                                        // Path + metadata
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_size(px(12.0))
                                                        .font_family(Theme::mono_font())
                                                        .text_color(Theme::text())
                                                        .truncate()
                                                        .child(path),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .text_color(Theme::text_faint())
                                                        .child(meta_line),
                                                ),
                                        )
                                        // KEEP / DUPLICATE badge
                                        .child(
                                            div()
                                                .px(px(7.0))
                                                .py(px(2.0))
                                                .rounded(px(4.0))
                                                .bg(if is_keeper {
                                                    Theme::pick_bg()
                                                } else {
                                                    Theme::red_soft_bg()
                                                })
                                                .text_size(px(10.0))
                                                .font_family(Theme::mono_font())
                                                .text_color(if is_keeper {
                                                    Theme::pick_text()
                                                } else {
                                                    Theme::red_text()
                                                })
                                                .flex_shrink_0()
                                                .child(if is_keeper { "KEEP" } else { "DUPLICATE" }),
                                        )
                                }))
                                .into_any_element()
                        })
                        .collect()
                })
                // Action ledger
                .when(!ledger.is_empty(), |el| {
                    el.child(
                        div()
                            .p(px(14.0))
                            .rounded(px(10.0))
                            .bg(Theme::panel())
                            .border_1()
                            .border_color(Theme::border_subtle())
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_faint())
                                    .child("ACTION LEDGER"),
                            )
                            .children(ledger.into_iter().take(12).map(|item| {
                                div()
                                    .text_size(px(11.5))
                                    .font_family(Theme::mono_font())
                                    .text_color(Theme::text_muted())
                                    .child(format!("• {item}"))
                            })),
                    )
                }),
        )
}
