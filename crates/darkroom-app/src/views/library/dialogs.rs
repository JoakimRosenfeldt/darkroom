use darkroom_engine::library_query::CatalogView;
use gpui::{Context, IntoElement, MouseButton, div, prelude::*, px};
use serde_json::json;

use crate::state::app_state::{ContextMenuState, DarkroomApp};
use crate::ui::theme::{COLOR_LABELS, Theme};
use crate::ui::widgets::{
    danger_button, divider_h, ghost_button, modal_backdrop, primary_button, secondary_button,
};

pub fn render_context_menu(
    app: &DarkroomApp,
    menu: &ContextMenuState,
    cx: &mut Context<DarkroomApp>,
) -> impl IntoElement {
    let eid = menu.entry_id.clone();
    let sel = if app.selected_entry_ids.is_empty() {
        vec![eid.clone()]
    } else {
        app.selected_entry_ids.clone()
    };
    let is_archive = app.catalog_view == CatalogView::Archive;
    let x: f32 = menu.position.x.into();
    let y: f32 = menu.position.y.into();

    let eid_dev = eid.clone();
    let sel_exp = sel.clone();
    let sel_p = sel.clone();
    let sel_x = sel.clone();
    let sel_u = sel.clone();
    let sel_q = sel.clone();
    let sel_arch = sel.clone();
    let sel_rest = sel.clone();

    div()
        .id("ctx-menu-backdrop")
        .absolute()
        .inset_0()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.context_menu = None;
                cx.notify();
            }),
        )
        .child(
            div()
                .absolute()
                .left(px(x.min(1150.0)))
                .top(px(y.min(520.0)))
                .w(px(220.0))
                .rounded(px(8.0))
                .bg(Theme::panel_raised())
                .border_1()
                .border_color(Theme::border())
                .shadow_lg()
                .p(px(6.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .when(!is_archive, |el| {
                    el.child(
                        ghost_button("ctx-develop", "Open in Develop", false)
                            .justify_start()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.context_menu = None;
                                this.open_in_develop(eid_dev.clone(), None, cx);
                            })),
                    )
                    .child(
                        ghost_button("ctx-export", "Export selected…", false)
                            .justify_start()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.context_menu = None;
                                this.open_export_dialog(sel_exp.clone(), cx);
                            })),
                    )
                    .child(divider_h())
                    .child(
                        ghost_button("ctx-pick", "Pick (P)", false)
                            .justify_start()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.context_menu = None;
                                this.apply_curation_patch(sel_p.clone(), Some("pick"), None, None, cx);
                            })),
                    )
                    .child(
                        ghost_button("ctx-reject", "Reject (X)", false)
                            .justify_start()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.context_menu = None;
                                this.apply_curation_patch(sel_x.clone(), Some("reject"), None, None, cx);
                            })),
                    )
                    .child(
                        ghost_button("ctx-unflag", "Clear flag (U)", false)
                            .justify_start()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.context_menu = None;
                                this.apply_curation_patch(sel_u.clone(), Some("none"), None, None, cx);
                            })),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .children(COLOR_LABELS.into_iter().map(|lbl| {
                                div()
                                    .id(gpui::ElementId::Name(format!("ctx-lbl-{lbl}").into()))
                                    .w(px(14.0))
                                    .h(px(14.0))
                                    .rounded(px(3.0))
                                    .bg(Theme::color_label(lbl))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.context_menu = None;
                                        this.toggle_color_label(lbl, cx);
                                    }))
                            })),
                    )
                    .child(divider_h())
                    .child(
                        ghost_button("ctx-album", "Add to album… (B)", false)
                            .justify_start()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.context_menu = None;
                                this.album_picker_open = true;
                                cx.notify();
                            })),
                    )
                    .child(
                        ghost_button("ctx-quick", "Toggle Quick Collection (Q)", false)
                            .justify_start()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.context_menu = None;
                                this.toggle_quick_collection(&sel_q, cx);
                            })),
                    )
                    .when(sel.len() >= 2, |el| {
                        el.child(
                            ghost_button("ctx-stack", "Stack selected", false)
                                .justify_start()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.context_menu = None;
                                    this.stack_selected(cx);
                                })),
                        )
                    })
                    .child(divider_h())
                    .child(
                        ghost_button("ctx-archive", "Archive (remove from view)", false)
                            .justify_start()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.context_menu = None;
                                this.archive_entries(sel_arch.clone(), cx);
                            })),
                    )
                    .child(
                        ghost_button("ctx-trash", "Remove from disk…", false)
                            .justify_start()
                            .text_color(Theme::danger())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.context_menu = None;
                                this.delete_disk_confirm_open = true;
                                cx.notify();
                            })),
                    )
                })
                .when(is_archive, |el| {
                    el.child(
                        ghost_button("ctx-restore", "Restore to imported", false)
                            .justify_start()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.context_menu = None;
                                this.restore_archived_entries(sel_rest.clone(), cx);
                            })),
                    )
                    .child(
                        ghost_button("ctx-trash-arch", "Remove from disk…", false)
                            .justify_start()
                            .text_color(Theme::danger())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.context_menu = None;
                                this.delete_disk_confirm_open = true;
                                cx.notify();
                            })),
                    )
                }),
        )
}

