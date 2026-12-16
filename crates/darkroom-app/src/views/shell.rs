use gpui::{Context, Div, IntoElement, Window, div, prelude::*, px};

use crate::state::actions::*;
use crate::state::app_state::{AppRoute, CanvasTool, ComparePane, DarkroomApp, DevelopPanelMode};
use crate::ui::theme::Theme;
use crate::ui::widgets::{checkbox_row, divider_h, ghost_button, modal_backdrop, secondary_button};

pub fn render_module_spine(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let is_lib = matches!(app.route, AppRoute::Library);
    let is_dev = matches!(app.route, AppRoute::Develop { .. });
    let develop_target = app
        .selected_entry_id
        .clone()
        .or_else(|| app.query_result.viewer_entry_ids.first().cloned());

    div()
        .w(px(64.0))
        .h_full()
        .flex_shrink_0()
        .bg(Theme::panel())
        .border_r_1()
        .border_color(Theme::border_subtle())
        .flex()
        .flex_col()
        .items_center()
        .py(px(12.0))
        .gap(px(10.0))
        // Darkroom logo button
        .child(
            div()
                .id("spine-logo")
                .w(px(34.0))
                .h(px(34.0))
                .rounded(px(8.0))
                .bg(Theme::accent())
                .text_color(Theme::accent_text())
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.0))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.route = AppRoute::Library;
                    cx.notify();
                }))
                .child("DR"),
        )
        .child(div().h(px(6.0)))
        // LIB button
        .child(
            div()
                .id("spine-lib")
                .w(px(48.0))
                .h(px(44.0))
                .rounded(px(8.0))
                .bg(if is_lib {
                    Theme::selection()
                } else {
                    Theme::panel()
                })
                .text_color(if is_lib {
                    Theme::accent()
                } else {
                    Theme::text_muted()
                })
                .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.route = AppRoute::Library;
                    cx.notify();
                }))
                .child(div().text_size(px(11.0)).child("LIB")),
        )
        // DEV button
        .child(
            div()
                .id("spine-dev")
                .w(px(48.0))
                .h(px(44.0))
                .rounded(px(8.0))
                .bg(if is_dev {
                    Theme::selection()
                } else {
                    Theme::panel()
                })
                .text_color(if is_dev {
                    Theme::accent()
                } else if develop_target.is_some() {
                    Theme::text_muted()
                } else {
                    Theme::text_faint()
                })
                .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(target) = develop_target.clone() {
                        this.open_in_develop(target, None, cx);
                    }
                }))
                .child(div().text_size(px(11.0)).child("DEV")),
        )
        .child(div().flex_1())
        // Prefs button
        .child(
            div()
                .id("spine-prefs")
                .w(px(48.0))
                .h(px(36.0))
                .rounded(px(8.0))
                .text_color(Theme::text_muted())
                .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_size(px(11.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.preferences_open = true;
                    cx.notify();
                }))
                .child("Prefs"),
        )
}

