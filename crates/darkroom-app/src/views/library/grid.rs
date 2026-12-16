use gpui::{
    Context, Div, ImageSource, IntoElement, MouseButton, MouseDownEvent, ObjectFit, Window, div,
    img, prelude::*, px, uniform_list,
};

use crate::state::app_state::{ContextMenuState, DarkroomApp};
use crate::ui::theme::Theme;

/// Virtualized GPU-accelerated Photo Grid supporting both:
/// - **Dynamic / Justified Rows (`view_mode == "dynamic"`)**: aspect-ratio packed rows
/// - **Square Contact Sheet (`view_mode == "grid"`)**: uniform square cells with filename & rating captions
///
/// Uses GPUI's `uniform_list` so only rows visible in the viewport are laid out and painted,
/// enabling smooth 60–120fps scrolling even on 10,000+ photo libraries!
pub fn render_photo_grid(
    app: &mut DarkroomApp,
    window: &mut Window,
    cx: &mut Context<DarkroomApp>,
) -> Div {
    let win_w: f32 = window.viewport_size().width.into();
    // Available grid width = window width - spine (64) - side panel (248) - padding (32)
    let avail_w = (win_w - 64.0 - 248.0 - 32.0).max(320.0);
    let thumb_size = app.view_settings.thumb_size.clamp(120, 320) as f32;
    let is_dynamic = app.view_settings.view_mode == "dynamic";
    let gap = if is_dynamic { 8.0 } else { 12.0 };
    let cols = ((avail_w + gap) / (thumb_size + gap)).floor().max(1.0) as usize;
    app.last_grid_columns = cols;

    // Build rows (packed justified rows for dynamic mode, fixed-column rows for square sheet)
    let visible = &app.query_result.visible_entry_ids;
    let mut rows: Vec<Vec<(String, f32)>> = Vec::new();
    if is_dynamic {
        let mut current: Vec<(String, f32)> = Vec::new();
        let mut row_aspect_sum = 0.0f32;
        for id in visible {
            let aspect = app
                .pipeline
                .cached_aspect_ratio(id)
                .or_else(|| {
                    app.entry_by_id(id).and_then(|e| {
                        match (e.width, e.height) {
                            (Some(w), Some(h)) if w > 0 && h > 0 => Some(w as f32 / h as f32),
                            _ => None,
                        }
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
    let thumb_edge = ((thumb_size * 2.0) as u32).max(360);

    div().size_full().p(px(12.0)).child(
        uniform_list(
            "library-photo-grid",
            row_count,
            cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                let mut rendered_rows = Vec::with_capacity(range.len());
                for row_idx in range {
                    let Some(row_items) = rows.get(row_idx) else {
                        continue;
                    };
                    // Request async thumbnails only for rows currently entering the viewport!
                    for (eid, _) in row_items {
                        this.ensure_thumbnail(eid, thumb_edge, cx);
                    }
                    let row_aspect_total: f32 = row_items.iter().map(|(_, a)| *a).sum();
                    let gaps_w = ((row_items.len().saturating_sub(1)) as f32) * gap;
                    let row_h = if is_dynamic {
                        let fitted = ((avail_w - gaps_w) / row_aspect_total.max(0.5))
                            .clamp(thumb_size * 0.72, thumb_size * 1.15);
                        fitted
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

fn render_photo_tile(
    app: &DarkroomApp,
    entry_id: &str,
    tile_w: f32,
    tile_h: f32,
    thumb_edge: u32,
    show_caption: bool,
    cx: &mut Context<DarkroomApp>,
) -> Div {
    let entry = app.entry_by_id(entry_id);
    let name = entry.map_or("Photo", |e| e.label()).to_owned();
    let is_raw = entry.is_some_and(|e| e.is_raw());
    let is_virtual = entry.is_some_and(|e| e.is_virtual());
    let selected = app.selected_entry_ids.iter().any(|x| x == entry_id);
    let meta = app.entry_metadata.get(entry_id);
    let pick = meta.map_or("none", |m| m.pick.as_str());
    let rating = meta.map_or(0, |m| m.rating);
    let color_label = meta.and_then(|m| m.color_label.clone());
    let stack_count = app.query_result.stack_counts.get(entry_id).copied();
    let render_img = app.thumbnail_for(entry_id, thumb_edge);
    let thumb_err = app.thumb_errors.get(entry_id).cloned();

    let eid_click = entry_id.to_owned();
    let eid_rclick = entry_id.to_owned();
    let eid_stack = entry_id.to_owned();

    let image_box = div()
        .id(gpui::ElementId::Name(format!("tile-{entry_id}").into()))
        .w(px(tile_w))
        .h(px(tile_h))
        .rounded(px(6.0))
        .bg(Theme::canvas())
        .border_2()
        .border_color(if selected {
            Theme::accent()
        } else {
            Theme::border_subtle()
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
                .object_fit(if show_caption {
                    ObjectFit::Contain
                } else {
                    ObjectFit::Cover
                })
                .into_any_element()
        } else if let Some(err) = thumb_err {
            div()
                .size_full()
                .p(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.0))
                .text_color(Theme::danger())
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
        // Top-left badges: format / virtual copy / stack count
        .child(
            div()
                .absolute()
                .top(px(6.0))
                .left(px(6.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .when(is_raw, |el| {
                    el.child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(gpui::rgba(0x0f0d0ccc))
                            .text_size(px(9.5))
                            .text_color(Theme::text())
                            .child("RAW"),
                    )
                })
                .when(is_virtual, |el| {
                    el.child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(Theme::selection())
                            .text_size(px(9.5))
                            .text_color(Theme::accent())
                            .child("VC"),
                    )
                })
                .when_some(stack_count, |el, count| {
                    el.child(
                        div()
                            .id(gpui::ElementId::Name(format!("stack-{entry_id}").into()))
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(gpui::rgba(0x0f0d0cd8))
                            .text_size(px(9.5))
                            .text_color(Theme::text())
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.toggle_stack_expanded(&eid_stack, cx);
                                }),
                            )
                            .child(format!("▸ {count}")),
                    )
                }),
        )
        // Top-right badges: Pick / Reject / Color Label dot
        .child(
            div()
                .absolute()
                .top(px(6.0))
                .right(px(6.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .when(pick == "pick", |el| {
                    el.child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(Theme::pick_bg())
                            .text_size(px(9.5))
                            .text_color(Theme::pick_text())
                            .child("PICK"),
                    )
                })
                .when(pick == "reject", |el| {
                    el.child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(Theme::reject_bg())
                            .text_size(px(9.5))
                            .text_color(Theme::danger())
                            .child("REJ"),
                    )
                })
                .when_some(color_label, |el, lbl| {
                    el.child(
                        div()
                            .w(px(10.0))
                            .h(px(10.0))
                            .rounded_full()
                            .bg(Theme::color_label(&lbl))
                            .border_1()
                            .border_color(Theme::text()),
                    )
                }),
        )
        // Bottom-right rating pill
        .when(rating > 0, |el| {
            el.child(
                div()
                    .absolute()
                    .bottom(px(6.0))
                    .right(px(6.0))
                    .px(px(5.0))
                    .py(px(1.0))
                    .rounded(px(4.0))
                    .bg(gpui::rgba(0x0f0d0ccc))
                    .text_size(px(10.0))
                    .text_color(gpui::rgb(0xf1c40f))
                    .child("★".repeat(rating as usize)),
            )
        });

    let mut container = div().w(px(tile_w)).flex().flex_col().gap(px(4.0)).child(image_box);
    if show_caption {
        container = container.child(
            div()
                .h(px(18.0))
                .px(px(2.0))
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(11.0))
                .text_color(Theme::text_muted())
                .child(div().truncate().child(name)),
        );
    }
    container
}