pub fn render_album_picker(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let albums: Vec<(String, String, usize)> = app
        .workspace
        .collections
        .iter()
        .filter(|c| c.kind == "album")
        .map(|c| (c.id.clone(), c.name.clone(), c.entry_ids.len()))
        .collect();
    let sel = app.selected_entry_ids.clone();

    let content = div()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .text_size(px(14.0))
                .text_color(Theme::text())
                .child(format!("Add {} photo(s) to album", sel.len())),
        )
        .child(app.modal_name_input.clone())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .max_h(px(220.0))
                .children(albums.into_iter().map(|(id, name, count)| {
                    let s = sel.clone();
                    let aid = id.clone();
                    ghost_button(
                        gpui::ElementId::Name(format!("pick-alb-{id}").into()),
                        format!("{name} ({count})"),
                        false,
                    )
                    .justify_between()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.add_entries_to_album(&aid, &s, cx);
                        this.album_picker_open = false;
                        cx.notify();
                    }))
                })),
        )
        .child(divider_h())
        .child(
            div()
                .flex()
                .justify_between()
                .child(
                    primary_button("pick-alb-new", "Create & add").on_click(cx.listener(
                        |this, _, _, cx| {
                            let name = this.modal_name_input.read(cx).value().trim().to_owned();
                            let name = if name.is_empty() {
                                format!("Album {}", this.workspace.collections.len() + 1)
                            } else {
                                name
                            };
                            let id = this.create_collection("album", name, None, cx);
                            let ids = this.selected_entry_ids.clone();
                            this.add_entries_to_album(&id, &ids, cx);
                            this.modal_name_input.update(cx, |i, cx| i.clear(cx));
                            this.album_picker_open = false;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    secondary_button("pick-alb-cancel", "Cancel").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.album_picker_open = false;
                            cx.notify();
                        },
                    )),
                ),
        );

    modal_backdrop(
        "album-picker-backdrop",
        340.0,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.album_picker_open = false;
                cx.notify();
            });
        },
        content,
    )
}

