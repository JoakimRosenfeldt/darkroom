pub mod curation_bar;
pub mod dialogs;
pub mod duplicates;
pub mod grid;
pub mod side_panel;
pub mod toolbar;

use darkroom_engine::library_query::CatalogView;
use gpui::{Context, Div, Window, div, prelude::*, px};
use serde_json::json;

use crate::state::app_state::DarkroomApp;
use crate::ui::theme::Theme;
use crate::ui::widgets::{ghost_button, outline_button, primary_button, secondary_button};

pub fn render_library_view(
    app: &mut DarkroomApp,
    window: &mut Window,
    cx: &mut Context<DarkroomApp>,
) -> Div {
    let has_entries = !app.entries.is_empty();
    let is_archive = app.catalog_view == CatalogView::Archive;
    let is_duplicates = app.catalog_view == CatalogView::Duplicates;
    let is_importing = app.import_state == "importing" || app.import_state == "restoring";
    let unresolved_count = app.unresolved_entries.len();

    let meta_banner = app.metadata_analysis.as_ref().and_then(|ma| {
        let running = ma.get("running").and_then(|v| v.as_bool()).unwrap_or(false)
            || ma
                .get("state")
                .and_then(|v| v.as_str())
                .is_some_and(|s| s == "running" || s == "queued");
        if !running {
            return None;
        }
        let completed = ma
            .get("completed")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let total = ma.get("total").and_then(|v| v.as_u64()).unwrap_or(0);
        let op_id = ma
            .get("operationId")
            .and_then(|v| v.as_str())
            .map(str::to_owned);
        Some((completed, total, op_id))
    });

    let main_content = if has_entries {
        if is_duplicates {
            duplicates::render_duplicate_workspace(app, cx).into_any_element()
        } else if app.query_result.visible_entry_ids.is_empty() {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(Theme::text_muted())
                        .child("No photos match this view."),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(Theme::text_faint())
                        .child(if !app.view_settings.text_query.is_empty() {
                            format!(
                                "Nothing matched “{}”. Clear search or adjust filters.",
                                app.view_settings.text_query
                            )
                        } else {
                            "Adjust the active filters or choose another collection.".into()
                        }),
                )
                .when(
                    app.view_settings.curation_filter != "all"
                        || app.view_settings.format_filter != "all"
                        || !app.view_settings.text_query.is_empty(),
                    |el| {
                        el.child(
                            div().mt(px(4.0)).child(
                                outline_button("empty-reset-filters", "Clear filters").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.view_settings.curation_filter = "all".into();
                                        this.view_settings.format_filter = "all".into();
                                        this.search_input.update(cx, |i, cx| i.clear(cx));
                                        this.view_settings.text_query.clear();
                                        this.persist_view_settings();
                                        cx.notify();
                                    }),
                                ),
                            ),
                        )
                    },
                )
                .into_any_element()
        } else {
            grid::render_photo_grid(app, window, cx).into_any_element()
        }
    } else if is_importing {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .child(
                div()
                    .text_size(px(14.0))
                    .text_color(Theme::text_muted())
                    .child("Reading catalog…"),
            )
            .when_some(app.import_status.clone(), |el, st| {
                el.child(div().text_size(px(12.0)).text_color(Theme::text_dim()).child(st))
            })
            .into_any_element()
    } else {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.0))
            .child(
                div()
                    .text_size(px(15.0))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(Theme::text())
                    .child("Open a catalog to begin"),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(Theme::text_muted())
                    .child("Link local photo folders. Originals stay untouched on your machine."),
            )
            .child(
                div()
                    .flex()
                    .gap(px(10.0))
                    .mt(px(4.0))
                    .child(
                        primary_button("empty-open-folder", "Import photo folder…").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.create_or_add_folder_dialog(cx);
                            }),
                        ),
                    )
                    .child(
                        secondary_button("empty-open-demo", "Open bundled demo photos").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.open_demo_folder(cx);
                            }),
                        ),
                    )
                    .child(
                        secondary_button("empty-manage-catalogs", "Manage catalogs…").on_click(
                            cx.listener(|this, _, _, cx| {
                                this.open_catalog_manager(cx);
                            }),
                        ),
                    ),
            )
            .when_some(app.import_error.clone(), |el, err| {
                el.child(
                    div()
                        .text_size(px(12.0))
                        .text_color(Theme::red_text())
                        .child(err),
                )
            })
            .into_any_element()
    };

    div()
        .size_full()
        .flex()
        .overflow_hidden()
        .child(side_panel::render_side_panel(app, cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(toolbar::render_library_toolbar(app, cx))
                // Metadata analysis progress banner
                .when_some(meta_banner, |el, (completed, total, op_id)| {
                    let pct = if total > 0 {
                        ((completed as f32 / total as f32) * 100.0).clamp(0.0, 100.0)
                    } else {
                        0.0
                    };
                    el.child(
                        div()
                            .px(px(16.0))
                            .py(px(7.0))
                            .bg(Theme::panel())
                            .border_b_1()
                            .border_color(Theme::border_subtle())
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(Theme::text_muted())
                                            .child(format!(
                                                "Indexing metadata… {completed}/{total}"
                                            )),
                                    )
                                    .child(
                                        div()
                                            .w(px(120.0))
                                            .h(px(4.0))
                                            .rounded_full()
                                            .bg(Theme::panel_raised())
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .h_full()
                                                    .w(px(120.0 * pct / 100.0))
                                                    .bg(Theme::accent()),
                                            ),
                                    ),
                            )
                            .when_some(op_id, |el, oid| {
                                el.child(
                                    ghost_button("meta-analysis-cancel", "Cancel", false).on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            let (Some(cid), Some(sid)) = (
                                                this.catalog_id.clone(),
                                                this.session_id.clone(),
                                            ) else {
                                                return;
                                            };
                                            let backend = this.backend.clone();
                                            let rt = this.tokio_rt.clone();
                                            let op = oid.clone();
                                            this.metadata_analysis = None;
                                            cx.notify();
                                            cx.spawn(async move |_, _| {
                                                let _ = rt
                                                    .spawn(async move {
                                                        backend
                                                            .invoke(
                                                                "darkroom:catalog-cancel-operation",
                                                                json!([{
                                                                    "catalogId": cid,
                                                                    "sessionId": sid,
                                                                    "operationId": op,
                                                                }]),
                                                            )
                                                            .await
                                                    })
                                                    .await;
                                            })
                                            .detach();
                                        }),
                                    ),
                                )
                            }),
                    )
                })
                // Unresolved folder access banner
                .when(unresolved_count > 0 && has_entries, |el| {
                    el.child(
                        div()
                            .px(px(16.0))
                            .py(px(7.0))
                            .bg(Theme::amber_bg())
                            .border_b_1()
                            .border_color(Theme::amber_border())
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(Theme::amber_text())
                                    .child(format!(
                                        "{unresolved_count} catalog asset(s) could not be located on disk."
                                    )),
                            )
                            .child(
                                outline_button("banner-relink", "Relink files…").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.open_catalog_manager(cx);
                                    }),
                                ),
                            ),
                    )
                })
                .when_some(app.import_status.clone(), |el, st| {
                    el.child(
                        div()
                            .px(px(16.0))
                            .py(px(6.0))
                            .bg(Theme::panel())
                            .border_b_1()
                            .border_color(Theme::border_subtle())
                            .text_size(px(11.5))
                            .text_color(Theme::text_muted())
                            .child(st),
                    )
                })
                .when_some(app.import_error.clone(), |el, err| {
                    el.child(
                        div()
                            .px(px(16.0))
                            .py(px(6.0))
                            .bg(Theme::red_soft_bg())
                            .border_b_1()
                            .border_color(Theme::red_border())
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(Theme::red_text())
                                    .child(err),
                            )
                            .child(
                                ghost_button("dismiss-import-err", "×", false).on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.import_error = None;
                                        cx.notify();
                                    }),
                                ),
                            ),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .bg(Theme::bg())
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .child(main_content),
                )
                .when(!is_archive && !is_duplicates, |el| {
                    el.child(curation_bar::render_curation_bar(app, cx))
                }),
        )
}
