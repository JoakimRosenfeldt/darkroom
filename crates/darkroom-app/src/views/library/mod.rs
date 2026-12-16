pub mod curation_bar;
pub mod dialogs;
pub mod duplicates;
pub mod grid;
pub mod side_panel;
pub mod toolbar;

use darkroom_engine::library_query::CatalogView;
use gpui::{Context, Div, Window, div, prelude::*, px};

use crate::state::app_state::DarkroomApp;
use crate::ui::theme::Theme;
use crate::ui::widgets::{primary_button, secondary_button};

pub fn render_library_view(
    app: &mut DarkroomApp,
    window: &mut Window,
    cx: &mut Context<DarkroomApp>,
) -> Div {
    let has_entries = !app.entries.is_empty();
    let is_archive = app.catalog_view == CatalogView::Archive;
    let is_duplicates = app.catalog_view == CatalogView::Duplicates;
    let is_importing = app.import_state == "importing" || app.import_state == "restoring";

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
                        .text_color(Theme::danger())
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
                .when_some(app.import_status.clone(), |el, st| {
                    el.child(
                        div()
                            .px(px(14.0))
                            .py(px(6.0))
                            .bg(Theme::panel())
                            .border_b_1()
                            .border_color(Theme::border_subtle())
                            .text_size(px(12.0))
                            .text_color(Theme::text_muted())
                            .child(st),
                    )
                })
                .when_some(app.import_error.clone(), |el, err| {
                    el.child(
                        div()
                            .px(px(14.0))
                            .py(px(6.0))
                            .bg(Theme::reject_bg())
                            .border_b_1()
                            .border_color(Theme::border_subtle())
                            .text_size(px(12.0))
                            .text_color(Theme::danger())
                            .child(err),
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
                .when(!is_archive, |el| {
                    el.child(curation_bar::render_curation_bar(app, cx))
                }),
        )
}