pub fn render_remove_popup(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let sel = app.selected_entry_ids.clone();
    let is_archive = app.catalog_view == CatalogView::Archive;
    let sel_arch = sel.clone();
    let sel_rest = sel.clone();

    let content = div()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(14.0))
                .text_color(Theme::text())
                .child(format!("Remove {} photo(s)", sel.len())),
        )
        .when(!is_archive, |el| {
            el.child(
                secondary_button("rem-archive", "Remove from imported (Archive)").on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.remove_popup_open = false;
                        this.archive_entries(sel_arch.clone(), cx);
                    }),
                ),
            )
        })
        .when(is_archive, |el| {
            el.child(
                primary_button("rem-restore", "Restore to imported").on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.remove_popup_open = false;
                        this.restore_archived_entries(sel_rest.clone(), cx);
                    },
                )),
            )
        })
        .child(
            danger_button("rem-disk", "Move source file(s) to system Trash…").on_click(
                cx.listener(|this, _, _, cx| {
                    this.remove_popup_open = false;
                    this.delete_disk_confirm_open = true;
                    cx.notify();
                }),
            ),
        )
        .child(
            secondary_button("rem-cancel", "Cancel").on_click(cx.listener(|this, _, _, cx| {
                this.remove_popup_open = false;
                cx.notify();
            })),
        );

    modal_backdrop(
        "remove-popup-backdrop",
        340.0,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.remove_popup_open = false;
                cx.notify();
            });
        },
        content,
    )
}

pub fn render_delete_disk_confirm(
    app: &DarkroomApp,
    cx: &mut Context<DarkroomApp>,
) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let sel = app.selected_entry_ids.clone();
    let count = sel.len();

    let content = div()
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(14.0))
                .text_color(Theme::danger())
                .child(format!("Move {count} file(s) to Trash?")),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(Theme::text_muted())
                .child("This moves the selected source photo files from disk into your OS Trash and removes their catalog entries."),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    secondary_button("del-disk-cancel", "Cancel").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.delete_disk_confirm_open = false;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    danger_button("del-disk-confirm", "Move to Trash").on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.trash_entries_from_disk(sel.clone(), cx);
                        },
                    )),
                ),
        );

    modal_backdrop(
        "delete-disk-backdrop",
        360.0,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.delete_disk_confirm_open = false;
                cx.notify();
            });
        },
        content,
    )
}

pub fn render_metadata_batch_dialog(
    app: &DarkroomApp,
    cx: &mut Context<DarkroomApp>,
) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let count = app.selected_entry_ids.len();

    let content = div()
        .p(px(20.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(14.0))
                        .text_color(Theme::text())
                        .child(format!("Batch Edit Metadata ({count} selected)")),
                )
                .child(
                    secondary_button("mb-close", "Close").on_click(cx.listener(|this, _, _, cx| {
                        this.metadata_batch_open = false;
                        cx.notify();
                    })),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("Title"))
                .child(app.meta_title_input.clone())
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("Caption"))
                .child(app.meta_caption_input.clone())
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("Copyright"))
                .child(app.meta_copyright_input.clone())
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("Keywords"))
                .child(app.meta_keywords_input.clone()),
        )
        .child(divider_h())
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    secondary_button("mb-clear", "Clear form").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.meta_title_input.update(cx, |i, cx| i.clear(cx));
                            this.meta_caption_input.update(cx, |i, cx| i.clear(cx));
                            this.meta_copyright_input.update(cx, |i, cx| i.clear(cx));
                            this.meta_keywords_input.update(cx, |i, cx| i.clear(cx));
                        },
                    )),
                )
                .child(
                    primary_button("mb-apply", format!("Apply to {count}")).on_click(
                        cx.listener(|this, _, _, cx| {
                            let title = this.meta_title_input.read(cx).value().trim().to_owned();
                            let caption = this.meta_caption_input.read(cx).value().trim().to_owned();
                            let copyright =
                                this.meta_copyright_input.read(cx).value().trim().to_owned();
                            let kws: Vec<String> = this
                                .meta_keywords_input
                                .read(cx)
                                .value()
                                .split(',')
                                .map(|s| s.trim().to_owned())
                                .filter(|s| !s.is_empty())
                                .collect();
                            for eid in &this.selected_entry_ids {
                                let ov = this
                                    .workspace
                                    .metadata_overrides_by_entry_id
                                    .entry(eid.clone())
                                    .or_insert_with(|| json!({}));
                                if let Some(obj) = ov.as_object_mut() {
                                    if !title.is_empty() {
                                        obj.insert("title".into(), json!(title));
                                    }
                                    if !caption.is_empty() {
                                        obj.insert("caption".into(), json!(caption));
                                    }
                                    if !copyright.is_empty() {
                                        obj.insert("copyright".into(), json!(copyright));
                                    }
                                    if !kws.is_empty() {
                                        obj.insert("keywords".into(), json!(kws));
                                    }
                                }
                            }
                            this.recompute_library_query();
                            this.persist_workspace(cx);
                            this.metadata_batch_open = false;
                            cx.notify();
                        }),
                    ),
                ),
        );

    modal_backdrop(
        "metadata-batch-backdrop",
        560.0,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.metadata_batch_open = false;
                cx.notify();
            });
        },
        content,
    )
}

