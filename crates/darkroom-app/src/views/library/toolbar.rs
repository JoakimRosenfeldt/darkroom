use gpui::{Context, Div, div, prelude::*, px};

use crate::state::app_state::{ComparePane, DarkroomApp};
use crate::ui::theme::{COLOR_LABELS, Theme};
use crate::ui::widgets::{divider_v, ghost_button, primary_button, secondary_button};

pub fn render_library_toolbar(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let vs = &app.view_settings;
    let photo_count = app.query_result.photo_count;
    let can_compare = app.selected_entry_ids.len() == 2;
    let sel_count = app.selected_entry_ids.len();
    let has_active_filter = vs.curation_filter != "all" || vs.format_filter != "all";

    let sort_label = match vs.sort.as_str() {
        "name" => "Name",
        "rating" => "Rating",
        "pick" => "Pick",
        _ => "Date",
    };
    let dir_arrow = if vs.sort_direction == "ascending" {
        "↑"
    } else {
        "↓"
    };

    div()
        .h(px(56.0))
        .w_full()
        .flex_shrink_0()
        .bg(Theme::toolbar())
        .border_b_1()
        .border_color(Theme::border_subtle())
        .px(px(14.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .relative()
        // Photo count
        .child(
            div()
                .text_size(px(12.0))
                .text_color(Theme::text_muted())
                .flex_shrink_0()
                .child(format!("{photo_count} photos")),
        )
        // Search input
        .child(
            div()
                .w(px(240.0))
                .min_w(px(140.0))
                .child(app.search_input.clone()),
        )
        .when(!vs.text_query.is_empty(), |el| {
            el.child(
                ghost_button("toolbar-clear-search", "×", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.search_input.update(cx, |inp, cx| inp.clear(cx));
                    },
                )),
            )
        })
        // Sort popover trigger
        .child(
            secondary_button("toolbar-sort", format!("Sort: {sort_label} {dir_arrow}")).on_click(
                cx.listener(|this, _, _, cx| {
                    this.sort_popover_open = !this.sort_popover_open;
                    this.filter_popover_open = false;
                    cx.notify();
                }),
            ),
        )
        // Filter popover trigger
        .child(
            ghost_button(
                "toolbar-filter",
                if has_active_filter {
                    "Filter ●".to_owned()
                } else {
                    "Filter".to_owned()
                },
                has_active_filter || app.filter_popover_open,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.filter_popover_open = !this.filter_popover_open;
                this.sort_popover_open = false;
                cx.notify();
            })),
        )
        .when(has_active_filter, |el| {
            el.child(
                ghost_button("toolbar-clear-filter", "Clear", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.view_settings.curation_filter = "all".into();
                        this.view_settings.format_filter = "all".into();
                        this.persist_view_settings();
                        cx.notify();
                    },
                )),
            )
        })
        .child(div().flex_1())
        // View mode toggle: Rows / Sheet
        .child(
            div()
                .flex()
                .rounded(px(6.0))
                .bg(Theme::panel_raised())
                .border_1()
                .border_color(Theme::border_subtle())
                .p(px(2.0))
                .gap(px(2.0))
                .child(
                    ghost_button("mode-rows", "Rows", vs.view_mode == "dynamic").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.view_settings.view_mode = "dynamic".into();
                            this.persist_view_settings();
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    ghost_button("mode-sheet", "Sheet", vs.view_mode == "grid").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.view_settings.view_mode = "grid".into();
                            this.persist_view_settings();
                            cx.notify();
                        }),
                    ),
                ),
        )
        // Thumbnail size controls
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(
                    ghost_button("thumb-smaller", "−", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.view_settings.thumb_size =
                                this.view_settings.thumb_size.saturating_sub(20).max(120);
                            this.persist_view_settings();
                            cx.notify();
                        },
                    )),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(Theme::text_dim())
                        .child(format!("{}px", vs.thumb_size)),
                )
                .child(
                    ghost_button("thumb-larger", "+", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.view_settings.thumb_size =
                                (this.view_settings.thumb_size + 20).min(320);
                            this.persist_view_settings();
                            cx.notify();
                        },
                    )),
                ),
        )
        .child(divider_v())
        // Compare button
        .child(
            secondary_button("toolbar-compare", "Compare")
                .when(!can_compare, |el| el.opacity(0.45))
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.selected_entry_ids.len() == 2 {
                        let cand = this.selected_entry_ids[0].clone();
                        let sel = this.selected_entry_ids[1].clone();
                        let order = this.query_result.viewer_entry_ids.clone();
                        this.open_compare(sel, cand, order, ComparePane::Candidate, cx);
                    }
                })),
        )
        // Export button
        .child(
            primary_button(
                "toolbar-export",
                if sel_count > 0 {
                    format!("Export ({sel_count})")
                } else {
                    "Export".into()
                },
            )
            .when(sel_count == 0, |el| el.opacity(0.45))
            .on_click(cx.listener(|this, _, _, cx| {
                let ids = this.selected_entry_ids.clone();
                if !ids.is_empty() {
                    this.open_export_dialog(ids, cx);
                }
            })),
        )
        // Sort popover dropdown
        .when(app.sort_popover_open, |el| {
            el.child(render_sort_popover(app, cx))
        })
        // Filter popover dropdown
        .when(app.filter_popover_open, |el| {
            el.child(render_filter_popover(app, cx))
        })
}