pub fn render_preferences_dialog(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> impl IntoElement {
    let settings = app.view_settings.clone();
    let entity = cx.entity().clone();
    let e_close = entity.clone();

    let content = div()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(20.0))
                .py(px(14.0))
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(Theme::text())
                        .child("Preferences"),
                )
                .child(
                    secondary_button("prefs-close-btn", "Done").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.preferences_open = false;
                            cx.notify();
                        },
                    )),
                ),
        )
        .child(
            div()
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(16.0))
                // Library section
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(Theme::text_dim())
                                .child("LIBRARY"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(Theme::text_muted())
                                        .child("Grid layout"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.0))
                                        .child(
                                            ghost_button(
                                                "prefs-grid-dyn",
                                                "Dynamic grid",
                                                settings.view_mode == "dynamic",
                                            )
                                            .on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.view_settings.view_mode = "dynamic".into();
                                                    this.persist_view_settings();
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                        .child(
                                            ghost_button(
                                                "prefs-grid-sq",
                                                "Square grid",
                                                settings.view_mode == "grid",
                                            )
                                            .on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.view_settings.view_mode = "grid".into();
                                                    this.persist_view_settings();
                                                    cx.notify();
                                                }),
                                            ),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(Theme::text_muted())
                                        .child(format!("Thumbnail size ({}px)", settings.thumb_size)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.0))
                                        .child(
                                            secondary_button("prefs-thumb-dec", "−").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.view_settings.thumb_size =
                                                        this.view_settings.thumb_size.saturating_sub(20).max(120);
                                                    this.persist_view_settings();
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                        .child(
                                            secondary_button("prefs-thumb-inc", "+").on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.view_settings.thumb_size =
                                                        (this.view_settings.thumb_size + 20).min(320);
                                                    this.persist_view_settings();
                                                    cx.notify();
                                                }),
                                            ),
                                        ),
                                ),
                        )
                        .child({
                            let e = entity.clone();
                            checkbox_row(
                                "prefs-auto-adv",
                                "Auto-advance after rating or flagging",
                                settings.auto_advance,
                                move |checked, _, cx| {
                                    e.update(cx, |this, cx| {
                                        this.view_settings.auto_advance = checked;
                                        this.persist_view_settings();
                                        cx.notify();
                                    });
                                },
                            )
                        }),
                )
                .child(divider_h())
                // Workspace section
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(Theme::text_dim())
                                .child("WORKSPACE"),
                        )
                        .child({
                            let e = entity.clone();
                            checkbox_row(
                                "prefs-filmstrip",
                                "Show filmstrip in Develop",
                                settings.show_filmstrip,
                                move |checked, _, cx| {
                                    e.update(cx, |this, cx| {
                                        this.view_settings.show_filmstrip = checked;
                                        this.persist_view_settings();
                                        cx.notify();
                                    });
                                },
                            )
                        })
                        .child({
                            let e = entity.clone();
                            checkbox_row(
                                "prefs-linked-compare",
                                "Link Compare zoom and pan",
                                settings.linked_compare,
                                move |checked, _, cx| {
                                    e.update(cx, |this, cx| {
                                        this.view_settings.linked_compare = checked;
                                        this.persist_view_settings();
                                        cx.notify();
                                    });
                                },
                            )
                        })
                        .child({
                            let e = entity.clone();
                            checkbox_row(
                                "prefs-experimental",
                                "Enable experimental tools (Prototype Depth, Denoise, Super Resolution)",
                                settings.experimental_tools,
                                move |checked, _, cx| {
                                    e.update(cx, |this, cx| {
                                        this.view_settings.experimental_tools = checked;
                                        this.persist_view_settings();
                                        cx.notify();
                                    });
                                },
                            )
                        }),
                )
                .child(divider_h())
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(Theme::text_faint())
                        .child("Renderer: Native GPUI + wgpu (Vulkan/Metal) — zero WebView overhead."),
                ),
        );

    modal_backdrop(
        "prefs-backdrop",
        560.0,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.preferences_open = false;
                cx.notify();
            });
        },
        content,
    )
}

