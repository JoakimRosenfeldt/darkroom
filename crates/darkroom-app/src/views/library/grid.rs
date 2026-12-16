use chrono::{TimeZone, Utc};
use darkroom_engine::library_query::entry_capture_time;
use gpui::{
    Context, Div, ImageSource, IntoElement, MouseButton, MouseDownEvent, ObjectFit, Window, div,
    img, prelude::*, px, uniform_list,
};

use crate::state::app_state::{ContextMenuState, DarkroomApp};
use crate::ui::theme::Theme;

fn format_date_header(ts_ms: Option<u64>) -> String {
    let Some(ms) = ts_ms else {
        return "Undated".into();
    };
    let secs = if ms > 10_000_000_000 {
        (ms / 1000) as i64
    } else {
        ms as i64
    };
    Utc.timestamp_opt(secs, 0)
        .single()
        .map(|dt| dt.format("%d %b %Y").to_string().to_uppercase())
        .unwrap_or_else(|| "Undated".into())
}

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

struct DynamicSection {
    header: String,
    frame_count: usize,
    rows: Vec<Vec<(String, f32)>>,
}

/// Photo Grid matching Tauri `DynamicPhotoGrid` + `PhotoGrid` + `PhotoTile`:
/// - Dynamic Rows (`view_mode == "dynamic"`): date + folder grouped justified rows with
///   `"DD MMM YYYY · Folder — N frames"` section headers and `20px` section spacing.
/// - Square Contact Sheet (`view_mode == "grid"`): virtualized `uniform_list` of `ObjectFit::Cover`
///   square tiles with `18px` monospace filename + right-aligned accent-blue star captions.
/// - Automatically switches to virtualized `uniform_list` for huge > 1,200-photo views so
///   scrolling stays 60–120fps even at 10,000+ photos.
pub fn render_photo_grid(
    app: &mut DarkroomApp,
    window: &mut Window,
    cx: &mut Context<DarkroomApp>,
) -> Div {
    let win_w: f32 = window.viewport_size().width.into();
    let avail_w = (win_w - 64.0 - 248.0 - 32.0).max(320.0);
    let thumb_size = app.view_settings.thumb_size.clamp(120, 320) as f32;
    let is_dynamic = app.view_settings.view_mode == "dynamic";
    let gap = if is_dynamic { 8.0 } else { 12.0 };
    let cols = ((avail_w + gap) / (thumb_size + gap)).floor().max(1.0) as usize;
    app.last_grid_columns = cols;

    let visible = app.query_result.visible_entry_ids.clone();
    let thumb_edge = ((thumb_size * 2.0) as u32).max(360);

    // For Dynamic mode with <= 1,200 visible frames, render grouped date/folder sections
    // with exact justified row heights (matches DynamicPhotoGrid.tsx 1:1).
    if is_dynamic && visible.len() <= 1200 {
        let mut sections: Vec<DynamicSection> = Vec::new();
        let mut current_key = String::new();
        let mut current_ids: Vec<String> = Vec::new();
        let mut current_header = String::new();

        let pack_section = |ids: &[String], app: &DarkroomApp| -> Vec<Vec<(String, f32)>> {
            let mut rows = Vec::new();
            let mut cur: Vec<(String, f32)> = Vec::new();
            let mut sum_aspect = 0.0f32;
            for id in ids {
                let aspect = app
                    .pipeline
                    .cached_aspect_ratio(id)
                    .or_else(|| {
                        app.entry_by_id(id).and_then(|e| match (e.width, e.height) {
                            (Some(w), Some(h)) if w > 0 && h > 0 => Some(w as f32 / h as f32),
                            _ => None,
                        })
                    })
                    .unwrap_or(1.5)
                    .clamp(0.55, 2.5);
                let next_sum = sum_aspect + aspect;
                let gaps_w = (cur.len() as f32) * gap;
                if !cur.is_empty() && next_sum * thumb_size + gaps_w > avail_w * 1.08 {
                    rows.push(std::mem::take(&mut cur));
                    sum_aspect = aspect;
                    cur.push((id.clone(), aspect));
                } else {
                    sum_aspect = next_sum;
                    cur.push((id.clone(), aspect));
                }
            }
            if !cur.is_empty() {
                rows.push(cur);
            }
            rows
        };

        for id in &visible {
            let entry = app.entry_by_id(id);
            let date_str = entry
                .map(|e| format_date_header(entry_capture_time(e, &app.workspace)))
                .unwrap_or_else(|| "UNDATED".into());
            let folder_str = entry
                .map(|e| {
                    let f = e.parent_folder();
                    if f.is_empty() {
                        app.folder_name.as_deref().unwrap_or("Root")
                    } else {
                        f.rsplit('/').next().unwrap_or(f)
                    }
                })
                .unwrap_or("Root");
            let key = format!("{date_str}|{folder_str}");
            if key != current_key && !current_ids.is_empty() {
                let rows = pack_section(&current_ids, app);
                sections.push(DynamicSection {
                    header: current_header.clone(),
                    frame_count: current_ids.len(),
                    rows,
                });
                current_ids.clear();
            }
            if current_ids.is_empty() {
                current_key = key;
                current_header = format!("{date_str} · {folder_str}");
            }
            current_ids.push(id.clone());
        }
        if !current_ids.is_empty() {
            let rows = pack_section(&current_ids, app);
            sections.push(DynamicSection {
                header: current_header,
                frame_count: current_ids.len(),
                rows,
            });
        }

        // Kick thumbnail generation for visible frames
        for id in visible.iter().take(120) {
            app.ensure_thumbnail(id, thumb_edge, cx);
        }

        let rendered_sections: Vec<gpui::AnyElement> = sections
            .into_iter()
            .map(|sec| {
                let frame_label = if sec.frame_count == 1 {
                    "1 frame".to_owned()
                } else {
                    format!("{} frames", sec.frame_count)
                };
                let row_count = sec.rows.len();
                let rendered_rows: Vec<gpui::AnyElement> = sec
                    .rows
                    .into_iter()
                    .enumerate()
                    .map(|(ri, row_items)| {
                        let is_last = ri + 1 == row_count;
                        let aspect_sum: f32 = row_items.iter().map(|(_, a)| *a).sum();
                        let gaps_w = (row_items.len().saturating_sub(1) as f32) * gap;
                        let row_h = if is_last && aspect_sum * thumb_size + gaps_w < avail_w * 0.72
                        {
                            thumb_size
                        } else {
                            ((avail_w - gaps_w) / aspect_sum.max(0.5))
                                .clamp(thumb_size * 0.72, thumb_size * 1.18)
                        };
                        let tiles: Vec<gpui::AnyElement> = row_items
                            .iter()
                            .map(|(eid, aspect)| {
                                app.ensure_thumbnail(eid, thumb_edge, cx);
                                let tile_w = (row_h * *aspect).max(80.0);
                                render_photo_tile(app, eid, tile_w, row_h, thumb_edge, false, cx)
                                    .into_any_element()
                            })
                            .collect();
                        div()
                            .w_full()
                            .flex()
                            .items_start()
                            .gap(px(gap))
                            .children(tiles)
                            .into_any_element()
                    })
                    .collect();

                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(8.0))
                            .pt(px(4.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(Theme::text_muted())
                                    .child(sec.header),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_family(Theme::mono_font())
                                    .text_color(Theme::text_faint())
                                    .child(format!("— {frame_label}")),
                            ),
                    )
                    .children(rendered_rows)
                    .into_any_element()
            })
            .collect();

        return div().size_full().child(
            div()
                .id("library-dynamic-scroll")
                .size_full()
                .overflow_y_scroll()
                .p(px(16.0))
                .flex()
                .flex_col()
                .gap(px(20.0))
                .children(rendered_sections),
        );
    }

    // Virtualized uniform_list for Square Contact Sheet & large (>1,200 photo) Dynamic grids
    let mut rows: Vec<Vec<(String, f32)>> = Vec::new();
    if is_dynamic {
        let mut current: Vec<(String, f32)> = Vec::new();
        let mut row_aspect_sum = 0.0f32;
        for id in &visible {
            let aspect = app
                .pipeline
                .cached_aspect_ratio(id)
                .or_else(|| {
                    app.entry_by_id(id).and_then(|e| match (e.width, e.height) {
                        (Some(w), Some(h)) if w > 0 && h > 0 => Some(w as f32 / h as f32),
                        _ => None,
                    })
                })
                .unwrap_or(1.5)
                .clamp(0.55, 2.5);
            let next_sum = row_aspect_sum + aspect;
            let gaps_w = (current.len() as f32) * gap;
            if !current.is_empty() && next_sum * thumb_size + gaps_w > avail_w * 1.12 {
                rows.push(std::mem::take(&mut current));
                row_aspect_sum = aspect;
                current.push((id.clone(), aspect));
            } else {
                row_aspect_sum = next_sum;
                current.push((id.clone(), aspect));
            }
        }
        if !current.is_empty() {
            rows.push(current);
        }
    } else {
        for chunk in visible.chunks(cols) {
            rows.push(chunk.iter().map(|id| (id.clone(), 1.0)).collect());
        }
    }

    let row_count = rows.len();

    div().size_full().p(px(14.0)).child(
        uniform_list(
            "library-photo-grid",
            row_count,
            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                let mut rendered_rows = Vec::with_capacity(range.len());
                for row_idx in range {
                    let Some(row_items) = rows.get(row_idx) else {
                        continue;
                    };
                    for (eid, _) in row_items {
                        this.ensure_thumbnail(eid, thumb_edge, cx);
                    }
                    let row_aspect_total: f32 = row_items.iter().map(|(_, a)| *a).sum();
                    let gaps_w = ((row_items.len().saturating_sub(1)) as f32) * gap;
                    let row_h = if is_dynamic {
                        ((avail_w - gaps_w) / row_aspect_total.max(0.5))
                            .clamp(thumb_size * 0.72, thumb_size * 1.15)
                    } else {
                        thumb_size
                    };

                    let tiles: Vec<gpui::AnyElement> = row_items
                        .iter()
                        .map(|(eid, aspect)| {
                            let tile_w = if is_dynamic {
                                (row_h * *aspect).max(80.0)
                            } else {
                                ((avail_w - (cols.saturating_sub(1) as f32) * gap) / cols as f32)
                                    .max(100.0)
                            };
                            render_photo_tile(
                                this,
                                eid,
                                tile_w,
                                row_h,
                                thumb_edge,
                                !is_dynamic,
                                cx,
                            )
                            .into_any_element()
                        })
                        .collect();

                    rendered_rows.push(
                        div()
                            .w_full()
                            .pb(px(gap))
                            .flex()
                            .items_start()
                            .gap(px(gap))
                            .children(tiles),
                    );
                }
                rendered_rows
            }),
        )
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
        .cursor_pointer()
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
