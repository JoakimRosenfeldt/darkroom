use gpui::{Context, Div, div, prelude::*, px};

use crate::state::app_state::DarkroomApp;
use crate::ui::theme::{COLOR_LABELS, Theme};
use crate::ui::widgets::{divider_v, outline_button};

pub fn render_curation_bar(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let sel = &app.selected_entry_ids;
    let count = sel.len();
    let meta = sel
        .last()
        .and_then(|id| app.entry_metadata.get(id))
        .cloned()
        .unwrap_or_default();

    div()
        .h(px(48.0))
        .w_full()
        .flex_shrink_0()
        .bg(Theme::toolbar())
        .border_t_1()
        .border_color(Theme::border_subtle())
        .px(px(16.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            div()
                .text_size(px(11.5))
                .font_family(Theme::mono_font())
                .text_color(Theme::text_muted())
                .child(if count > 0 {
                    format!("{count} selected")
                } else {
                    "No selection".into()
                }),
        )
        .when(count > 0, |el| {
            let sel_p = sel.clone();
            let sel_x = sel.clone();
            let sel_u = sel.clone();
            let sel_r0 = sel.clone();
            let cur_rating = meta.rating;
            el.child(divider_v())
                // Pick / Reject / Unflag with muted shortcut hints
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            div()
                                .id("cur-pick")
                                .px(px(9.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .text_size(px(11.0))
                                .cursor_pointer()
                                .bg(if meta.pick == "pick" {
                                    Theme::pick_bg()
                                } else {
                                    Theme::toolbar()
                                })
                                .text_color(if meta.pick == "pick" {
                                    Theme::pick_text()
                                } else {
                                    Theme::text_muted()
                                })
                                .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.apply_curation_patch(sel_p.clone(), Some("pick"), None, None, cx);
                                }))
                                .child("Pick")
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .font_family(Theme::mono_font())
                                        .text_color(if meta.pick == "pick" {
                                            Theme::pick_hint()
                                        } else {
                                            Theme::text_faint()
                                        })
                                        .child("P"),
                                ),
                        )
                        .child(
                            div()
                                .id("cur-reject")
                                .px(px(9.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .text_size(px(11.0))
                                .cursor_pointer()
                                .bg(if meta.pick == "reject" {
                                    Theme::red_bg()
                                } else {
                                    Theme::toolbar()
                                })
                                .text_color(if meta.pick == "reject" {
                                    Theme::red_text()
                                } else {
                                    Theme::text_muted()
                                })
                                .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.apply_curation_patch(sel_x.clone(), Some("reject"), None, None, cx);
                                }))
                                .child("Reject")
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .font_family(Theme::mono_font())
                                        .text_color(if meta.pick == "reject" {
                                            Theme::red_soft_text()
                                        } else {
                                            Theme::text_faint()
                                        })
                                        .child("X"),
                                ),
                        )
                        .child(
                            div()
                                .id("cur-unflag")
                                .px(px(9.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .text_size(px(11.0))
                                .cursor_pointer()
                                .bg(if meta.pick == "none" {
                                    Theme::selection()
                                } else {
                                    Theme::toolbar()
                                })
                                .text_color(if meta.pick == "none" {
                                    Theme::text()
                                } else {
                                    Theme::text_muted()
                                })
                                .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.apply_curation_patch(sel_u.clone(), Some("none"), None, None, cx);
                                }))
                                .child("Unflag")
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .font_family(Theme::mono_font())
                                        .text_color(Theme::text_faint())
                                        .child("U"),
                                ),
                        ),
                )
                .child(divider_v())
                // Star rating 0..5 in accent blue (toggle-off active star)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .children((1u8..=5).map(|star| {
                            let s_ids = sel.clone();
                            let filled = cur_rating >= star;
                            div()
                                .id(gpui::ElementId::Name(format!("cur-star-{star}").into()))
                                .px(px(2.5))
                                .py(px(2.0))
                                .text_size(px(14.0))
                                .text_color(if filled {
                                    Theme::accent()
                                } else {
                                    Theme::text_faint()
                                })
                                .hover(|s| s.text_color(Theme::accent()))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let next = if cur_rating == star { 0 } else { star };
                                    this.apply_curation_patch(s_ids.clone(), None, Some(next), None, cx);
                                }))
                                .child("★")
                        }))
                        .when(cur_rating > 0, |el| {
                            el.child(
                                div()
                                    .id("cur-star-0")
                                    .ml(px(2.0))
                                    .px(px(4.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .text_size(px(11.0))
                                    .text_color(Theme::text_faint())
                                    .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.apply_curation_patch(sel_r0.clone(), None, Some(0), None, cx);
                                    }))
                                    .child("∅"),
                            )
                        }),
                )
                .child(divider_v())
                // Color labels
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .children(COLOR_LABELS.into_iter().map(|lbl| {
                            let active = meta.color_label.as_deref() == Some(lbl);
                            div()
                                .id(gpui::ElementId::Name(format!("cur-lbl-{lbl}").into()))
                                .w(px(14.0))
                                .h(px(14.0))
                                .rounded(px(3.0))
                                .bg(Theme::color_label(lbl))
                                .border_2()
                                .border_color(if active {
                                    Theme::text()
                                } else {
                                    Theme::toolbar()
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_color_label(lbl, cx);
                                }))
                        })),
                )
                .child(div().flex_1())
                // Right action buttons (transparent bordered outline style matching CurationBar.tsx)
                .child(
                    outline_button("cur-edit-meta", "Edit metadata…").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.metadata_batch.status = None;
                            this.metadata_batch.error = None;
                            this.metadata_batch_open = true;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    div()
                        .id("cur-add-album")
                        .h(px(30.0))
                        .px(px(10.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(Theme::border_subtle())
                        .text_size(px(11.5))
                        .text_color(Theme::text_muted())
                        .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.modal_name_input.update(cx, |i, cx| i.clear(cx));
                            this.album_picker_open = true;
                            cx.notify();
                        }))
                        .child("Add to album")
                        .child(
                            div()
                                .text_size(px(10.0))
                                .font_family(Theme::mono_font())
                                .text_color(Theme::text_faint())
                                .child("B"),
                        ),
                )
                .child(
                    outline_button("cur-remove", "Remove…").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.remove_popup_open = true;
                            cx.notify();
                        },
                    )),
                )
        })
}
