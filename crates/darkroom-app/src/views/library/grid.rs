use gpui::{
    Context, Div, ImageSource, IntoElement, MouseButton, MouseDownEvent, ObjectFit, Window, div,
    img, list, prelude::*, px,
};

use crate::state::app_state::{ContextMenuState, DarkroomApp, quantized_thumb_edge};
use crate::ui::theme::Theme;

fn format_short_badge(ext: &str, is_raw: bool) -> &'static str {
    if is_raw {
        return "RAW";
    }
    match ext.to_ascii_lowercase().trim_start_matches('.') {
        "jpg" | "jpeg" => "JPG",
        "png" => "PNG",
        "webp" => "WEBP",
        "tif" | "tiff" => "TIFF",
        "heic" | "heif" => "HEIC",
        _ => "IMG",
    }
}

/// Fully virtualized Photo Grid using GPUI's variable-height `list(ListState, ...)`:
/// - Dynamic Rows (`view_mode == "dynamic"`): date + folder grouped justified rows with
///   `"DD MMM YYYY · Folder"` + hairline + `"N frames"` section headers, true portrait/landscape
///   aspect ratios, and `640px` overdraw virtualization (only ~6–10 viewport rows are ever built).
/// - Square Contact Sheet (`view_mode == "grid"`): virtualized square tiles with `ObjectFit::Cover`
///   and `18px` monospace filename + right-aligned accent-blue star captions.
pub fn render_photo_grid(
    app: &mut DarkroomApp,
    window: &mut Window,
    cx: &mut Context<DarkroomApp>,
) -> Div {
    let measured_w: f32 = app.grid_list_state.viewport_bounds().size.width.into();
    let avail_w = if measured_w > 100.0 {
        (measured_w - 32.0).max(320.0)
    } else {
        // First frame before ListState has measured its viewport: schedule one frame to snap cleanly
        window.request_animation_frame();
        let win_w: f32 = window.viewport_size().width.into();
        (win_w - 64.0 - 248.0 - 32.0).max(320.0)
    };
    let thumb_size = app.view_settings.thumb_size.clamp(120, 320) as f32;
    let thumb_edge = quantized_thumb_edge(thumb_size);

    // Cached layout rebuild: O(1) no-op on scroll, hover, selection, or unchanged aspect ratios
    app.ensure_grid_layout(avail_w);

    if app.grid_rows.is_empty() {
        return div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(16.0))
            .text_size(px(12.0))
            .text_color(Theme::text_dim())
            .child("No photos match the current filters");
    }

    let total_rows = app.grid_rows.len();
    let entity = cx.entity().clone();
    div().size_full().child(
        list(app.grid_list_state.clone(), move |row_ix, _window, cx| {
            entity.update(cx, |this, cx| {
                let Some(row) = this.grid_rows.get(row_ix).cloned() else {
                    return div().into_any_element();
                };
                for (eid, _) in &row.items {
                    this.ensure_thumbnail(eid, thumb_edge, cx);
                }

                let tiles: Vec<gpui::AnyElement> = row
                    .items
                    .iter()
                    .map(|(eid, tile_w)| {
                        render_photo_tile(
                            this,
                            eid,
                            *tile_w,
                            row.row_height,
                            thumb_edge,
                            row.is_square_sheet,
                            cx,
                        )
                        .into_any_element()
                    })
                    .collect();

                let is_first = row_ix == 0;
                let is_last = row_ix + 1 == total_rows;
                let bottom_pad = if is_last { 16.0 } else { row.gap };

                let row_el = div()
                    .w_full()
                    .pb(px(bottom_pad))
                    .flex()
                    .items_start()
                    .gap(px(row.gap))
                    .children(tiles);

                let content = if let Some((header, frame_count)) = row.section_header {
                    let frame_label = if frame_count == 1 {
                        "1 frame".to_owned()
                    } else {
                        format!("{frame_count} frames")
                    };
                    div()
                        .w_full()
                        .pt(px(if is_first {
                            14.0
                        } else if row.is_section_gap {
                            14.0
                        } else {
                            2.0
                        }))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(Theme::text_muted())
                                        .flex_shrink_0()
                                        .child(header),
                                )
                                .child(div().flex_1().h(px(1.0)).bg(Theme::panel_raised()))
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .font_family(Theme::mono_font())
                                        .text_color(Theme::text_faint())
                                        .flex_shrink_0()
                                        .child(frame_label),
                                ),
                        )
                        .child(row_el)
                } else {
                    div()
                        .w_full()
                        .when(is_first, |el| el.pt(px(14.0)))
                        .child(row_el)
                };

                // Apply exact symmetrical 16px horizontal margins inside every list item
                // so headers and justified rows align flush with the Library toolbar.
                content.px(px(16.0)).into_any_element()
            })
        })
        .size_full(),
    )
}