pub fn render_smart_album_editor(
    app: &DarkroomApp,
    cx: &mut Context<DarkroomApp>,
) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let field = app.smart_album_field.clone();
    let op = app.smart_album_op.clone();

    let content = div()
        .p(px(20.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(14.0))
                .text_color(Theme::text())
                .child("Create Smart Album"),
        )
        .child(
            div()
                .text_size(px(11.0))
                .text_color(Theme::text_dim())
                .child("Smart album name"),
        )
        .child(app.modal_name_input.clone())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("Rule field"))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(4.0))
                        .children(["rating", "pick", "edited", "format", "filename", "camera"].into_iter().map(|f| {
                            let f_owned = f.to_owned();
                            ghost_button(
                                gpui::ElementId::Name(format!("sa-f-{f}").into()),
                                f,
                                field == f,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.smart_album_field = f_owned.clone();
                                cx.notify();
                            }))
                        })),
                )
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("Operator"))
                .child(
                    div()
                        .flex()
                        .gap(px(4.0))
                        .children(["equals", "atLeast", "atMost", "contains", "missing"].into_iter().map(|o| {
                            let o_owned = o.to_owned();
                            ghost_button(
                                gpui::ElementId::Name(format!("sa-o-{o}").into()),
                                o,
                                op == o,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.smart_album_op = o_owned.clone();
                                cx.notify();
                            }))
                        })),
                )
                .child(div().text_size(px(11.0)).text_color(Theme::text_dim()).child("Value (quick presets)"))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(4.0))
                        .children(["3", "4", "5", "pick", "edited", "raw"].into_iter().map(|v| {
                            let v_owned = v.to_owned();
                            ghost_button(
                                gpui::ElementId::Name(format!("sa-v-{v}").into()),
                                v,
                                app.smart_album_value == v,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.smart_album_value = v_owned.clone();
                                cx.notify();
                            }))
                        })),
                ),
        )
        .child(divider_h())
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    secondary_button("sa-cancel", "Cancel").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.smart_album_editor_open = false;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    primary_button("sa-save", "Create Smart Album").on_click(cx.listener(
                        |this, _, _, cx| {
                            let name = this.modal_name_input.read(cx).value().trim().to_owned();
                            let name = if name.is_empty() {
                                format!("Smart ({} {} {})", this.smart_album_field, this.smart_album_op, this.smart_album_value)
                            } else {
                                name
                            };
                            let val_json = if let Ok(n) = this.smart_album_value.parse::<f64>() {
                                json!(n)
                            } else {
                                json!(this.smart_album_value)
                            };
                            let rule = json!({
                                "match": "all",
                                "rules": [{
                                    "field": this.smart_album_field,
                                    "operator": this.smart_album_op,
                                    "value": val_json,
                                }]
                            });
                            let id = this.create_collection("smart", name, Some(rule), cx);
                            this.catalog_view = CatalogView::Smart(id);
                            this.recompute_library_query();
                            this.modal_name_input.update(cx, |i, cx| i.clear(cx));
                            this.smart_album_editor_open = false;
                            cx.notify();
                        },
                    )),
                ),
        );

    modal_backdrop(
        "smart-album-backdrop",
        520.0,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.smart_album_editor_open = false;
                cx.notify();
            });
        },
        content,
    )
}