fn render_sort_popover(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let vs = &app.view_settings;
    div()
        .absolute()
        .top(px(52.0))
        .left(px(310.0))
        .w(px(210.0))
        .rounded(px(8.0))
        .bg(Theme::panel_raised())
        .border_1()
        .border_color(Theme::border())
        .shadow_lg()
        .p(px(8.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .px(px(6.0))
                .py(px(2.0))
                .text_size(px(10.5))
                .text_color(Theme::text_faint())
                .child("SORT BY"),
        )
        .children([
            ("name", "File name"),
            ("date", "Capture date"),
            ("rating", "Rating"),
            ("pick", "Pick status"),
        ].into_iter().map(|(key, label)| {
            let k = key.to_owned();
            ghost_button(
                gpui::ElementId::Name(format!("sort-opt-{key}").into()),
                label,
                vs.sort == key,
            )
            .justify_start()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.view_settings.sort = k.clone();
                this.sort_popover_open = false;
                this.persist_view_settings();
                cx.notify();
            }))
        }))
        .child(div().h(px(1.0)).bg(Theme::border_subtle()).my(px(4.0)))
        .child(
            div()
                .flex()
                .gap(px(4.0))
                .child(
                    ghost_button(
                        "sort-dir-asc",
                        "Ascending",
                        vs.sort_direction == "ascending",
                    )
                    .flex_1()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.view_settings.sort_direction = "ascending".into();
                        this.sort_popover_open = false;
                        this.persist_view_settings();
                        cx.notify();
                    })),
                )
                .child(
                    ghost_button(
                        "sort-dir-desc",
                        "Descending",
                        vs.sort_direction == "descending",
                    )
                    .flex_1()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.view_settings.sort_direction = "descending".into();
                        this.sort_popover_open = false;
                        this.persist_view_settings();
                        cx.notify();
                    })),
                ),
        )
}

fn render_filter_popover(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let vs = &app.view_settings;
    div()
        .absolute()
        .top(px(52.0))
        .left(px(420.0))
        .w(px(300.0))
        .rounded(px(8.0))
        .bg(Theme::panel_raised())
        .border_1()
        .border_color(Theme::border())
        .shadow_lg()
        .p(px(12.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Flag filter
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(Theme::text_faint())
                        .child("FLAG"),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(4.0))
                        .children([
                            ("all", "Any"),
                            ("picked", "Picked"),
                            ("rejected", "Rejected"),
                            ("unpicked", "Unflagged"),
                        ].into_iter().map(|(key, lbl)| {
                            let k = key.to_owned();
                            ghost_button(
                                gpui::ElementId::Name(format!("flt-flag-{key}").into()),
                                lbl,
                                vs.curation_filter == key,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.view_settings.curation_filter = k.clone();
                                this.persist_view_settings();
                                cx.notify();
                            }))
                        })),
                ),
        )
        // Rating filter
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(Theme::text_faint())
                        .child("RATING"),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(4.0))
                        .children([
                            ("rated", "Rated"),
                            ("rating-1", "1★"),
                            ("rating-2", "2★"),
                            ("rating-3", "3★"),
                            ("rating-4", "4★"),
                            ("rating-5", "5★"),
                        ].into_iter().map(|(key, lbl)| {
                            let k = key.to_owned();
                            ghost_button(
                                gpui::ElementId::Name(format!("flt-rate-{key}").into()),
                                lbl,
                                vs.curation_filter == key,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.view_settings.curation_filter = k.clone();
                                this.persist_view_settings();
                                cx.notify();
                            }))
                        })),
                ),
        )
        // Color labels
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(Theme::text_faint())
                        .child("COLOR LABEL"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .children(COLOR_LABELS.into_iter().map(|label| {
                            let key = format!("label-{label}");
                            let active = vs.curation_filter == key;
                            div()
                                .id(gpui::ElementId::Name(format!("flt-lbl-{label}").into()))
                                .w(px(20.0))
                                .h(px(20.0))
                                .rounded(px(4.0))
                                .bg(Theme::color_label(label))
                                .border_2()
                                .border_color(if active {
                                    Theme::text()
                                } else {
                                    Theme::panel_raised()
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.view_settings.curation_filter =
                                        if this.view_settings.curation_filter == key {
                                            "all".into()
                                        } else {
                                            key.clone()
                                        };
                                    this.persist_view_settings();
                                    cx.notify();
                                }))
                        })),
                ),
        )
        // File format
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(Theme::text_faint())
                        .child("FILE TYPE"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(4.0))
                        .children([
                            ("all", "All"),
                            ("raw", "RAW (NEF)"),
                            ("standard", "JPEG / PNG / WebP"),
                        ].into_iter().map(|(key, lbl)| {
                            let k = key.to_owned();
                            ghost_button(
                                gpui::ElementId::Name(format!("flt-fmt-{key}").into()),
                                lbl,
                                vs.format_filter == key,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.view_settings.format_filter = k.clone();
                                this.persist_view_settings();
                                cx.notify();
                            }))
                        })),
                ),
        )
}
