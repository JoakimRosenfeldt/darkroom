use gpui::{Context, Div, div, prelude::*, px};

use crate::state::app_state::{ComparePane, DarkroomApp};
use crate::ui::icons::{IconName, icon};
use crate::ui::slider::thin_slider;
use crate::ui::theme::{COLOR_LABELS, Theme};
use crate::ui::widgets::{divider_v, ghost_button, outline_button, primary_button};

fn active_curation_chip_label(filter: &str) -> Option<String> {
    match filter {
        "picked" => Some("Picked".into()),
        "rejected" => Some("Rejected".into()),
        "unpicked" => Some("Unflagged".into()),
        "rated" => Some("Rated".into()),
        "rating-1" => Some("1★".into()),
        "rating-2" => Some("2★".into()),
        "rating-3" => Some("3★".into()),
        "rating-4" => Some("4★".into()),
        "rating-5" => Some("5★".into()),
        "label-red" => Some("Red".into()),
        "label-yellow" => Some("Yellow".into()),
        "label-green" => Some("Green".into()),
        "label-blue" => Some("Blue".into()),
        "label-purple" => Some("Purple".into()),
        _ => None,
    }
}

fn active_format_chip_label(filter: &str) -> Option<&'static str> {
    match filter {
        "raw" => Some("RAW"),
        "standard" => Some("JPEG / PNG"),
        _ => None,
    }
}

