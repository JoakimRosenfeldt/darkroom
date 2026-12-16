use gpui::{Context, Div, IntoElement, Window, div, prelude::*, px};
use serde_json::json;

use crate::state::actions::*;
use crate::state::app_state::{
    AppRoute, CanvasTool, ComparePane, DarkroomApp, DevelopPanelMode, PreferencesTab,
};
use crate::ui::icons::{IconName, icon};
use crate::ui::slider::thin_slider;
use crate::ui::theme::Theme;
use crate::ui::widgets::{
    divider_h, ghost_button, modal_backdrop, pref_toggle_row, primary_button,
};

pub fn render_module_spine(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let is_lib = matches!(app.route, AppRoute::Library);
    let is_dev = matches!(app.route, AppRoute::Develop { .. } | AppRoute::Compare { .. });
    let develop_target = app
        .selected_entry_id
        .clone()
        .or_else(|| app.query_result.viewer_entry_ids.first().cloned());
    let dev_enabled = develop_target.is_some();

    let mut dev_btn = div()
        .id("spine-dev")
        .w(px(44.0))
        .h(px(44.0))
        .rounded(px(10.0))
        .bg(if is_dev {
            Theme::selection()
        } else {
            Theme::panel()
        })
        .text_color(if is_dev {
            Theme::accent()
        } else if dev_enabled {
            Theme::text_dim()
        } else {
            Theme::text_faint()
        })
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(3.0))
        .child(icon(
            IconName::Sliders,
            16.0,
            if is_dev {
                Theme::accent()
            } else if dev_enabled {
                Theme::text_dim()
            } else {
                Theme::text_faint()
            },
        ))
        .child(div().text_size(px(9.0)).child("DEV"));

    if dev_enabled {
        dev_btn = dev_btn
            .cursor_pointer()
            .hover(|s| s.bg(Theme::panel_raised()).text_color(Theme::text()))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(target) = develop_target.clone() {
                    this.open_in_develop(target, None, cx);
                }
            }));
    } else {
        dev_btn = dev_btn.opacity(0.45);
    }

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
        .py(px(14.0))
        .gap(px(8.0))
        // Minimal 12x12 accent square logo mark inside 28x28 container (matching ModuleSpine.tsx)
        .child(
            div()
                .id("spine-logo")
                .w(px(28.0))
                .h(px(28.0))
                .mb(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.route = AppRoute::Library;
                    cx.notify();
                }))
                .child(div().w(px(12.0)).h(px(12.0)).rounded(px(3.0)).bg(Theme::accent())),
        )
        // LIB button
        .child(
            div()
                .id("spine-lib")
                .w(px(44.0))
                .h(px(44.0))
                .rounded(px(10.0))
                .bg(if is_lib {
                    Theme::selection()
                } else {
                    Theme::panel()
                })
                .text_color(if is_lib {
                    Theme::accent()
                } else {
                    Theme::text_dim()
                })
                .hover(|s| s.bg(Theme::panel_raised()).text_color(Theme::text()))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(3.0))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.route = AppRoute::Library;
                    cx.notify();
                }))
                .child(icon(
                    IconName::Grid,
                    16.0,
                    if is_lib {
                        Theme::accent()
                    } else {
                        Theme::text_dim()
                    },
                ))
                .child(div().text_size(px(9.0)).child("LIB")),
        )
        // DEV button
        .child(dev_btn)
        .child(div().flex_1())
        // Prefs button (56x44 rounded-10px with Gear SVG + 9px label)
        .child(
            div()
                .id("spine-prefs")
                .w(px(56.0))
                .h(px(44.0))
                .rounded(px(10.0))
                .text_color(Theme::text_dim())
                .hover(|s| s.bg(Theme::panel_raised()).text_color(Theme::text()))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(4.0))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.preferences_open = true;
                    this.load_export_prefs(cx);
                    cx.notify();
                }))
                .child(icon(IconName::Gear, 16.0, Theme::text_dim()))
                .child(div().text_size(px(9.0)).child("Prefs")),
        )
}