pub fn render_job_drawer(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Option<Div> {
    if !app.view_settings.experimental_tools && app.prototype_jobs.is_empty() {
        return None;
    }
    let count = app.prototype_jobs.len();
    let expanded = app.job_drawer_open;

    Some(
        div()
            .absolute()
            .right(px(12.0))
            .bottom(px(12.0))
            .w(px(340.0))
            .rounded(px(8.0))
            .bg(Theme::panel_raised())
            .border_1()
            .border_color(Theme::border())
            .shadow_lg()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("job-drawer-toggle")
                    .px(px(12.0))
                    .py(px(8.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.job_drawer_open = !this.job_drawer_open;
                        if this.job_drawer_open {
                            this.refresh_prototype_jobs(cx);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(Theme::text())
                            .child(format!("Background Jobs ({count})")),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(Theme::text_dim())
                            .child(if expanded { "▾" } else { "▸" }),
                    ),
            )
            .when(expanded, |el| {
                el.child(divider_h()).child(
                    div()
                        .p(px(10.0))
                        .max_h(px(220.0))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .children(if app.prototype_jobs.is_empty() {
                            vec![
                                div()
                                    .text_size(px(11.0))
                                    .text_color(Theme::text_faint())
                                    .child("No active prototype jobs.")
                                    .into_any_element(),
                            ]
                        } else {
                            app.prototype_jobs
                                .iter()
                                .take(8)
                                .map(|job| {
                                    let kind = job["kind"].as_str().unwrap_or("job");
                                    let state = job["state"].as_str().unwrap_or("running");
                                    div()
                                        .px(px(8.0))
                                        .py(px(6.0))
                                        .rounded(px(5.0))
                                        .bg(Theme::panel())
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .text_size(px(11.0))
                                        .child(div().text_color(Theme::text()).child(kind.to_owned()))
                                        .child(
                                            div()
                                                .text_color(Theme::text_muted())
                                                .child(state.to_owned()),
                                        )
                                        .into_any_element()
                                })
                                .collect()
                        }),
                )
            }),
    )
}

impl Render for DarkroomApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.printed_first_frame {
            self.printed_first_frame = true;
            if std::env::var_os("DARKROOM_PRINT_READY").is_some() {
                println!("DARKROOM_FIRST_FRAME");
            }
        }
        if !self.printed_catalog_ready && !self.entries.is_empty() {
            self.printed_catalog_ready = true;
            if std::env::var_os("DARKROOM_PRINT_READY").is_some() {
                println!("DARKROOM_CATALOG_READY {}", self.entries.len());
            }
        }
        for old_img in self.pending_drop_images.drain(..) {
            let _ = window.drop_image(old_img);
        }
        let route_view = match &self.route {
            AppRoute::Library => crate::views::library::render_library_view(self, window, cx)
                .into_any_element(),
            AppRoute::Develop { .. } => {
                crate::views::develop::viewer::render_develop_view(self, window, cx)
                    .into_any_element()
            }
            AppRoute::Compare { .. } => {
                crate::views::compare::render_compare_view(self, window, cx).into_any_element()
            }
        };

        div()
            .id("darkroom-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(Theme::toolbar())
            .text_color(Theme::text())
            .text_size(px(13.0))
            .relative()
            .flex()
            .overflow_hidden()
            // Global action handlers
            .on_action(cx.listener(|this, _: &QuitApp, _, cx| {
                this.backend.shutdown();
                cx.quit();
            }))
            .on_action(cx.listener(|this, _: &OpenPreferences, _, cx| {
                this.preferences_open = !this.preferences_open;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ImportFolder, _, cx| {
                this.create_or_add_folder_dialog(cx);
            }))
            .on_action(cx.listener(|this, _: &ManageCatalogs, _, cx| {
                this.open_catalog_manager(cx);
            }))
            .on_action(cx.listener(|this, _: &OpenExport, _, cx| {
                let targets = this.active_curation_targets();
                if !targets.is_empty() {
                    this.open_export_dialog(targets, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &GoLibrary, _, cx| {
                this.route = AppRoute::Library;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenDevelop, _, cx| {
                if let Some(target) = this
                    .selected_entry_id
                    .clone()
                    .or_else(|| this.query_result.viewer_entry_ids.first().cloned())
                {
                    this.open_in_develop(target, None, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &CompareSelected, _, cx| {
                if this.selected_entry_ids.len() == 2 {
                    let cand = this.selected_entry_ids[0].clone();
                    let sel = this.selected_entry_ids[1].clone();
                    let order = this.query_result.viewer_entry_ids.clone();
                    this.open_compare(sel, cand, order, ComparePane::Candidate, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                this.focus_search(window, cx);
            }))
            // Curation actions
            .on_action(cx.listener(|this, _: &FlagPick, _, cx| {
                if !this.has_blocking_overlay() {
                    let t = this.active_curation_targets();
                    this.apply_curation_patch(t, Some("pick"), None, None, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FlagReject, _, cx| {
                if !this.has_blocking_overlay() {
                    let t = this.active_curation_targets();
                    this.apply_curation_patch(t, Some("reject"), None, None, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FlagClear, _, cx| {
                if !this.has_blocking_overlay() {
                    let t = this.active_curation_targets();
                    this.apply_curation_patch(t, Some("none"), None, None, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Rate0, _, cx| {
                if !this.has_blocking_overlay() {
                    let t = this.active_curation_targets();
                    this.apply_curation_patch(t, None, Some(0), None, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Rate1, _, cx| {
                if !this.has_blocking_overlay() {
                    let t = this.active_curation_targets();
                    this.apply_curation_patch(t, None, Some(1), None, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Rate2, _, cx| {
                if !this.has_blocking_overlay() {
                    let t = this.active_curation_targets();
                    this.apply_curation_patch(t, None, Some(2), None, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Rate3, _, cx| {
                if !this.has_blocking_overlay() {
                    let t = this.active_curation_targets();
                    this.apply_curation_patch(t, None, Some(3), None, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Rate4, _, cx| {
                if !this.has_blocking_overlay() {
                    let t = this.active_curation_targets();
                    this.apply_curation_patch(t, None, Some(4), None, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Rate5, _, cx| {
                if !this.has_blocking_overlay() {
                    let t = this.active_curation_targets();
                    this.apply_curation_patch(t, None, Some(5), None, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &LabelRed, _, cx| {
                if !this.has_blocking_overlay() {
                    this.toggle_color_label("red", cx);
                }
            }))
            .on_action(cx.listener(|this, _: &LabelYellow, _, cx| {
                if !this.has_blocking_overlay() {
                    this.toggle_color_label("yellow", cx);
                }
            }))
            .on_action(cx.listener(|this, _: &LabelGreen, _, cx| {
                if !this.has_blocking_overlay() {
                    this.toggle_color_label("green", cx);
                }
            }))
            .on_action(cx.listener(|this, _: &LabelBlue, _, cx| {
                if !this.has_blocking_overlay() {
                    this.toggle_color_label("blue", cx);
                }
            }))
            .on_action(cx.listener(|this, _: &LabelPurple, _, cx| {
                if !this.has_blocking_overlay() {
                    this.toggle_color_label("purple", cx);
                }
            }))
            // Navigation
            .on_action(cx.listener(|this, _: &NavLeft, _, cx| {
                if !this.has_blocking_overlay() {
                    this.navigate_relative(-1, false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NavRight, _, cx| {
                if !this.has_blocking_overlay() {
                    this.navigate_relative(1, false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NavUp, _, cx| {
                if !this.has_blocking_overlay() {
                    let step = -(this.last_grid_columns.max(1) as isize);
                    this.navigate_relative(step, false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NavDown, _, cx| {
                if !this.has_blocking_overlay() {
                    let step = this.last_grid_columns.max(1) as isize;
                    this.navigate_relative(step, false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NavShiftLeft, _, cx| {
                if !this.has_blocking_overlay() {
                    this.navigate_relative(-1, true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NavShiftRight, _, cx| {
                if !this.has_blocking_overlay() {
                    this.navigate_relative(1, true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &NavConfirm, _, cx| {
                if !this.has_blocking_overlay() {
                    match &this.route {
                        AppRoute::Library => {
                            if let Some(id) = this.selected_entry_id.clone() {
                                this.open_in_develop(id, None, cx);
                            }
                        }
                        AppRoute::Develop { .. } => {
                            if this.develop.panel_mode == DevelopPanelMode::Masking {
                                this.develop.canvas_tool = CanvasTool::None;
                                this.develop.panel_mode = DevelopPanelMode::Edit;
                                cx.notify();
                            }
                        }
                        AppRoute::Compare { .. } => {}
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &EscapeAction, _, cx| {
                if this.close_top_overlay(cx) {
                    return;
                }
                match &this.route {
                    AppRoute::Library => {
                        this.clear_selection(cx);
                    }
                    AppRoute::Develop { .. } => {
                        if this.develop.canvas_tool != CanvasTool::None {
                            this.develop.canvas_tool = CanvasTool::None;
                            cx.notify();
                        } else if matches!(
                            this.develop.panel_mode,
                            DevelopPanelMode::Crop
                                | DevelopPanelMode::Masking
                                | DevelopPanelMode::Cleanup
                        ) {
                            this.develop.panel_mode = DevelopPanelMode::Edit;
                            cx.notify();
                        } else {
                            this.route = AppRoute::Library;
                            cx.notify();
                        }
                    }
                    AppRoute::Compare { .. } => {
                        this.route = AppRoute::Library;
                        cx.notify();
                    }
                }
            }))
            // Library shortcuts
            .on_action(cx.listener(|this, _: &AddToAlbumOrTarget, _, cx| {
                if this.route == AppRoute::Library && !this.selected_entry_ids.is_empty() {
                    if let Some(target_id) = this.workspace.target_album_id.clone() {
                        let ids = this.selected_entry_ids.clone();
                        this.add_entries_to_album(&target_id, &ids, cx);
                    } else {
                        this.album_picker_open = true;
                        cx.notify();
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &OpenAlbumPicker, _, cx| {
                if this.route == AppRoute::Library && !this.selected_entry_ids.is_empty() {
                    this.album_picker_open = true;
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleQuickCollection, _, cx| {
                if !this.selected_entry_ids.is_empty() {
                    let ids = this.selected_entry_ids.clone();
                    this.toggle_quick_collection(&ids, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &OpenRemovePopup, _, cx| {
                if this.route == AppRoute::Library && !this.selected_entry_ids.is_empty() {
                    this.remove_popup_open = true;
                    cx.notify();
                }
            }))
            // View shortcuts
            .on_action(cx.listener(|this, _: &GridDynamic, _, cx| {
                this.view_settings.view_mode = "dynamic".into();
                this.persist_view_settings();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &GridSquare, _, cx| {
                this.view_settings.view_mode = "grid".into();
                this.persist_view_settings();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ThumbsSmaller, _, cx| {
                this.view_settings.thumb_size =
                    this.view_settings.thumb_size.saturating_sub(20).max(120);
                this.persist_view_settings();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ThumbsLarger, _, cx| {
                this.view_settings.thumb_size = (this.view_settings.thumb_size + 20).min(320);
                this.persist_view_settings();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SortName, _, cx| {
                this.view_settings.sort = "name".into();
                this.persist_view_settings();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SortDate, _, cx| {
                this.view_settings.sort = "date".into();
                this.persist_view_settings();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SortRating, _, cx| {
                this.view_settings.sort = "rating".into();
                this.persist_view_settings();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SortPick, _, cx| {
                this.view_settings.sort = "pick".into();
                this.persist_view_settings();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SortAsc, _, cx| {
                this.view_settings.sort_direction = "ascending".into();
                this.persist_view_settings();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &SortDesc, _, cx| {
                this.view_settings.sort_direction = "descending".into();
                this.persist_view_settings();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleAutoAdvance, _, cx| {
                this.view_settings.auto_advance = !this.view_settings.auto_advance;
                this.persist_view_settings();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleFilmstrip, _, cx| {
                this.view_settings.show_filmstrip = !this.view_settings.show_filmstrip;
                this.persist_view_settings();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleLinkedCompare, _, cx| {
                this.view_settings.linked_compare = !this.view_settings.linked_compare;
                this.persist_view_settings();
                cx.notify();
            }))
            // Develop shortcuts
            .on_action(cx.listener(|this, _: &UndoEdit, _, cx| {
                if matches!(this.route, AppRoute::Develop { .. }) {
                    this.undo_develop(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &RedoEdit, _, cx| {
                if matches!(this.route, AppRoute::Develop { .. }) {
                    this.redo_develop(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| {
                if matches!(this.route, AppRoute::Develop { .. }) {
                    this.develop.zoom = (this.develop.zoom * 1.25).min(8.0);
                    if this.develop.zoom > 1.05 {
                        this.schedule_detail_tiles(cx);
                    }
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| {
                if matches!(this.route, AppRoute::Develop { .. }) {
                    this.develop.zoom = (this.develop.zoom / 1.25).max(1.0);
                    if this.develop.zoom <= 1.01 {
                        this.develop.zoom = 1.0;
                        this.develop.pan = (0.0, 0.0);
                    }
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleBefore, _, cx| {
                if matches!(this.route, AppRoute::Develop { .. }) {
                    this.develop.show_before = !this.develop.show_before;
                    this.develop.detail_tiles.clear();
                    this.schedule_develop_render(false, cx);
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &ToolMaskBrush, _, cx| {
                if matches!(this.route, AppRoute::Develop { .. }) {
                    this.develop.panel_mode = DevelopPanelMode::Masking;
                    this.develop.mask_overlay_visible = true;
                    this.develop.canvas_tool = CanvasTool::MaskBrush;
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &ToolMaskLinear, _, cx| {
                if matches!(this.route, AppRoute::Develop { .. }) {
                    this.develop.panel_mode = DevelopPanelMode::Masking;
                    this.develop.mask_overlay_visible = true;
                    this.develop.canvas_tool = CanvasTool::MaskLinear;
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &ToolMaskRadial, _, cx| {
                if matches!(this.route, AppRoute::Develop { .. }) {
                    this.develop.panel_mode = DevelopPanelMode::Masking;
                    this.develop.mask_overlay_visible = true;
                    this.develop.canvas_tool = CanvasTool::MaskRadial;
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleMaskOverlay, _, cx| {
                if matches!(this.route, AppRoute::Develop { .. })
                    && this.develop.panel_mode == DevelopPanelMode::Masking
                {
                    this.develop.mask_overlay_visible = !this.develop.mask_overlay_visible;
                    cx.notify();
                }
            }))
            // Left ModuleSpine + Active Route
            .child(render_module_spine(self, cx))
            .child(div().flex_1().min_w_0().h_full().flex().child(route_view))
            // Global overlays / dialogs
            .when(self.preferences_open, |el| {
                el.child(render_preferences_dialog(self, cx))
            })
            .when(self.catalog_manager_open, |el| {
                el.child(crate::views::catalog_manager::render_catalog_manager(
                    self, cx,
                ))
            })
            .when(self.export_modal.is_some(), |el| {
                el.child(crate::views::export_dialog::render_export_dialog(self, cx))
            })
            .when(self.batch_drawer_open, |el| {
                el.child(crate::views::develop::side_panels::render_batch_drawer(
                    self, cx,
                ))
            })
            .when(self.album_picker_open, |el| {
                el.child(crate::views::library::dialogs::render_album_picker(
                    self, cx,
                ))
            })
            .when(self.remove_popup_open, |el| {
                el.child(crate::views::library::dialogs::render_remove_popup(
                    self, cx,
                ))
            })
            .when(self.delete_disk_confirm_open, |el| {
                el.child(crate::views::library::dialogs::render_delete_disk_confirm(
                    self, cx,
                ))
            })
            .when(self.metadata_batch_open, |el| {
                el.child(crate::views::library::dialogs::render_metadata_batch_dialog(
                    self, cx,
                ))
            })
            .when(self.smart_album_editor_open, |el| {
                el.child(crate::views::library::dialogs::render_smart_album_editor(
                    self, cx,
                ))
            })
            .when_some(self.context_menu.clone(), |el, menu| {
                el.child(crate::views::library::dialogs::render_context_menu(
                    self, &menu, cx,
                ))
            })
            .when_some(render_job_drawer(self, cx), |el, drawer| el.child(drawer))
    }
}