fn prototype_badge_for_entry(app: &DarkroomApp, entry_id: &str) -> Option<&'static str> {
    let mut working = false;
    let mut review = false;
    let mut accepted = false;
    let mut attention = false;
    for job in &app.prototype_jobs {
        let src_id = job
            .get("request")
            .and_then(|r| r.get("source"))
            .and_then(|s| s.get("entryId"))
            .and_then(|v| v.as_str());
        if src_id != Some(entry_id) {
            continue;
        }
        match job.get("status").and_then(|v| v.as_str()).unwrap_or("") {
            "discarded" => {}
            "queued" | "preparing" | "running" | "postprocess" | "accepting" => working = true,
            "awaiting-review" => review = true,
            "accepted" => accepted = true,
            "failed" | "stale" | "interrupted" => attention = true,
            _ => {}
        }
    }
    if working {
        Some("Working")
    } else if review {
        Some("Review")
    } else if accepted {
        Some("Accepted")
    } else if attention {
        Some("Attention")
    } else {
        None
    }
}

fn render_photo_tile(
    app: &DarkroomApp,
    entry_id: &str,
    tile_w: f32,
    tile_h: f32,
    thumb_edge: u32,
    is_square_sheet: bool,
    cx: &mut Context<DarkroomApp>,
) -> Div {
    let entry = app.entry_by_id(entry_id);
    let name = entry.map_or("Photo", |e| e.label()).to_owned();
    let ext = entry.map_or("", |e| e.extension.as_str());
    let is_raw = entry.is_some_and(|e| e.is_raw());
    let is_virtual = entry.is_some_and(|e| e.is_virtual());
    let format_badge = format_short_badge(ext, is_raw);
    let selected = app.selected_entry_ids.iter().any(|x| x == entry_id);
    let meta = app.entry_metadata.get(entry_id);
    let pick = meta.map_or("none", |m| m.pick.as_str());
    let rating = meta.map_or(0, |m| m.rating);
    let color_label = meta.and_then(|m| m.color_label.clone());
    let stack_count = app.query_result.stack_counts.get(entry_id).copied();
    let stack_expanded = app.workspace.stacks.iter().any(|st| {
        st.cover_entry_id == entry_id
            && app.view_settings.expanded_stack_ids.contains(&st.id)
    });
    let proto_badge = prototype_badge_for_entry(app, entry_id);
    let render_img = app.thumbnail_for(entry_id, thumb_edge);
    let thumb_err = app.thumb_errors.get(entry_id).cloned();

    let eid_click = entry_id.to_owned();
    let eid_rclick = entry_id.to_owned();
    let eid_stack = entry_id.to_owned();
    let group_name: gpui::SharedString = format!("tile-grp-{entry_id}").into();

    let image_box = div()
        .id(gpui::ElementId::Name(format!("tile-{entry_id}").into()))
        .group(group_name.clone())
        .w(px(tile_w))
        .h(px(tile_h))
        .rounded(px(6.0))
        .bg(Theme::canvas())
        .border_2()
        .border_color(if selected {
            Theme::accent()
        } else {
            gpui::transparent_black()
        })
        .hover(|s| {
            if selected {
                s
            } else {
                s.border_color(Theme::border())
            }
        })
        .overflow_hidden()
        .relative()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, _window, cx| {
                this.context_menu = None;
                this.sort_popover_open = false;
                this.filter_popover_open = false;
                this.collection_plus_menu_open = false;
                this.collection_menu_id = None;
                this.keyword_menu_id = None;
                if ev.click_count >= 2 {
                    this.open_in_develop(eid_click.clone(), None, cx);
                } else {
                    let toggle = ev.modifiers.platform || ev.modifiers.control;
                    let range = ev.modifiers.shift;
                    this.select_entry(&eid_click, toggle, range, cx);
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, ev: &MouseDownEvent, _window, cx| {
                if !this.selected_entry_ids.contains(&eid_rclick) {
                    this.select_entry(&eid_rclick, false, false, cx);
                }
                this.context_menu = Some(ContextMenuState {
                    entry_id: eid_rclick.clone(),
                    position: ev.position,
                });
                cx.notify();
            }),
        )
        .child(if let Some(ri) = render_img {
            img(ImageSource::Render(ri))
                .size_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element()
        } else if let Some(err) = thumb_err {
            div()
                .size_full()
                .p(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.0))
                .text_color(Theme::red_text())
                .child(err)
                .into_any_element()
        } else {
            div()
                .size_full()
                .bg(Theme::panel())
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.0))
                .text_color(Theme::text_faint())
                .child("Loading…")
                .into_any_element()
        })
        // Rejected dark dim scrim
        .when(pick == "reject", |el| {
            el.child(div().absolute().inset_0().bg(Theme::rejected_scrim()))
        })
        // Top-left badges: Color label 8x8 square, Pick/Reject, Virtual Copy, Prototype job
        .child(
            div()
                .absolute()
                .top(px(6.0))
                .left(px(6.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .when_some(color_label, |el, lbl| {
                    el.child(
                        div()
                            .w(px(8.0))
                            .h(px(8.0))
                            .rounded(px(2.0))
                            .bg(Theme::color_label(&lbl))
                            .border_1()
                            .border_color(gpui::rgba(0x00000080)),
                    )
                })
                .when(pick == "pick", |el| {
                    if is_square_sheet {
                        el.child(
                            div()
                                .w(px(8.0))
                                .h(px(8.0))
                                .rounded_full()
                                .bg(Theme::pick_text()),
                        )
                    } else {
                        el.child(
                            div()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(Theme::pick_bg())
                                .text_size(px(9.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(Theme::pick_text())
                                .child("PICK"),
                        )
                    }
                })
                .when(pick == "reject", |el| {
                    if is_square_sheet {
                        el.child(
                            div()
                                .w(px(8.0))
                                .h(px(8.0))
                                .rounded_full()
                                .bg(Theme::red_text()),
                        )
                    } else {
                        el.child(
                            div()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(Theme::red_bg())
                                .text_size(px(9.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(Theme::red_text())
                                .child("REJ"),
                        )
                    }
                })
                .when(is_virtual, |el| {
                    el.child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(Theme::selection())
                            .text_size(px(9.0))
                            .text_color(Theme::accent())
                            .max_w(px(90.0))
                            .truncate()
                            .child(
                                entry
                                    .and_then(|e| e.display_name.clone())
                                    .unwrap_or_else(|| "Copy".into()),
                            ),
                    )
                })
                .when_some(proto_badge, |el, badge| {
                    el.child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(Theme::badge_scrim())
                            .border_1()
                            .border_color(Theme::accent())
                            .text_size(px(8.5))
                            .text_color(Theme::accent())
                            .child(badge),
                    )
                }),
        )
        // Top-right badges: accent-blue rating (`N★`) & clickable stack count (`▾/▸ N`)
        .child(
            div()
                .absolute()
                .top(px(6.0))
                .right(px(6.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .when(rating > 0 && !is_square_sheet, |el| {
                    el.child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(Theme::badge_scrim())
                            .text_size(px(9.5))
                            .font_family(Theme::mono_font())
                            .text_color(Theme::accent())
                            .child(format!("{rating}★")),
                    )
                })
                .when_some(stack_count, |el, count| {
                    el.child(
                        div()
                            .id(gpui::ElementId::Name(format!("stack-{entry_id}").into()))
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(Theme::badge_scrim())
                            .text_size(px(9.5))
                            .font_family(Theme::mono_font())
                            .text_color(Theme::text())
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.toggle_stack_expanded(&eid_stack, cx);
                                }),
                            )
                            .child(format!(
                                "{} {count}",
                                if stack_expanded { "▾" } else { "▸" }
                            )),
                    )
                }),
        )
        // Hover bottom filename + format gradient bar (in Dynamic Rows mode)
        .when(!is_square_sheet, |el| {
            el.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .px(px(7.0))
                    .py(px(4.0))
                    .bg(Theme::badge_scrim())
                    .opacity(0.0)
                    .group_hover(group_name, |s| s.opacity(1.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(10.0))
                            .font_family(Theme::mono_font())
                            .text_color(Theme::text())
                            .child(name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(9.0))
                            .font_family(Theme::mono_font())
                            .text_color(Theme::text_muted())
                            .flex_shrink_0()
                            .child(format_badge),
                    ),
            )
        });

    let mut container = div().w(px(tile_w)).flex().flex_col().gap(px(4.0)).child(image_box);
    if is_square_sheet {
        container = container.child(
            div()
                .h(px(18.0))
                .px(px(2.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(10.5))
                        .font_family(Theme::mono_font())
                        .text_color(Theme::text_muted())
                        .child(name),
                )
                .when(rating > 0, |el| {
                    el.child(
                        div()
                            .text_size(px(10.0))
                            .text_color(Theme::accent())
                            .flex_shrink_0()
                            .child("★".repeat(rating as usize)),
                    )
                }),
        );
    }
    container
}