pub fn render_library_toolbar(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let vs = &app.view_settings;
    let photo_count = app.query_result.photo_count;
    let scope_title = app.scope_title();
    let can_compare = app.selected_entry_ids.len() == 2;
    let sel_count = app.selected_entry_ids.len();
    let curation_chip = active_curation_chip_label(&vs.curation_filter);
    let format_chip = active_format_chip_label(&vs.format_filter);
    let active_filter_count =
        usize::from(curation_chip.is_some()) + usize::from(format_chip.is_some());
    let has_unresolved = !app.unresolved_entries.is_empty();

    let sort_label = match vs.sort.as_str() {
        "name" => "Name",
        "rating" => "Rating",
        "pick" => "Pick",
        _ => "Date",
    };

    let entity_size = cx.entity().clone();

    div()
        .h(px(56.0))
        .w_full()
        .flex_shrink_0()
        .bg(Theme::toolbar())
        .border_b_1()
        .border_color(Theme::border_subtle())
        .px(px(16.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .relative()
        // Scope title + count
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(8.0))
                .flex_shrink_0()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text())
                        .max_w(px(160.0))
                        .truncate()
                        .child(scope_title),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_family(Theme::mono_font())
                        .text_color(Theme::text_dim())
                        .child(if photo_count == 1 {
                            "1 photo".into()
                        } else {
                            format!("{photo_count} photos")
                        }),
                ),
        )
        .child(div().w(px(1.0)).h(px(24.0)).bg(Theme::border_subtle()).flex_shrink_0())
        // Search input with inline clear button
        .child(
            div()
                .w(px(210.0))
                .min_w(px(140.0))
                .relative()
                .flex()
                .items_center()
                .child(div().w_full().child(app.search_input.clone()))
                .when(!vs.text_query.is_empty(), |el| {
                    el.child(
                        div()
                            .id("toolbar-clear-search")
                            .absolute()
                            .right(px(6.0))
                            .w(px(18.0))
                            .h(px(18.0))
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.0))
                            .text_color(Theme::text_dim())
                            .hover(|s| s.text_color(Theme::text()))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.search_input.update(cx, |inp, cx| inp.clear(cx));
                            }))
                            .child("×"),
                    )
                }),
        )
        .when(has_unresolved, |el| {
            el.child(
                outline_button("toolbar-relink", "Re-link folder")
                    .border_color(Theme::amber_border())
                    .text_color(Theme::amber_text())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_catalog_manager(cx);
                    })),
            )
        })
        // Sort popover trigger
        .child(
            div()
                .id("toolbar-sort")
                .h(px(30.0))
                .px(px(10.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(if app.sort_popover_open {
                    Theme::border()
                } else {
                    Theme::border_subtle()
                })
                .bg(if app.sort_popover_open {
                    Theme::panel_raised()
                } else {
                    Theme::toolbar()
                })
                .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                .flex()
                .items_center()
                .gap(px(5.0))
                .text_size(px(11.5))
                .text_color(Theme::text_muted())
                .cursor_pointer()
                .flex_shrink_0()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.sort_popover_open = !this.sort_popover_open;
                    this.filter_popover_open = false;
                    cx.notify();
                }))
                .child(format!("Sort · {sort_label}"))
                .child(icon(IconName::ChevronDown, 12.0, Theme::text_dim())),
        )
        // Filter popover trigger with numeric active badge
        .child(
            div()
                .id("toolbar-filter")
                .h(px(30.0))
                .px(px(10.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(if active_filter_count > 0 || app.filter_popover_open {
                    Theme::accent()
                } else {
                    Theme::border_subtle()
                })
                .bg(if active_filter_count > 0 || app.filter_popover_open {
                    Theme::selection()
                } else {
                    Theme::toolbar()
                })
                .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(11.5))
                .text_color(if active_filter_count > 0 || app.filter_popover_open {
                    Theme::text()
                } else {
                    Theme::text_muted()
                })
                .cursor_pointer()
                .flex_shrink_0()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.filter_popover_open = !this.filter_popover_open;
                    this.sort_popover_open = false;
                    cx.notify();
                }))
                .child("Filter")
                .when(active_filter_count > 0, |el| {
                    el.child(
                        div()
                            .px(px(5.0))
                            .py(px(0.5))
                            .rounded_full()
                            .bg(Theme::accent())
                            .text_size(px(10.0))
                            .font_family(Theme::mono_font())
                            .text_color(Theme::bg())
                            .child(active_filter_count.to_string()),
                    )
                }),
        )
        // Removable active filter chips
        .when_some(curation_chip, |el, label| {
            el.child(
                div()
                    .id("chip-curation")
                    .h(px(24.0))
                    .px(px(8.0))
                    .rounded_full()
                    .bg(Theme::selection())
                    .border_1()
                    .border_color(Theme::border())
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .text_size(px(11.0))
                    .text_color(Theme::text())
                    .cursor_pointer()
                    .flex_shrink_0()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.view_settings.curation_filter = "all".into();
                        this.persist_view_settings();
                        cx.notify();
                    }))
                    .child(label)
                    .child(div().text_color(Theme::text_dim()).child("×")),
            )
        })
        .when_some(format_chip, |el, label| {
            el.child(
                div()
                    .id("chip-format")
                    .h(px(24.0))
                    .px(px(8.0))
                    .rounded_full()
                    .bg(Theme::selection())
                    .border_1()
                    .border_color(Theme::border())
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .text_size(px(11.0))
                    .text_color(Theme::text())
                    .cursor_pointer()
                    .flex_shrink_0()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.view_settings.format_filter = "all".into();
                        this.persist_view_settings();
                        cx.notify();
                    }))
                    .child(label)
                    .child(div().text_color(Theme::text_dim()).child("×")),
            )
        })
        .child(div().flex_1())
        // View mode toggle: Rows (IconDynamicGrid) / Sheet (IconGrid)
        .child(
            div()
                .flex()
                .rounded(px(6.0))
                .bg(Theme::panel_raised())
                .border_1()
                .border_color(Theme::border_subtle())
                .p(px(2.0))
                .gap(px(2.0))
                .flex_shrink_0()
                .child(
                    div()
                        .id("mode-rows")
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(4.0))
                        .bg(if vs.view_mode == "dynamic" {
                            Theme::selection()
                        } else {
                            Theme::panel_raised()
                        })
                        .text_color(if vs.view_mode == "dynamic" {
                            Theme::text()
                        } else {
                            Theme::text_muted()
                        })
                        .hover(|s| s.text_color(Theme::text()))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(11.0))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.view_settings.view_mode = "dynamic".into();
                            this.persist_view_settings();
                            cx.notify();
                        }))
                        .child(icon(
                            IconName::DynamicGrid,
                            13.0,
                            if vs.view_mode == "dynamic" {
                                Theme::accent()
                            } else {
                                Theme::text_dim()
                            },
                        ))
                        .child("Rows"),
                )
                .child(
                    div()
                        .id("mode-sheet")
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(4.0))
                        .bg(if vs.view_mode == "grid" {
                            Theme::selection()
                        } else {
                            Theme::panel_raised()
                        })
                        .text_color(if vs.view_mode == "grid" {
                            Theme::text()
                        } else {
                            Theme::text_muted()
                        })
                        .hover(|s| s.text_color(Theme::text()))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(11.0))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.view_settings.view_mode = "grid".into();
                            this.persist_view_settings();
                            cx.notify();
                        }))
                        .child(icon(
                            IconName::Grid,
                            13.0,
                            if vs.view_mode == "grid" {
                                Theme::accent()
                            } else {
                                Theme::text_dim()
                            },
                        ))
                        .child("Sheet"),
                ),
        )
        // Thumbnail size thin-slider (120..320)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .flex_shrink_0()
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(Theme::text_dim())
                        .child("Size"),
                )
                .child(thin_slider(
                    "toolbar-thumb-size",
                    88.0,
                    vs.thumb_size as f64,
                    120.0,
                    320.0,
                    10.0,
                    false,
                    move |val, _win, cx| {
                        entity_size.update(cx, |this, cx| {
                            this.view_settings.thumb_size = (val.round() as u32).clamp(120, 320);
                            this.persist_view_settings();
                            cx.notify();
                        });
                    },
                )),
        )
        .child(divider_v())
        // Compare outline button
        .child(
            outline_button("toolbar-compare", "Compare")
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
        // Export primary button
        .child(
            primary_button(
                "toolbar-export",
                if sel_count > 0 {
                    format!("Export {sel_count}")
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
        .top(px(50.0))
        .left(px(380.0))
        .w(px(210.0))
        .rounded(px(10.0))
        .bg(Theme::panel_raised())
        .border_1()
        .border_color(Theme::border())
        .shadow_lg()
        .p(px(8.0))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .px(px(6.0))
                .py(px(3.0))
                .text_size(px(10.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(Theme::text_faint())
                .child("SORT BY"),
        )
        .children(
            [
                ("date", "Capture date"),
                ("name", "File name"),
                ("rating", "Rating"),
                ("pick", "Pick status"),
            ]
            .into_iter()
            .map(|(key, label)| {
                let k = key.to_owned();
                let active = vs.sort == key;
                div()
                    .id(gpui::ElementId::Name(format!("sort-opt-{key}").into()))
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(5.0))
                    .bg(if active {
                        Theme::selection()
                    } else {
                        Theme::panel_raised()
                    })
                    .hover(|s| s.bg(Theme::panel_hover()))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(12.0))
                    .text_color(if active {
                        Theme::text()
                    } else {
                        Theme::text_muted()
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.view_settings.sort = k.clone();
                        this.sort_popover_open = false;
                        this.persist_view_settings();
                        cx.notify();
                    }))
                    .child(label)
                    .when(active, |el| {
                        el.child(div().text_color(Theme::accent()).child("✓"))
                    })
            }),
        )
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
    let photo_count = app.query_result.photo_count;
    let current_star: u8 = match vs.curation_filter.as_str() {
        "rating-1" => 1,
        "rating-2" => 2,
        "rating-3" => 3,
        "rating-4" => 4,
        "rating-5" => 5,
        _ => 0,
    };

    div()
        .absolute()
        .top(px(50.0))
        .left(px(470.0))
        .w(px(300.0))
        .rounded(px(10.0))
        .bg(Theme::panel_raised())
        .border_1()
        .border_color(Theme::border())
        .shadow_lg()
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        // Flag filter (3-col toggleable)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_faint())
                        .child("FLAG"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(4.0))
                        .children(
                            [
                                ("picked", "Picked"),
                                ("rejected", "Rejected"),
                                ("unpicked", "Unflagged"),
                            ]
                            .into_iter()
                            .map(|(key, lbl)| {
                                let k = key.to_owned();
                                let active = vs.curation_filter == key;
                                ghost_button(
                                    gpui::ElementId::Name(format!("flt-flag-{key}").into()),
                                    lbl,
                                    active,
                                )
                                .flex_1()
                                .border_1()
                                .border_color(if active {
                                    Theme::accent()
                                } else {
                                    Theme::border_subtle()
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.view_settings.curation_filter =
                                        if this.view_settings.curation_filter == k {
                                            "all".into()
                                        } else {
                                            k.clone()
                                        };
                                    this.persist_view_settings();
                                    cx.notify();
                                }))
                            }),
                        ),
                ),
        )
        // Rating filter (Any + interactive accent-blue 5 stars + = N indicator)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(10.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(Theme::text_faint())
                                .child("RATING"),
                        )
                        .when(current_star > 0, |el| {
                            el.child(
                                div()
                                    .text_size(px(10.5))
                                    .font_family(Theme::mono_font())
                                    .text_color(Theme::accent())
                                    .child(format!("= {current_star}★")),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            ghost_button(
                                "flt-rate-any",
                                "Any",
                                current_star == 0 && vs.curation_filter != "rated",
                            )
                            .border_1()
                            .border_color(Theme::border_subtle())
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.view_settings.curation_filter.starts_with("rating-")
                                    || this.view_settings.curation_filter == "rated"
                                {
                                    this.view_settings.curation_filter = "all".into();
                                    this.persist_view_settings();
                                    cx.notify();
                                }
                            })),
                        )
                        .child(
                            ghost_button("flt-rate-rated", "Rated", vs.curation_filter == "rated")
                                .border_1()
                                .border_color(Theme::border_subtle())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.view_settings.curation_filter =
                                        if this.view_settings.curation_filter == "rated" {
                                            "all".into()
                                        } else {
                                            "rated".into()
                                        };
                                    this.persist_view_settings();
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(2.0))
                                .children((1u8..=5).map(|star| {
                                    let key = format!("rating-{star}");
                                    let filled = current_star >= star;
                                    div()
                                        .id(gpui::ElementId::Name(
                                            format!("flt-star-{star}").into(),
                                        ))
                                        .px(px(2.0))
                                        .text_size(px(15.0))
                                        .text_color(if filled {
                                            Theme::accent()
                                        } else {
                                            Theme::text_faint()
                                        })
                                        .hover(|s| s.text_color(Theme::accent()))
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
                                        .child("★")
                                })),
                        ),
                ),
        )
        // Color labels (18x18 rounded swatches)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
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
                                .w(px(18.0))
                                .h(px(18.0))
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
        // File format (3-col)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_faint())
                        .child("FILE TYPE"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(4.0))
                        .children(
                            [
                                ("all", "All"),
                                ("raw", "RAW"),
                                ("standard", "JPEG / PNG"),
                            ]
                            .into_iter()
                            .map(|(key, lbl)| {
                                let k = key.to_owned();
                                let active = vs.format_filter == key;
                                ghost_button(
                                    gpui::ElementId::Name(format!("flt-fmt-{key}").into()),
                                    lbl,
                                    active,
                                )
                                .flex_1()
                                .border_1()
                                .border_color(if active {
                                    Theme::accent()
                                } else {
                                    Theme::border_subtle()
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.view_settings.format_filter = k.clone();
                                    this.persist_view_settings();
                                    cx.notify();
                                }))
                            }),
                        ),
                ),
        )
        // Popover footer: matches count, Clear, Done
        .child(
            div()
                .pt(px(8.0))
                .border_t_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_family(Theme::mono_font())
                        .text_color(Theme::text_dim())
                        .child(format!("{photo_count} matches")),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(
                            ghost_button("flt-footer-clear", "Clear", false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.view_settings.curation_filter = "all".into();
                                    this.view_settings.format_filter = "all".into();
                                    this.persist_view_settings();
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(primary_button("flt-footer-done", "Done").on_click(cx.listener(
                            |this, _, _, cx| {
                                this.filter_popover_open = false;
                                cx.notify();
                            },
                        ))),
                ),
        )
}