pub fn render_preferences_dialog(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> impl IntoElement {
    let settings = app.view_settings.clone();
    let tab = app.preferences_tab;
    let exp = app.export_prefs.clone();
    let entity = cx.entity().clone();
    let e_close = entity.clone();

    let tab_body = match tab {
        PreferencesTab::Library => {
            let e_size = entity.clone();
            let e_adv = entity.clone();
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(Theme::text())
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
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.view_settings.view_mode = "dynamic".into();
                                        this.persist_view_settings();
                                        cx.notify();
                                    })),
                                )
                                .child(
                                    ghost_button(
                                        "prefs-grid-sq",
                                        "Square grid",
                                        settings.view_mode == "grid",
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.view_settings.view_mode = "grid".into();
                                        this.persist_view_settings();
                                        cx.notify();
                                    })),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(Theme::text())
                                .child("Thumbnail size"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(thin_slider(
                                    "prefs-thumb-slider",
                                    150.0,
                                    settings.thumb_size as f64,
                                    120.0,
                                    320.0,
                                    20.0,
                                    false,
                                    move |v, _, cx| {
                                        e_size.update(cx, |this, cx| {
                                            this.view_settings.thumb_size = v.round() as u32;
                                            this.persist_view_settings();
                                            cx.notify();
                                        });
                                    },
                                ))
                                .child(
                                    div()
                                        .w(px(48.0))
                                        .flex()
                                        .justify_end()
                                        .font_family(Theme::mono_font())
                                        .text_size(px(12.0))
                                        .text_color(Theme::text_muted())
                                        .child(format!("{}px", settings.thumb_size)),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(Theme::text())
                                .child("Sort photos by"),
                        )
                        .child(
                            div().flex().gap(px(4.0)).children(
                                [
                                    ("name", "File name"),
                                    ("date", "Capture date"),
                                    ("rating", "Rating"),
                                    ("pick", "Pick status"),
                                ]
                                .into_iter()
                                .map(|(key, lbl)| {
                                    ghost_button(
                                        gpui::ElementId::Name(format!("prefs-sort-{key}").into()),
                                        lbl,
                                        settings.sort == key,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.view_settings.sort = key.into();
                                        this.persist_view_settings();
                                        cx.notify();
                                    }))
                                }),
                            ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(Theme::text())
                                .child("Sort order"),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    ghost_button(
                                        "prefs-order-asc",
                                        "Ascending",
                                        settings.sort_direction == "asc",
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.view_settings.sort_direction = "asc".into();
                                        this.persist_view_settings();
                                        cx.notify();
                                    })),
                                )
                                .child(
                                    ghost_button(
                                        "prefs-order-desc",
                                        "Descending",
                                        settings.sort_direction == "desc",
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.view_settings.sort_direction = "desc".into();
                                        this.persist_view_settings();
                                        cx.notify();
                                    })),
                                ),
                        ),
                )
                .child(divider_h())
                .child(pref_toggle_row(
                    "prefs-auto-adv",
                    "Auto-advance",
                    "Move to the next photo after rating or flagging.",
                    settings.auto_advance,
                    false,
                    move |checked, _, cx| {
                        e_adv.update(cx, |this, cx| {
                            this.view_settings.auto_advance = checked;
                            this.persist_view_settings();
                            cx.notify();
                        });
                    },
                ))
        }
        PreferencesTab::Workspace => {
            let e_film = entity.clone();
            let e_cmp = entity.clone();
            let e_exp = entity.clone();
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(pref_toggle_row(
                    "prefs-filmstrip",
                    "Show filmstrip",
                    "Display photo thumbnails below the Develop canvas.",
                    settings.show_filmstrip,
                    false,
                    move |checked, _, cx| {
                        e_film.update(cx, |this, cx| {
                            this.view_settings.show_filmstrip = checked;
                            this.persist_view_settings();
                            cx.notify();
                        });
                    },
                ))
                .child(divider_h())
                .child(pref_toggle_row(
                    "prefs-linked-compare",
                    "Link Compare views",
                    "Move and zoom both photos together.",
                    settings.linked_compare,
                    false,
                    move |checked, _, cx| {
                        e_cmp.update(cx, |this, cx| {
                            this.view_settings.linked_compare = checked;
                            this.persist_view_settings();
                            cx.notify();
                        });
                    },
                ))
                .child(divider_h())
                .child(pref_toggle_row(
                    "prefs-experimental",
                    "Experimental tools",
                    "Show experimental controls in Develop.",
                    settings.experimental_tools,
                    false,
                    move |checked, _, cx| {
                        e_exp.update(cx, |this, cx| {
                            this.view_settings.experimental_tools = checked;
                            this.persist_view_settings();
                            cx.notify();
                        });
                    },
                ))
        }
        PreferencesTab::Export => {
            let supports_quality = matches!(exp.format.as_str(), "jpeg" | "webp" | "avif");
            let supports_lossless = exp.format == "webp";
            let quality_disabled = !supports_quality || (supports_lossless && exp.lossless);
            let e_qual = entity.clone();
            let e_ll = entity.clone();
            let e_gps = entity.clone();

            div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(Theme::text_dim())
                        .child("Used when opening Export. Export also remembers the options you use."),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(div().text_size(px(13.0)).text_color(Theme::text()).child("Format"))
                        .child(
                            div().flex().gap(px(4.0)).children(
                                [
                                    ("jpeg", "JPEG"),
                                    ("png", "PNG"),
                                    ("webp", "WebP"),
                                    ("avif", "AVIF"),
                                    ("tiff", "TIFF"),
                                ]
                                .into_iter()
                                .map(|(fmt, lbl)| {
                                    ghost_button(
                                        gpui::ElementId::Name(format!("pref-exp-fmt-{fmt}").into()),
                                        lbl,
                                        exp.format == fmt,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.export_prefs.format = fmt.into();
                                        this.export_prefs.lossless = false;
                                        this.export_prefs.quality = match fmt {
                                            "avif" => 80,
                                            _ => 90,
                                        };
                                        this.save_export_prefs(cx);
                                    }))
                                }),
                            ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(if quality_disabled {
                                    Theme::text_faint()
                                } else {
                                    Theme::text()
                                })
                                .child("Quality"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(thin_slider(
                                    "pref-exp-qual",
                                    160.0,
                                    exp.quality as f64,
                                    1.0,
                                    100.0,
                                    1.0,
                                    quality_disabled,
                                    move |v, _, cx| {
                                        e_qual.update(cx, |this, cx| {
                                            this.export_prefs.quality = v.round().clamp(1.0, 100.0) as u8;
                                            this.save_export_prefs(cx);
                                        });
                                    },
                                ))
                                .child(
                                    div()
                                        .w(px(28.0))
                                        .flex()
                                        .justify_end()
                                        .font_family(Theme::mono_font())
                                        .text_size(px(12.0))
                                        .text_color(Theme::text_muted())
                                        .child(format!("{}", exp.quality)),
                                ),
                        ),
                )
                .when(supports_lossless, |el| {
                    el.child(pref_toggle_row(
                        "pref-exp-lossless",
                        "Lossless compression",
                        "Encode WebP without lossy compression.",
                        exp.lossless,
                        false,
                        move |checked, _, cx| {
                            e_ll.update(cx, |this, cx| {
                                this.export_prefs.lossless = checked;
                                this.save_export_prefs(cx);
                            });
                        },
                    ))
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(div().text_size(px(13.0)).text_color(Theme::text()).child("Metadata"))
                        .child(
                            div().flex().gap(px(4.0)).children(
                                [
                                    ("all", "Camera & description"),
                                    ("copyright", "Copyright only"),
                                    ("none", "None"),
                                ]
                                .into_iter()
                                .map(|(m, lbl)| {
                                    ghost_button(
                                        gpui::ElementId::Name(format!("pref-exp-meta-{m}").into()),
                                        lbl,
                                        exp.metadata_mode == m,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.export_prefs.metadata_mode = m.into();
                                        this.save_export_prefs(cx);
                                    }))
                                }),
                            ),
                        ),
                )
                .child(pref_toggle_row(
                    "pref-exp-gps",
                    "Include GPS location",
                    "Preserve GPS coordinates when exporting full metadata.",
                    exp.include_location,
                    exp.metadata_mode != "all",
                    move |checked, _, cx| {
                        e_gps.update(cx, |this, cx| {
                            this.export_prefs.include_location = checked;
                            this.save_export_prefs(cx);
                        });
                    },
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(Theme::text())
                                .child("Existing files"),
                        )
                        .child(
                            div().flex().gap(px(4.0)).children(
                                [
                                    ("rename", "Rename (-2, -3…)"),
                                    ("skip", "Skip"),
                                    ("replace", "Replace"),
                                ]
                                .into_iter()
                                .map(|(c, lbl)| {
                                    ghost_button(
                                        gpui::ElementId::Name(format!("pref-exp-conf-{c}").into()),
                                        lbl,
                                        exp.conflict_policy == c,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.export_prefs.conflict_policy = c.into();
                                        this.save_export_prefs(cx);
                                    }))
                                }),
                            ),
                        ),
                )
                .when_some(app.export_prefs_status.clone(), |el, st| {
                    el.child(
                        div()
                            .text_size(px(11.0))
                            .text_color(if st.starts_with("Save failed") {
                                Theme::red_text()
                            } else {
                                Theme::text_dim()
                            })
                            .child(st),
                    )
                })
        }
    };

    let content = div()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(20.0))
                .pt(px(18.0))
                .pb(px(12.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(16.0))
                        .text_color(Theme::text())
                        .child("Preferences"),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(Theme::text_dim())
                        .child("Changes are saved automatically."),
                ),
        )
        .child(
            div()
                .px(px(20.0))
                .pb(px(10.0))
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .gap(px(6.0))
                .children(
                    [
                        (PreferencesTab::Library, "Library"),
                        (PreferencesTab::Workspace, "Workspace"),
                        (PreferencesTab::Export, "Export"),
                    ]
                    .into_iter()
                    .map(|(t, lbl)| {
                        ghost_button(
                            gpui::ElementId::Name(format!("prefs-tab-{lbl}").into()),
                            lbl,
                            tab == t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.preferences_tab = t;
                            if t == PreferencesTab::Export {
                                this.load_export_prefs(cx);
                            }
                            cx.notify();
                        }))
                    }),
                ),
        )
        .child(div().p(px(20.0)).child(tab_body))
        .child(
            div()
                .px(px(20.0))
                .py(px(12.0))
                .border_t_1()
                .border_color(Theme::border_subtle())
                .flex()
                .justify_end()
                .child(primary_button("prefs-done", "Done").on_click(cx.listener(
                    |this, _, _, cx| {
                        this.preferences_open = false;
                        cx.notify();
                    },
                ))),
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
    let visible_jobs: Vec<&serde_json::Value> = app
        .prototype_jobs
        .iter()
        .filter(|j| j["status"].as_str().unwrap_or("") != "discarded")
        .collect();
    if !app.view_settings.experimental_tools && visible_jobs.is_empty() {
        return None;
    }
    let count = visible_jobs.len();
    let expanded = app.job_drawer_open;

    Some(
        div()
            .absolute()
            .right(px(12.0))
            .bottom(px(12.0))
            .w(px(360.0))
            .rounded(px(10.0))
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
                            .child(format!("Prototype Jobs ({count})")),
                    )
                    .child(icon(
                        if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronUp
                        },
                        12.0,
                        Theme::text_dim(),
                    )),
            )
            .when(expanded, |el| {
                el.child(divider_h()).child(
                    div()
                        .id("job-drawer-scroll")
                        .p(px(10.0))
                        .max_h(px(280.0))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .children(if visible_jobs.is_empty() {
                            vec![
                                div()
                                    .text_size(px(11.0))
                                    .text_color(Theme::text_faint())
                                    .child("No active prototype jobs.")
                                    .into_any_element(),
                            ]
                        } else {
                            visible_jobs
                                .into_iter()
                                .enumerate()
                                .map(|(idx, job)| {
                                    let job_id = job["jobId"].as_str().unwrap_or("").to_owned();
                                    let entry_id = job["entryId"].as_str().unwrap_or("").to_owned();
                                    let kind = job["kind"].as_str().unwrap_or("job").to_owned();
                                    let status = job["status"]
                                        .as_str()
                                        .or_else(|| job["state"].as_str())
                                        .unwrap_or("running")
                                        .to_owned();
                                    let progress = job["progress"].as_f64();
                                    let reason = job["errorMessage"]
                                        .as_str()
                                        .or_else(|| job["reason"].as_str())
                                        .map(str::to_owned);
                                    let is_active = matches!(status.as_str(), "queued" | "running");
                                    let status_label = if let Some(p) = progress.filter(|_| is_active) {
                                        format!("{status}: {:.0}%", (p * 100.0).clamp(0.0, 100.0))
                                    } else {
                                        status.clone()
                                    };
                                    let jid_cancel = job_id.clone();
                                    let jid_discard = job_id.clone();
                                    let eid_open = entry_id.clone();

                                    div()
                                        .p(px(8.0))
                                        .rounded(px(6.0))
                                        .bg(Theme::panel())
                                        .border_1()
                                        .border_color(Theme::border_subtle())
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .text_size(px(11.0))
                                                .child(div().text_color(Theme::text()).child(kind))
                                                .child(
                                                    div()
                                                        .font_family(Theme::mono_font())
                                                        .text_size(px(10.0))
                                                        .text_color(if status == "failed" {
                                                            Theme::red_text()
                                                        } else if status == "accepted" || status == "completed" {
                                                            Theme::emerald_text()
                                                        } else {
                                                            Theme::accent()
                                                        })
                                                        .child(status_label),
                                                ),
                                        )
                                        .when_some(reason, |el, r| {
                                            el.child(
                                                div()
                                                    .text_size(px(10.0))
                                                    .text_color(Theme::text_dim())
                                                    .child(r),
                                            )
                                        })
                                        .child(
                                            div()
                                                .flex()
                                                .gap(px(6.0))
                                                .pt(px(2.0))
                                                .when(!eid_open.is_empty(), |el| {
                                                    el.child(
                                                        ghost_button(
                                                            gpui::ElementId::Name(format!("job-open-{idx}").into()),
                                                            "Open Develop",
                                                            false,
                                                        )
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.open_in_develop(eid_open.clone(), None, cx);
                                                        })),
                                                    )
                                                })
                                                .when(is_active && !jid_cancel.is_empty(), |el| {
                                                    el.child(
                                                        ghost_button(
                                                            gpui::ElementId::Name(format!("job-cancel-{idx}").into()),
                                                            "Cancel",
                                                            false,
                                                        )
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            let b = this.backend.clone();
                                                            let rt = this.tokio_rt.clone();
                                                            let jid = jid_cancel.clone();
                                                            cx.spawn(async move |this, cx| {
                                                                let _ = rt.spawn(async move {
                                                                    b.invoke("darkroom:develop-jobs-cancel", json!([jid])).await
                                                                }).await;
                                                                let _ = this.update(cx, |app, cx| {
                                                                    app.refresh_prototype_jobs(cx);
                                                                });
                                                            })
                                                            .detach();
                                                        })),
                                                    )
                                                })
                                                .when(!is_active && !jid_discard.is_empty(), |el| {
                                                    el.child(
                                                        ghost_button(
                                                            gpui::ElementId::Name(format!("job-discard-{idx}").into()),
                                                            "Discard",
                                                            false,
                                                        )
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            let b = this.backend.clone();
                                                            let rt = this.tokio_rt.clone();
                                                            let jid = jid_discard.clone();
                                                            cx.spawn(async move |this, cx| {
                                                                let _ = rt.spawn(async move {
                                                                    b.invoke("darkroom:develop-jobs-discard", json!([jid])).await
                                                                }).await;
                                                                let _ = this.update(cx, |app, cx| {
                                                                    app.refresh_prototype_jobs(cx);
                                                                });
                                                            })
                                                            .detach();
                                                        })),
                                                    )
                                                }),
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
            // Hold `\` to preview neutral Before in Develop (matches DevelopCanvas.tsx)
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| {
                if !this.has_blocking_overlay()
                    && matches!(this.route, AppRoute::Develop { .. })
                    && ev.keystroke.key == "\\"
                    && !ev.keystroke.modifiers.platform
                    && !ev.keystroke.modifiers.control
                    && !this.develop.show_before
                {
                    this.develop.show_before = true;
                    if this.develop.before_image.is_none() {
                        this.schedule_before_preview_render(cx);
                    }
                    cx.notify();
                }
            }))
            .on_key_up(cx.listener(|this, ev: &gpui::KeyUpEvent, _, cx| {
                if matches!(this.route, AppRoute::Develop { .. })
                    && ev.keystroke.key == "\\"
                    && this.develop.show_before
                {
                    this.develop.show_before = false;
                    cx.notify();
                }
            }))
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
                    this.step_develop_zoom(1.0, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| {
                if matches!(this.route, AppRoute::Develop { .. }) {
                    this.step_develop_zoom(-1.0, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ZoomFit, _, cx| {
                if matches!(this.route, AppRoute::Develop { .. }) {
                    this.fit_develop_zoom(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ZoomActual, _, cx| {
                if matches!(this.route, AppRoute::Develop { .. }) {
                    this.actual_develop_zoom(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleBefore, _, cx| {
                if matches!(this.route, AppRoute::Develop { .. }) {
                    this.develop.show_before = !this.develop.show_before;
                    if this.develop.show_before && this.develop.before_image.is_none() {
                        this.schedule_before_preview_render(cx);
                    }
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
            .when_some(self.delete_album_id.clone(), |el, aid| {
                el.child(crate::views::library::dialogs::render_delete_album_confirm(
                    self, &aid, cx,
                ))
            })
            .when_some(self.duplicate_confirm_group_id.clone(), |el, gkey| {
                el.child(crate::views::library::dialogs::render_duplicate_trash_confirm(
                    self, &gkey, cx,
                ))
            })
            .when(
                self.collection_rename_id.is_some()
                    || self.new_collection_kind.is_some()
                    || self.keyword_rename_id.is_some()
                    || self.new_keyword_mode,
                |el| {
                    el.child(crate::views::library::dialogs::render_name_prompt_dialog(
                        self, cx,
                    ))
                },
            )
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
