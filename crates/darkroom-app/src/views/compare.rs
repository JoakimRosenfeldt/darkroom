use gpui::{Context, Div, ImageSource, MouseButton, ObjectFit, Window, div, img, prelude::*, px};

use crate::state::app_state::{AppRoute, ComparePane, DarkroomApp};
use crate::ui::theme::{COLOR_LABELS, Theme};
use crate::ui::widgets::{divider_v, ghost_button, secondary_button};

pub fn render_compare_view(
    app: &DarkroomApp,
    _window: &mut Window,
    cx: &mut Context<DarkroomApp>,
) -> Div {
    let (select_id, candidate_id, ordered_ids, active_pane) = match &app.route {
        AppRoute::Compare {
            select_id,
            candidate_id,
            ordered_ids,
            active_pane,
        } => (
            select_id.clone(),
            candidate_id.clone(),
            ordered_ids.clone(),
            *active_pane,
        ),
        _ => return div(),
    };

    let active_id = match active_pane {
        ComparePane::Select => select_id.clone(),
        ComparePane::Candidate => candidate_id.clone(),
    };
    let meta = app
        .entry_metadata
        .get(&active_id)
        .cloned()
        .unwrap_or_default();
    let linked = app.view_settings.linked_compare;
    let zoom = app.compare.zoom;

    let candidates: Vec<&String> = ordered_ids.iter().filter(|id| *id != &select_id).collect();
    let cand_pos = candidates
        .iter()
        .position(|id| *id == &candidate_id)
        .unwrap_or(0);

    let sel_name = app
        .entry_by_id(&select_id)
        .map(|e| e.label().to_owned())
        .unwrap_or_else(|| select_id.clone());
    let cand_name = app
        .entry_by_id(&candidate_id)
        .map(|e| e.label().to_owned())
        .unwrap_or_else(|| candidate_id.clone());

    let act_p = active_id.clone();
    let act_x = active_id.clone();

    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(Theme::toolbar())
        // 56px Header Bar
        .child(
            div()
                .h(px(56.0))
                .w_full()
                .flex_shrink_0()
                .px(px(16.0))
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    ghost_button("cmp-back", "← Back", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.route = AppRoute::Library;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(Theme::text())
                        .child("Compare"),
                )
                .child(divider_v())
                .child(
                    ghost_button(
                        "cmp-link",
                        if linked { "Linked" } else { "Independent" },
                        linked,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.view_settings.linked_compare = !this.view_settings.linked_compare;
                        this.persist_view_settings();
                        cx.notify();
                    })),
                )
                .child(
                    ghost_button("cmp-fit", "Fit", zoom <= 1.05).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.compare.zoom = 1.0;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    ghost_button("cmp-100", "100%", zoom > 1.05).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.compare.zoom = 2.0;
                            cx.notify();
                        },
                    )),
                )
                .child(div().flex_1())
                .child(
                    ghost_button("cmp-pick", "Pick P", meta.pick == "pick").on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.apply_curation_patch(vec![act_p.clone()], Some("pick"), None, None, cx);
                        },
                    )),
                )
                .child(
                    ghost_button("cmp-rej", "Reject X", meta.pick == "reject").on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.apply_curation_patch(vec![act_x.clone()], Some("reject"), None, None, cx);
                        }),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(2.0))
                        .children((1u8..=5).map(|star| {
                            let a = active_id.clone();
                            let filled = meta.rating >= star;
                            div()
                                .id(gpui::ElementId::Name(format!("cmp-st-{star}").into()))
                                .px(px(2.0))
                                .text_size(px(14.0))
                                .text_color(if filled {
                                    gpui::rgb_to_hsla(gpui::rgb(0xf1c40f))
                                } else {
                                    Theme::text_faint()
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.apply_curation_patch(vec![a.clone()], None, Some(star), None, cx);
                                }))
                                .child(if filled { "★" } else { "☆" })
                        })),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(5.0))
                        .children(COLOR_LABELS.into_iter().map(|lbl| {
                            div()
                                .id(gpui::ElementId::Name(format!("cmp-lbl-{lbl}").into()))
                                .w(px(14.0))
                                .h(px(14.0))
                                .rounded(px(3.0))
                                .bg(Theme::color_label(lbl))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_color_label(lbl, cx);
                                }))
                        })),
                ),
        )
        // 2-Column Split Panes
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .gap(px(2.0))
                .bg(Theme::border_subtle())
                .child(render_compare_pane(
                    "Select",
                    sel_name,
                    app.compare.select_image.clone(),
                    active_pane == ComparePane::Select,
                    ComparePane::Select,
                    cx,
                ))
                .child(render_compare_pane(
                    "Candidate",
                    cand_name,
                    app.compare.candidate_image.clone(),
                    active_pane == ComparePane::Candidate,
                    ComparePane::Candidate,
                    cx,
                )),
        )
        // 48px Footer
        .child(
            div()
                .h(px(48.0))
                .w_full()
                .flex_shrink_0()
                .px(px(16.0))
                .border_t_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .justify_between()
                .child(
                    secondary_button("cmp-prev-cand", "← Previous candidate").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.navigate_relative(-1, false, cx);
                        }),
                    ),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(Theme::text_muted())
                        .child(format!("{} / {}", cand_pos + 1, candidates.len().max(1))),
                )
                .child(
                    secondary_button("cmp-next-cand", "Next candidate →").on_click(
                        cx.listener(|this, _, _, cx| {
                            this.navigate_relative(1, false, cx);
                        }),
                    ),
                ),
        )
}

fn render_compare_pane(
    badge: &'static str,
    name: String,
    image: Option<std::sync::Arc<gpui::RenderImage>>,
    active: bool,
    pane: ComparePane,
    cx: &mut Context<DarkroomApp>,
) -> gpui::Stateful<Div> {
    div()
        .id(gpui::ElementId::Name(format!("cmp-pane-{badge}").into()))
        .flex_1()
        .h_full()
        .bg(Theme::bg())
        .border_2()
        .border_color(if active { Theme::accent() } else { Theme::bg() })
        .flex()
        .flex_col()
        .overflow_hidden()
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                if let AppRoute::Compare { active_pane, .. } = &mut this.route {
                    *active_pane = pane;
                    cx.notify();
                }
            }),
        )
        .child(
            div()
                .h(px(40.0))
                .px(px(12.0))
                .bg(Theme::panel())
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(if active { Theme::selection() } else { Theme::panel_raised() })
                        .text_size(px(10.5))
                        .text_color(if active { Theme::accent() } else { Theme::text_dim() })
                        .child(badge),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(Theme::text())
                        .truncate()
                        .child(name),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .p(px(12.0))
                .flex()
                .items_center()
                .justify_center()
                .child(if let Some(ri) = image {
                    img(ImageSource::Render(ri))
                        .size_full()
                        .object_fit(ObjectFit::Contain)
                        .into_any_element()
                } else {
                    div()
                        .text_size(px(12.0))
                        .text_color(Theme::text_faint())
                        .child("Rendering…")
                        .into_any_element()
                }),
        )
}
