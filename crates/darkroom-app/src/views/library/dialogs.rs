use std::collections::HashSet;

use darkroom_engine::library_query::{CatalogView, count_smart_rule_matches};
use gpui::{Context, IntoElement, MouseButton, div, prelude::*, px};
use serde_json::{Value, json};

use crate::state::app_state::{
    ContextMenuState, DarkroomApp, MetadataFieldMode, SmartRuleDraftRow,
};
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::{COLOR_LABELS, Theme};
use crate::ui::widgets::{
    danger_button, divider_h, ghost_button, modal_backdrop, outline_button, primary_button,
    top_modal_backdrop,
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
    let has_virtual = sel
        .iter()
        .any(|id| app.entry_by_id(id).is_some_and(|e| e.is_virtual()));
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
    let sel_vc_del = sel.clone();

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
                .top(px(y.min(480.0)))
                .w(px(230.0))
                .rounded(px(10.0))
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
                    .child(
                        ghost_button("ctx-meta", "Edit metadata…", false)
                            .justify_start()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.context_menu = None;
                                this.metadata_batch.status = None;
                                this.metadata_batch.error = None;
                                this.metadata_batch_open = true;
                                cx.notify();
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
                                this.modal_name_input.update(cx, |i, cx| i.clear(cx));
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
                    .when(has_virtual, |el| {
                        el.child(
                            ghost_button("ctx-del-vc", "Delete virtual copy", false)
                                .justify_start()
                                .text_color(Theme::amber_text())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.context_menu = None;
                                    this.delete_virtual_copies(&sel_vc_del, cx);
                                })),
                        )
                    })
                    .child(
                        ghost_button("ctx-archive", "Remove from imported (Archive)", false)
                            .justify_start()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.context_menu = None;
                                this.archive_entries(sel_arch.clone(), cx);
                            })),
                    )
                    .child(
                        ghost_button("ctx-remove-more", "Remove…", false)
                            .justify_start()
                            .text_color(Theme::red_text())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.context_menu = None;
                                this.remove_popup_open = true;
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
                            .text_color(Theme::red_text())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.context_menu = None;
                                this.delete_disk_confirm_open = true;
                                cx.notify();
                            })),
                    )
                }),
        )
}

fn collection_hierarchy_path(app: &DarkroomApp, parent_id: Option<&str>) -> Option<String> {
    let mut parts = Vec::new();
    let mut cur = parent_id;
    let mut guard = 0;
    while let Some(pid) = cur {
        guard += 1;
        if guard > 8 {
            break;
        }
        if let Some(parent) = app.workspace.collections.iter().find(|c| c.id == pid) {
            parts.push(parent.name.clone());
            cur = parent.parent_id.as_deref();
        } else {
            break;
        }
    }
    if parts.is_empty() {
        None
    } else {
        parts.reverse();
        Some(parts.join(" / "))
    }
}

/// Top-anchored 320px spotlight Album Picker matching `AlbumPickerPopup.tsx`.
pub fn render_album_picker(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let query = app.modal_name_input.read(cx).value().trim().to_owned();
    let query_lower = query.to_lowercase();
    let sel = app.selected_entry_ids.clone();

    let albums: Vec<(String, String, Option<String>, usize)> = app
        .workspace
        .collections
        .iter()
        .filter(|c| c.kind == "album")
        .filter(|c| {
            query_lower.is_empty() || c.name.to_lowercase().contains(&query_lower)
        })
        .map(|c| {
            (
                c.id.clone(),
                c.name.clone(),
                collection_hierarchy_path(app, c.parent_id.as_deref()),
                c.entry_ids.len(),
            )
        })
        .collect();

    let exact_match = !query_lower.is_empty()
        && app
            .workspace
            .collections
            .iter()
            .any(|c| c.kind == "album" && c.name.to_lowercase() == query_lower);

    let content = div()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(14.0))
                .pt(px(12.0))
                .pb(px(10.0))
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(Theme::text())
                                .child(format!(
                                    "Add {} {} to album",
                                    sel.len(),
                                    if sel.len() == 1 { "photo" } else { "photos" }
                                )),
                        )
                        .child(
                            ghost_button("pick-alb-x", "×", false).on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.album_picker_open = false;
                                    cx.notify();
                                },
                            )),
                        ),
                )
                .child(app.modal_name_input.clone()),
        )
        .child(
            div()
                .id("album-picker-list")
                .max_h(px(240.0))
                .overflow_y_scroll()
                .p(px(6.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children(albums.into_iter().map(|(id, name, path, count)| {
                    let s = sel.clone();
                    let aid = id.clone();
                    div()
                        .id(gpui::ElementId::Name(format!("pick-alb-{id}").into()))
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .hover(|st| st.bg(Theme::panel_hover()))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.add_entries_to_album(&aid, &s, cx);
                            this.modal_name_input.update(cx, |i, cx| i.clear(cx));
                            this.album_picker_open = false;
                            cx.notify();
                        }))
                        .child(icon(IconName::Album, 13.0, Theme::text_dim()).flex_shrink_0())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(Theme::text())
                                        .truncate()
                                        .child(name),
                                )
                                .when_some(path, |el, p| {
                                    el.child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(Theme::text_faint())
                                            .truncate()
                                            .child(p),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_family(Theme::mono_font())
                                .text_color(Theme::text_faint())
                                .child(count.to_string()),
                        )
                }))
                .when(!query.is_empty() && !exact_match, |el| {
                    let q_create = query.clone();
                    el.child(
                        div()
                            .id("pick-alb-create-query")
                            .px(px(8.0))
                            .py(px(7.0))
                            .rounded(px(6.0))
                            .bg(Theme::selection())
                            .hover(|st| st.bg(Theme::panel_hover()))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let id = this.create_collection("album", q_create.clone(), None, cx);
                                let ids = this.selected_entry_ids.clone();
                                this.add_entries_to_album(&id, &ids, cx);
                                this.modal_name_input.update(cx, |i, cx| i.clear(cx));
                                this.album_picker_open = false;
                                cx.notify();
                            }))
                            .child(icon(IconName::Plus, 13.0, Theme::accent()))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(Theme::accent())
                                    .truncate()
                                    .child(format!("Create “{query}”")),
                            ),
                    )
                }),
        )
        .child(
            div()
                .px(px(12.0))
                .py(px(8.0))
                .border_t_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(Theme::text_faint())
                        .child("Type to filter or create · Esc to close"),
                ),
        );

    top_modal_backdrop(
        "album-picker-backdrop",
        320.0,
        false,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.album_picker_open = false;
                cx.notify();
            });
        },
        content,
    )
}

fn remove_action_row(
    id: impl Into<gpui::ElementId>,
    ic: IconName,
    title: impl Into<String>,
    desc: impl Into<String>,
    danger: bool,
) -> gpui::Stateful<gpui::Div> {
    let title_col = if danger {
        Theme::red_text()
    } else {
        Theme::text()
    };
    let icon_col = if danger {
        Theme::red_text()
    } else {
        Theme::text_muted()
    };
    div()
        .id(id)
        .w_full()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(if danger {
            Theme::red_border()
        } else {
            Theme::border_subtle()
        })
        .bg(if danger {
            Theme::red_soft_bg()
        } else {
            Theme::panel()
        })
        .hover(|s| {
            if danger {
                s.bg(Theme::red_bg())
            } else {
                s.bg(Theme::panel_hover())
            }
        })
        .flex()
        .items_start()
        .gap(px(10.0))
        .cursor_pointer()
        .child(div().pt(px(2.0)).child(icon(ic, 14.0, icon_col)))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_size(px(12.0)).text_color(title_col).child(title.into()))
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(Theme::text_faint())
                        .child(desc.into()),
                ),
        )
}

/// Top-anchored 320px Remove popup matching `RemovePhotosPopup.tsx`.
pub fn render_remove_popup(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let sel = app.selected_entry_ids.clone();
    let is_archive = app.catalog_view == CatalogView::Archive;
    let active_album = match &app.catalog_view {
        CatalogView::Album(aid) => app
            .workspace
            .collections
            .iter()
            .find(|c| c.id == *aid && c.kind == "album")
            .map(|c| (c.id.clone(), c.name.clone())),
        _ => None,
    };
    let in_any_album = app.workspace.collections.iter().any(|c| {
        c.kind == "album" && sel.iter().any(|id| c.entry_ids.contains(id))
    });
    let virtual_count = sel
        .iter()
        .filter(|id| app.entry_by_id(id).is_some_and(|e| e.is_virtual()))
        .count();

    let sel_alb = sel.clone();
    let sel_all_alb = sel.clone();
    let sel_vc = sel.clone();
    let sel_arch = sel.clone();
    let sel_rest = sel.clone();

    let content = div()
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text())
                        .child(format!(
                            "Remove {} {}",
                            sel.len(),
                            if sel.len() == 1 { "photo" } else { "photos" }
                        )),
                )
                .child(
                    ghost_button("rem-close", "×", false).on_click(cx.listener(|this, _, _, cx| {
                        this.remove_popup_open = false;
                        cx.notify();
                    })),
                ),
        )
        .when_some(active_album, |el, (aid, aname)| {
            el.child(
                remove_action_row(
                    "rem-from-album",
                    IconName::Album,
                    format!("Remove from “{aname}”"),
                    "Keeps photos in the catalog and other albums.",
                    false,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_popup_open = false;
                    this.remove_entries_from_album(&aid, &sel_alb, cx);
                })),
            )
        })
        .when(in_any_album, |el| {
            el.child(
                remove_action_row(
                    "rem-all-albums",
                    IconName::Album,
                    "Remove from all albums",
                    "Removes album membership without archiving or deleting files.",
                    false,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_popup_open = false;
                    this.remove_entries_from_all_albums(&sel_all_alb, cx);
                })),
            )
        })
        .when(virtual_count > 0, |el| {
            el.child(
                remove_action_row(
                    "rem-virtual-copy",
                    IconName::Copy,
                    if virtual_count == 1 {
                        "Delete virtual copy".into()
                    } else {
                        format!("Delete {virtual_count} virtual copies")
                    },
                    "Removes virtual copy edits only; source files stay untouched.",
                    false,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_popup_open = false;
                    this.delete_virtual_copies(&sel_vc, cx);
                })),
            )
        })
        .when(!is_archive, |el| {
            el.child(
                remove_action_row(
                    "rem-archive",
                    IconName::Archive,
                    "Remove from imported",
                    "Moves photos to Archive. Originals stay untouched on disk.",
                    false,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_popup_open = false;
                    this.archive_entries(sel_arch.clone(), cx);
                })),
            )
        })
        .when(is_archive, |el| {
            el.child(
                remove_action_row(
                    "rem-restore",
                    IconName::Archive,
                    "Restore to imported",
                    "Returns archived photos back to your active Library views.",
                    false,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.remove_popup_open = false;
                    this.restore_archived_entries(sel_rest.clone(), cx);
                })),
            )
        })
        .child(
            remove_action_row(
                "rem-disk",
                IconName::Trash,
                "Remove from disk…",
                "Moves source files into the system Trash.",
                true,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.remove_popup_open = false;
                this.delete_disk_confirm_open = true;
                cx.notify();
            })),
        );

    top_modal_backdrop(
        "remove-popup-backdrop",
        320.0,
        false,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.remove_popup_open = false;
                cx.notify();
            });
        },
        content,
    )
}

/// Top-anchored 320px Delete Album/Collection confirmation modal matching `DeleteAlbumConfirm.tsx`.
pub fn render_delete_album_confirm(
    app: &DarkroomApp,
    album_id: &str,
    cx: &mut Context<DarkroomApp>,
) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let col = app.workspace.collections.iter().find(|c| c.id == album_id);
    let col_name = col
        .map(|c| c.name.clone())
        .unwrap_or_else(|| "collection".into());
    let is_set = col.is_some_and(|c| c.kind == "set");
    let aid = album_id.to_owned();

    let content = div()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(13.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(Theme::text())
                .child(format!("Delete “{col_name}”?")),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(Theme::text_muted())
                .child(if is_set {
                    "This removes the collection set and any nested albums inside it. Your photos remain safely in the catalog."
                } else {
                    "Your photos remain safely in the catalog and on disk."
                }),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    outline_button("del-alb-cancel", "Cancel").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.delete_album_id = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    danger_button("del-alb-confirm", "Delete").on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.delete_album_id = None;
                            this.delete_collection(&aid, cx);
                        },
                    )),
                ),
        );

    top_modal_backdrop(
        "delete-album-backdrop",
        320.0,
        false,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.delete_album_id = None;
                cx.notify();
            });
        },
        content,
    )
}

/// Top-anchored 320px red-bordered Delete from disk confirmation matching `DeleteFromDiskConfirm.tsx`.
pub fn render_delete_disk_confirm(
    app: &DarkroomApp,
    cx: &mut Context<DarkroomApp>,
) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let sel = app.selected_entry_ids.clone();

    // Count unique source assets & dependent entries (virtual copies sharing the same asset_id)
    let mut source_asset_ids: HashSet<String> = HashSet::new();
    for id in &sel {
        if let Some(entry) = app.entry_by_id(id) {
            let aid = if entry.asset_id.is_empty() {
                entry.id.clone()
            } else {
                entry.asset_id.clone()
            };
            source_asset_ids.insert(aid);
        }
    }
    let source_count = source_asset_ids.len().max(sel.len());
    let dependent_entries = app
        .entries
        .iter()
        .filter(|e| {
            let aid = if e.asset_id.is_empty() {
                e.id.as_str()
            } else {
                e.asset_id.as_str()
            };
            source_asset_ids.contains(aid) && e.is_virtual()
        })
        .count();

    let content = div()
        .p(px(16.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(Theme::red_border())
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(icon(IconName::Trash, 15.0, Theme::red_text()))
                .child(
                    div()
                        .text_size(px(13.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::red_text())
                        .child(format!(
                            "Move {} source {} to Trash?",
                            source_count,
                            if source_count == 1 { "file" } else { "files" }
                        )),
                ),
        )
        .child(
            div()
                .text_size(px(12.0))
                .text_color(Theme::text_muted())
                .child(if dependent_entries > 0 {
                    format!(
                        "This moves {source_count} source file(s) to the system Trash and also removes {dependent_entries} linked virtual copy edit entry(ies)."
                    )
                } else {
                    format!(
                        "This moves {source_count} source file(s) from disk into your OS Trash and removes their catalog entries."
                    )
                }),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    outline_button("del-disk-cancel", "Cancel").on_click(cx.listener(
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

    top_modal_backdrop(
        "delete-disk-backdrop",
        340.0,
        true,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.delete_disk_confirm_open = false;
                cx.notify();
            });
        },
        content,
    )
}

/// Top-anchored 320px modal for creating/renaming collections & keywords.
pub fn render_name_prompt_dialog(
    app: &DarkroomApp,
    cx: &mut Context<DarkroomApp>,
) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let (title, submit_label) = if let Some(cid) = &app.collection_rename_id {
        let cur = app
            .workspace
            .collections
            .iter()
            .find(|c| c.id == *cid)
            .map(|c| c.name.as_str())
            .unwrap_or("collection");
        (format!("Rename “{cur}”"), "Rename")
    } else if let Some(kind) = &app.new_collection_kind {
        let lbl = if kind == "set" {
            "New collection set"
        } else {
            "New album"
        };
        (lbl.to_owned(), "Create")
    } else if let Some(kid) = &app.keyword_rename_id {
        let cur = app
            .workspace
            .keywords
            .iter()
            .find(|k| k.id == *kid)
            .map(|k| k.name.as_str())
            .unwrap_or("keyword");
        (format!("Rename “{cur}”"), "Rename")
    } else {
        let lbl = if app.keyword_new_parent_id.is_some() {
            "New child keyword"
        } else {
            "New keyword"
        };
        (lbl.to_owned(), "Create")
    };

    let content = div()
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(Theme::text())
                .child(title),
        )
        .child(app.modal_name_input.clone())
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    outline_button("name-prompt-cancel", "Cancel").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.collection_rename_id = None;
                            this.new_collection_kind = None;
                            this.collection_new_parent_id = None;
                            this.keyword_rename_id = None;
                            this.new_keyword_mode = false;
                            this.keyword_new_parent_id = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    primary_button("name-prompt-ok", submit_label).on_click(cx.listener(
                        |this, _, _, cx| {
                            let val = this.modal_name_input.read(cx).value().trim().to_owned();
                            if !val.is_empty() {
                                if let Some(cid) = this.collection_rename_id.take() {
                                    this.rename_collection(&cid, val, cx);
                                } else if let Some(kind) = this.new_collection_kind.take() {
                                    let pid = this.collection_new_parent_id.take();
                                    let id = this.create_collection_in(&kind, val, pid, None, cx);
                                    if kind == "album" {
                                        this.catalog_view = CatalogView::Album(id);
                                        this.recompute_library_query();
                                    }
                                } else if let Some(kid) = this.keyword_rename_id.take() {
                                    this.rename_keyword(&kid, val, cx);
                                } else if this.new_keyword_mode {
                                    let pid = this.keyword_new_parent_id.take();
                                    this.new_keyword_mode = false;
                                    this.add_keyword_with_parent(val, pid, cx);
                                }
                            }
                            this.collection_rename_id = None;
                            this.new_collection_kind = None;
                            this.collection_new_parent_id = None;
                            this.keyword_rename_id = None;
                            this.new_keyword_mode = false;
                            this.keyword_new_parent_id = None;
                            this.modal_name_input.update(cx, |i, cx| i.clear(cx));
                            cx.notify();
                        },
                    )),
                ),
        );

    top_modal_backdrop(
        "name-prompt-backdrop",
        320.0,
        false,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.collection_rename_id = None;
                this.new_collection_kind = None;
                this.collection_new_parent_id = None;
                this.keyword_rename_id = None;
                this.new_keyword_mode = false;
                this.keyword_new_parent_id = None;
                cx.notify();
            });
        },
        content,
    )
}

fn mode_selector(
    id_prefix: &'static str,
    current: MetadataFieldMode,
    on_set: impl Fn(MetadataFieldMode, &mut DarkroomApp, &mut Context<DarkroomApp>) + Clone + 'static,
    cx: &mut Context<DarkroomApp>,
) -> gpui::Div {
    div()
        .flex()
        .rounded(px(5.0))
        .bg(Theme::panel())
        .border_1()
        .border_color(Theme::border_subtle())
        .p(px(2.0))
        .gap(px(2.0))
        .children(
            [
                (MetadataFieldMode::Unchanged, "Unchanged"),
                (MetadataFieldMode::Set, "Set"),
                (MetadataFieldMode::Clear, "Clear"),
            ]
            .into_iter()
            .map(|(m, lbl)| {
                let cb = on_set.clone();
                ghost_button(
                    gpui::ElementId::Name(format!("{id_prefix}-{lbl}").into()),
                    lbl,
                    current == m,
                )
                .px(px(7.0))
                .py(px(2.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cb(m, this, cx);
                    this.metadata_batch.status = None;
                    cx.notify();
                }))
            }),
        )
}

/// 768px 2-column Metadata Batch Dialog matching `MetadataBatchDialog.tsx`.
pub fn render_metadata_batch_dialog(
    app: &DarkroomApp,
    cx: &mut Context<DarkroomApp>,
) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let count = app.selected_entry_ids.len();
    let photo_lbl = if count == 1 { "photo" } else { "photos" };
    let mb = &app.metadata_batch;
    let presets = app.workspace.metadata_presets.clone();

    let content = div()
        .flex()
        .flex_col()
        .max_h(px(640.0))
        // Header
        .child(
            div()
                .px(px(20.0))
                .py(px(16.0))
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_start()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(Theme::text())
                                .child(format!("Edit metadata for {count} {photo_lbl}")),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(Theme::text_faint())
                                .child("Unchanged fields stay untouched. Catalog saves are atomic; XMP is never written implicitly."),
                        ),
                )
                .child(
                    ghost_button("mb-close-x", "×", false).on_click(cx.listener(|this, _, _, cx| {
                        this.metadata_batch_open = false;
                        cx.notify();
                    })),
                ),
        )
        // 2-column body: 220px preset sidebar + scrollable fields
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .overflow_hidden()
                // Left 220px Preset sidebar
                .child(
                    div()
                        .w(px(220.0))
                        .flex_shrink_0()
                        .border_r_1()
                        .border_color(Theme::border_subtle())
                        .p(px(14.0))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(10.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(Theme::text_faint())
                                .child("METADATA PRESETS"),
                        )
                        .child(app.meta_preset_name_input.clone())
                        .child(
                            div()
                                .flex()
                                .gap(px(4.0))
                                .child(
                                    outline_button("mb-preset-save", "Save preset")
                                        .flex_1()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let name = this
                                                .meta_preset_name_input
                                                .read(cx)
                                                .value()
                                                .trim()
                                                .to_owned();
                                            if name.is_empty() {
                                                this.metadata_batch.error =
                                                    Some("Preset name is required.".into());
                                                cx.notify();
                                                return;
                                            }
                                            let id = format!("mp-{}", uuid::Uuid::new_v4());
                                            let preset = json!({
                                                "id": id,
                                                "name": name,
                                                "version": 1,
                                                "captionMode": this.metadata_batch.caption_apply_mode,
                                                "keywordMode": this.metadata_batch.keyword_apply_mode,
                                                "fields": {
                                                    "title": this.meta_title_input.read(cx).value(),
                                                    "caption": this.meta_caption_input.read(cx).value(),
                                                    "copyright": this.meta_copyright_input.read(cx).value(),
                                                    "keywords": this.meta_keywords_input.read(cx).value(),
                                                    "captureTime": this.meta_capture_time_input.read(cx).value(),
                                                    "latitude": this.meta_lat_input.read(cx).value(),
                                                    "longitude": this.meta_lon_input.read(cx).value(),
                                                }
                                            });
                                            this.workspace.metadata_presets.push(preset);
                                            this.metadata_batch.selected_preset_id = id;
                                            this.metadata_batch.error = None;
                                            this.metadata_batch.status =
                                                Some("Saved metadata preset.".into());
                                            this.persist_workspace(cx);
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .id("mb-preset-list")
                                .flex_1()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .children(presets.into_iter().map(|preset| {
                                    let pid = preset
                                        .get("id")
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_owned();
                                    let pname = preset
                                        .get("name")
                                        .and_then(Value::as_str)
                                        .unwrap_or("Preset")
                                        .to_owned();
                                    let active = mb.selected_preset_id == pid;
                                    let p_load = preset.clone();
                                    let pid_del = pid.clone();
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            ghost_button(
                                                gpui::ElementId::Name(format!("mb-p-{pid}").into()),
                                                pname,
                                                active,
                                            )
                                            .flex_1()
                                            .justify_start()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.metadata_batch.selected_preset_id = pid.clone();
                                                if let Some(f) = p_load.get("fields") {
                                                    let apply_str = |key: &str| {
                                                        f.get(key)
                                                            .and_then(Value::as_str)
                                                            .unwrap_or("")
                                                            .to_owned()
                                                    };
                                                    let t = apply_str("title");
                                                    if !t.is_empty() {
                                                        this.metadata_batch.title_mode = MetadataFieldMode::Set;
                                                        this.meta_title_input.update(cx, |i, cx| i.set_value(t, cx));
                                                    }
                                                    let c = apply_str("caption");
                                                    if !c.is_empty() {
                                                        this.metadata_batch.caption_mode_state = MetadataFieldMode::Set;
                                                        this.meta_caption_input.update(cx, |i, cx| i.set_value(c, cx));
                                                    }
                                                    let cr = apply_str("copyright");
                                                    if !cr.is_empty() {
                                                        this.metadata_batch.copyright_mode = MetadataFieldMode::Set;
                                                        this.meta_copyright_input.update(cx, |i, cx| i.set_value(cr, cx));
                                                    }
                                                    let kw = apply_str("keywords");
                                                    if !kw.is_empty() {
                                                        this.metadata_batch.keywords_mode_state = MetadataFieldMode::Set;
                                                        this.meta_keywords_input.update(cx, |i, cx| i.set_value(kw, cx));
                                                    }
                                                }
                                                cx.notify();
                                            })),
                                        )
                                        .child(
                                            ghost_button(
                                                gpui::ElementId::Name(format!("mb-pd-{pid_del}").into()),
                                                "×",
                                                false,
                                            )
                                            .text_color(Theme::red_text())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.workspace.metadata_presets.retain(|p| {
                                                    p.get("id").and_then(Value::as_str)
                                                        != Some(pid_del.as_str())
                                                });
                                                this.persist_workspace(cx);
                                                cx.notify();
                                            })),
                                        )
                                })),
                        ),
                )
                // Right form fields
                .child(
                    div()
                        .id("mb-fields-scroll")
                        .flex_1()
                        .overflow_y_scroll()
                        .p(px(16.0))
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        // Title
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(div().text_size(px(11.5)).text_color(Theme::text()).child("Title"))
                                        .child(mode_selector(
                                            "mb-m-title",
                                            mb.title_mode,
                                            |m, this, _| this.metadata_batch.title_mode = m,
                                            cx,
                                        )),
                                )
                                .when(mb.title_mode == MetadataFieldMode::Set, |el| {
                                    el.child(app.meta_title_input.clone())
                                }),
                        )
                        // Caption + Replace/Append
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.0))
                                                .child(div().text_size(px(11.5)).text_color(Theme::text()).child("Caption"))
                                                .child(
                                                    ghost_button(
                                                        "mb-cap-rep",
                                                        "Replace",
                                                        mb.caption_apply_mode == "replace",
                                                    )
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.metadata_batch.caption_apply_mode = "replace".into();
                                                        cx.notify();
                                                    })),
                                                )
                                                .child(
                                                    ghost_button(
                                                        "mb-cap-app",
                                                        "Append",
                                                        mb.caption_apply_mode == "append",
                                                    )
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.metadata_batch.caption_apply_mode = "append".into();
                                                        cx.notify();
                                                    })),
                                                ),
                                        )
                                        .child(mode_selector(
                                            "mb-m-cap",
                                            mb.caption_mode_state,
                                            |m, this, _| this.metadata_batch.caption_mode_state = m,
                                            cx,
                                        )),
                                )
                                .when(mb.caption_mode_state == MetadataFieldMode::Set, |el| {
                                    el.child(app.meta_caption_input.clone())
                                }),
                        )
                        // Copyright
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(div().text_size(px(11.5)).text_color(Theme::text()).child("Copyright"))
                                        .child(mode_selector(
                                            "mb-m-copy",
                                            mb.copyright_mode,
                                            |m, this, _| this.metadata_batch.copyright_mode = m,
                                            cx,
                                        )),
                                )
                                .when(mb.copyright_mode == MetadataFieldMode::Set, |el| {
                                    el.child(app.meta_copyright_input.clone())
                                }),
                        )
                        // Keywords + Replace/Append
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.0))
                                                .child(div().text_size(px(11.5)).text_color(Theme::text()).child("Keywords"))
                                                .child(
                                                    ghost_button(
                                                        "mb-kw-rep",
                                                        "Replace",
                                                        mb.keyword_apply_mode == "replace",
                                                    )
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.metadata_batch.keyword_apply_mode = "replace".into();
                                                        cx.notify();
                                                    })),
                                                )
                                                .child(
                                                    ghost_button(
                                                        "mb-kw-app",
                                                        "Append",
                                                        mb.keyword_apply_mode == "append",
                                                    )
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.metadata_batch.keyword_apply_mode = "append".into();
                                                        cx.notify();
                                                    })),
                                                ),
                                        )
                                        .child(mode_selector(
                                            "mb-m-kw",
                                            mb.keywords_mode_state,
                                            |m, this, _| this.metadata_batch.keywords_mode_state = m,
                                            cx,
                                        )),
                                )
                                .when(mb.keywords_mode_state == MetadataFieldMode::Set, |el| {
                                    el.child(app.meta_keywords_input.clone())
                                }),
                        )
                        // Capture time
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(div().text_size(px(11.5)).text_color(Theme::text()).child("Capture time"))
                                        .child(mode_selector(
                                            "mb-m-time",
                                            mb.capture_time_mode,
                                            |m, this, _| this.metadata_batch.capture_time_mode = m,
                                            cx,
                                        )),
                                )
                                .when(mb.capture_time_mode == MetadataFieldMode::Set, |el| {
                                    el.child(app.meta_capture_time_input.clone())
                                }),
                        )
                        // Latitude & Longitude
                        .child(
                            div()
                                .flex()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(5.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .child(div().text_size(px(11.5)).text_color(Theme::text()).child("Latitude"))
                                                .child(mode_selector(
                                                    "mb-m-lat",
                                                    mb.latitude_mode,
                                                    |m, this, _| this.metadata_batch.latitude_mode = m,
                                                    cx,
                                                )),
                                        )
                                        .when(mb.latitude_mode == MetadataFieldMode::Set, |el| {
                                            el.child(app.meta_lat_input.clone())
                                        }),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(5.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .child(div().text_size(px(11.5)).text_color(Theme::text()).child("Longitude"))
                                                .child(mode_selector(
                                                    "mb-m-lon",
                                                    mb.longitude_mode,
                                                    |m, this, _| this.metadata_batch.longitude_mode = m,
                                                    cx,
                                                )),
                                        )
                                        .when(mb.longitude_mode == MetadataFieldMode::Set, |el| {
                                            el.child(app.meta_lon_input.clone())
                                        }),
                                ),
                        )
                        // Publish XMP checkbox
                        .child(
                            div()
                                .id("mb-publish-xmp")
                                .pt(px(6.0))
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.metadata_batch.publish_after_save =
                                        !this.metadata_batch.publish_after_save;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .w(px(15.0))
                                        .h(px(15.0))
                                        .rounded(px(3.0))
                                        .border_1()
                                        .border_color(if mb.publish_after_save {
                                            Theme::accent()
                                        } else {
                                            Theme::border()
                                        })
                                        .bg(if mb.publish_after_save {
                                            Theme::accent()
                                        } else {
                                            Theme::panel()
                                        })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(10.0))
                                        .text_color(Theme::bg())
                                        .child(if mb.publish_after_save { "✓" } else { "" }),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(Theme::text_muted())
                                        .child("Publish XMP sidecar after catalog save"),
                                ),
                        )
                        .when_some(mb.error.clone(), |el, err| {
                            el.child(
                                div()
                                    .p(px(8.0))
                                    .rounded(px(6.0))
                                    .bg(Theme::red_soft_bg())
                                    .border_1()
                                    .border_color(Theme::red_border())
                                    .text_size(px(11.5))
                                    .text_color(Theme::red_text())
                                    .child(err),
                            )
                        })
                        .when_some(mb.status.clone(), |el, st| {
                            el.child(
                                div()
                                    .p(px(8.0))
                                    .rounded(px(6.0))
                                    .bg(Theme::emerald_bg())
                                    .text_size(px(11.5))
                                    .text_color(Theme::emerald_text())
                                    .child(st),
                            )
                        }),
                ),
        )
        // Footer
        .child(
            div()
                .px(px(20.0))
                .py(px(12.0))
                .border_t_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .justify_between()
                .child(
                    outline_button("mb-clear", "Clear form").on_click(cx.listener(|this, _, _, cx| {
                        this.metadata_batch = Default::default();
                        this.meta_title_input.update(cx, |i, cx| i.clear(cx));
                        this.meta_caption_input.update(cx, |i, cx| i.clear(cx));
                        this.meta_copyright_input.update(cx, |i, cx| i.clear(cx));
                        this.meta_keywords_input.update(cx, |i, cx| i.clear(cx));
                        this.meta_capture_time_input.update(cx, |i, cx| i.clear(cx));
                        this.meta_lat_input.update(cx, |i, cx| i.clear(cx));
                        this.meta_lon_input.update(cx, |i, cx| i.clear(cx));
                        cx.notify();
                    })),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(
                            outline_button("mb-close", "Close").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.metadata_batch_open = false;
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            primary_button("mb-apply", format!("Apply to {count}")).on_click(
                                cx.listener(|this, _, _, cx| {
                                    let mb = this.metadata_batch.clone();
                                    let any_change = mb.title_mode != MetadataFieldMode::Unchanged
                                        || mb.caption_mode_state != MetadataFieldMode::Unchanged
                                        || mb.copyright_mode != MetadataFieldMode::Unchanged
                                        || mb.keywords_mode_state != MetadataFieldMode::Unchanged
                                        || mb.capture_time_mode != MetadataFieldMode::Unchanged
                                        || mb.latitude_mode != MetadataFieldMode::Unchanged
                                        || mb.longitude_mode != MetadataFieldMode::Unchanged;
                                    if !any_change {
                                        this.metadata_batch.error =
                                            Some("Choose at least one field to change.".into());
                                        cx.notify();
                                        return;
                                    }
                                    let title = this.meta_title_input.read(cx).value().trim().to_owned();
                                    let caption = this.meta_caption_input.read(cx).value().trim().to_owned();
                                    let copyright = this.meta_copyright_input.read(cx).value().trim().to_owned();
                                    let kws: Vec<String> = this
                                        .meta_keywords_input
                                        .read(cx)
                                        .value()
                                        .split(',')
                                        .map(|s| s.trim().to_owned())
                                        .filter(|s| !s.is_empty())
                                        .collect();
                                    let cap_time_str = this.meta_capture_time_input.read(cx).value().trim().to_owned();
                                    let lat_val = if mb.latitude_mode == MetadataFieldMode::Set {
                                        match this.meta_lat_input.read(cx).value().trim().parse::<f64>() {
                                            Ok(v) if (-90.0..=90.0).contains(&v) => Some(v),
                                            _ => {
                                                this.metadata_batch.error = Some("Latitude must be from -90 to 90.".into());
                                                cx.notify();
                                                return;
                                            }
                                        }
                                    } else {
                                        None
                                    };
                                    let lon_val = if mb.longitude_mode == MetadataFieldMode::Set {
                                        match this.meta_lon_input.read(cx).value().trim().parse::<f64>() {
                                            Ok(v) if (-180.0..=180.0).contains(&v) => Some(v),
                                            _ => {
                                                this.metadata_batch.error = Some("Longitude must be from -180 to 180.".into());
                                                cx.notify();
                                                return;
                                            }
                                        }
                                    } else {
                                        None
                                    };

                                    for eid in &this.selected_entry_ids {
                                        let ov = this
                                            .workspace
                                            .metadata_overrides_by_entry_id
                                            .entry(eid.clone())
                                            .or_insert_with(|| json!({}));
                                        if let Some(obj) = ov.as_object_mut() {
                                            match mb.title_mode {
                                                MetadataFieldMode::Set => {
                                                    obj.insert("title".into(), json!(title));
                                                }
                                                MetadataFieldMode::Clear => {
                                                    obj.remove("title");
                                                }
                                                MetadataFieldMode::Unchanged => {}
                                            }
                                            match mb.caption_mode_state {
                                                MetadataFieldMode::Set => {
                                                    if mb.caption_apply_mode == "append" {
                                                        let prev = obj
                                                            .get("caption")
                                                            .and_then(Value::as_str)
                                                            .unwrap_or("");
                                                        let merged = if prev.is_empty() {
                                                            caption.clone()
                                                        } else {
                                                            format!("{prev}\n{caption}")
                                                        };
                                                        obj.insert("caption".into(), json!(merged));
                                                    } else {
                                                        obj.insert("caption".into(), json!(caption));
                                                    }
                                                }
                                                MetadataFieldMode::Clear => {
                                                    obj.remove("caption");
                                                }
                                                MetadataFieldMode::Unchanged => {}
                                            }
                                            match mb.copyright_mode {
                                                MetadataFieldMode::Set => {
                                                    obj.insert("copyright".into(), json!(copyright));
                                                }
                                                MetadataFieldMode::Clear => {
                                                    obj.remove("copyright");
                                                }
                                                MetadataFieldMode::Unchanged => {}
                                            }
                                            match mb.keywords_mode_state {
                                                MetadataFieldMode::Set => {
                                                    if mb.keyword_apply_mode == "append" {
                                                        let mut merged: Vec<String> = obj
                                                            .get("keywords")
                                                            .and_then(Value::as_array)
                                                            .map(|arr| {
                                                                arr.iter()
                                                                    .filter_map(|v| v.as_str().map(str::to_owned))
                                                                    .collect()
                                                            })
                                                            .unwrap_or_default();
                                                        for k in &kws {
                                                            if !merged.iter().any(|x| x.eq_ignore_ascii_case(k)) {
                                                                merged.push(k.clone());
                                                            }
                                                        }
                                                        obj.insert("keywords".into(), json!(merged));
                                                    } else {
                                                        obj.insert("keywords".into(), json!(kws));
                                                    }
                                                }
                                                MetadataFieldMode::Clear => {
                                                    obj.remove("keywords");
                                                }
                                                MetadataFieldMode::Unchanged => {}
                                            }
                                            match mb.capture_time_mode {
                                                MetadataFieldMode::Set => {
                                                    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&format!("{cap_time_str}Z")) {
                                                        obj.insert("captureTime".into(), json!(dt.timestamp_millis() as u64));
                                                    } else {
                                                        obj.insert("captureTimeRaw".into(), json!(cap_time_str));
                                                    }
                                                }
                                                MetadataFieldMode::Clear => {
                                                    obj.remove("captureTime");
                                                }
                                                MetadataFieldMode::Unchanged => {}
                                            }
                                            match mb.latitude_mode {
                                                MetadataFieldMode::Set => {
                                                    if let Some(v) = lat_val {
                                                        obj.insert("latitude".into(), json!(v));
                                                    }
                                                }
                                                MetadataFieldMode::Clear => {
                                                    obj.remove("latitude");
                                                }
                                                MetadataFieldMode::Unchanged => {}
                                            }
                                            match mb.longitude_mode {
                                                MetadataFieldMode::Set => {
                                                    if let Some(v) = lon_val {
                                                        obj.insert("longitude".into(), json!(v));
                                                    }
                                                }
                                                MetadataFieldMode::Clear => {
                                                    obj.remove("longitude");
                                                }
                                                MetadataFieldMode::Unchanged => {}
                                            }
                                        }
                                    }

                                    this.recompute_library_query();
                                    this.persist_workspace(cx);
                                    this.metadata_batch.error = None;
                                    if mb.publish_after_save {
                                        let ids = this.selected_entry_ids.clone();
                                        let (Some(cid), Some(sid)) =
                                            (this.catalog_id.clone(), this.session_id.clone())
                                        else {
                                            this.metadata_batch.status = Some(format!(
                                                "Saved catalog metadata for {} photo(s).",
                                                ids.len()
                                            ));
                                            cx.notify();
                                            return;
                                        };
                                        let backend = this.backend.clone();
                                        let rt = this.tokio_rt.clone();
                                        let overrides_map =
                                            this.workspace.metadata_overrides_by_entry_id.clone();
                                        this.metadata_batch.status =
                                            Some(format!("Publishing XMP for {} photo(s)…", ids.len()));
                                        cx.notify();
                                        cx.spawn(async move |this, cx| {
                                            let mut published = 0usize;
                                            let mut failed = 0usize;
                                            for eid in ids {
                                                let ov = overrides_map.get(&eid).cloned().unwrap_or(json!({}));
                                                let b = backend.clone();
                                                let c = cid.clone();
                                                let s = sid.clone();
                                                let r = rt
                                                    .spawn(async move {
                                                        b.invoke(
                                                            "darkroom:metadata-xmp-write",
                                                            json!([{
                                                                "catalogId": c,
                                                                "sessionId": s,
                                                                "entryId": eid,
                                                                "metadata": ov,
                                                            }]),
                                                        )
                                                        .await
                                                    })
                                                    .await;
                                                if matches!(r, Ok(Ok(_))) {
                                                    published += 1;
                                                } else {
                                                    failed += 1;
                                                }
                                            }
                                            let _ = this.update(cx, |app, cx| {
                                                app.metadata_batch.status = Some(format!(
                                                    "Saved catalog metadata. Published {published} XMP sidecar(s){}.",
                                                    if failed > 0 {
                                                        format!("; {failed} failed")
                                                    } else {
                                                        String::new()
                                                    }
                                                ));
                                                cx.notify();
                                            });
                                        })
                                        .detach();
                                    } else {
                                        this.metadata_batch.status = Some(format!(
                                            "Saved catalog metadata for {} photo(s). XMP unchanged.",
                                            this.selected_entry_ids.len()
                                        ));
                                        cx.notify();
                                    }
                                }),
                            ),
                        ),
                ),
        );

    modal_backdrop(
        "metadata-batch-backdrop",
        768.0,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.metadata_batch_open = false;
                cx.notify();
            });
        },
        content,
    )
}

const SMART_FIELDS: &[(&str, &str)] = &[
    ("filename", "Filename"),
    ("path", "Path"),
    ("format", "Format"),
    ("camera", "Camera"),
    ("lens", "Lens"),
    ("location", "Location"),
    ("album", "Album"),
    ("keyword", "Keyword"),
    ("rating", "Rating"),
    ("captureTime", "Capture time"),
    ("iso", "ISO"),
    ("focalLength", "Focal length"),
    ("pick", "Pick flag"),
    ("label", "Color label"),
    ("edited", "Edited"),
];

fn operators_for_field(field: &str) -> &'static [(&'static str, &'static str)] {
    match field {
        "rating" | "captureTime" | "iso" | "focalLength" => &[
            ("equals", "equals"),
            ("notEquals", "does not equal"),
            ("atLeast", "at least"),
            ("atMost", "at most"),
            ("missing", "is missing"),
        ],
        "pick" | "label" | "edited" => &[
            ("equals", "is"),
            ("notEquals", "is not"),
            ("missing", "is missing"),
        ],
        _ => &[
            ("contains", "contains"),
            ("notContains", "does not contain"),
            ("equals", "equals"),
            ("notEquals", "does not equal"),
            ("missing", "is missing"),
        ],
    }
}

/// 768px Smart Album Editor with live preview count & all 15 typed fields matching `SmartAlbumEditor.tsx`.
pub fn render_smart_album_editor(
    app: &DarkroomApp,
    cx: &mut Context<DarkroomApp>,
) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let draft_rule = app.current_smart_rule_json();
    let preview_count = count_smart_rule_matches(
        &draft_rule,
        &app.entries,
        &app.entry_metadata,
        &app.archived_ids,
        &app.workspace,
    );
    let is_editing = app.smart_album_edit_id.is_some();
    let active_idx = app
        .smart_album_active_rule
        .min(app.smart_album_rules.len().saturating_sub(1));
    let active_row = app.smart_album_rules.get(active_idx).cloned();
    let display_name = {
        let v = app.modal_name_input.read(cx).value().trim().to_owned();
        if v.is_empty() {
            "Smart Album".into()
        } else {
            v
        }
    };

    let content = div()
        .flex()
        .flex_col()
        .max_h(px(640.0))
        // Header with live preview count
        .child(
            div()
                .px(px(20.0))
                .py(px(16.0))
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_start()
                .justify_between()
                .gap(px(16.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .text_size(px(14.5))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(Theme::text())
                                .child(format!("Smart Album · {display_name}")),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(Theme::text_muted())
                                .child("Build typed rules. Changes remain private until Save."),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_family(Theme::mono_font())
                                .text_color(Theme::accent())
                                .child(format!("{preview_count} photos")),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(Theme::text_faint())
                                .child("Live preview"),
                        ),
                ),
        )
        // Body
        .child(
            div()
                .id("sa-body-scroll")
                .flex_1()
                .overflow_y_scroll()
                .p(px(20.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                // Name + Match mode
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(Theme::text_faint())
                                        .child("NAME"),
                                )
                                .child(app.modal_name_input.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(Theme::text_faint())
                                        .child("MATCH"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(4.0))
                                        .child(
                                            ghost_button(
                                                "sa-match-all",
                                                "All rules",
                                                app.smart_album_match == "all",
                                            )
                                            .border_1()
                                            .border_color(Theme::border_subtle())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.smart_album_match = "all".into();
                                                cx.notify();
                                            })),
                                        )
                                        .child(
                                            ghost_button(
                                                "sa-match-any",
                                                "Any rule",
                                                app.smart_album_match == "any",
                                            )
                                            .border_1()
                                            .border_color(Theme::border_subtle())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.smart_album_match = "any".into();
                                                cx.notify();
                                            })),
                                        ),
                                ),
                        ),
                )
                // Active rules list
                .child(
                    div()
                        .p(px(12.0))
                        .rounded(px(8.0))
                        .bg(Theme::panel())
                        .border_1()
                        .border_color(Theme::border_subtle())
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
                                        .text_size(px(10.5))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_faint())
                                        .child(format!(
                                            "RULES ({})",
                                            app.smart_album_rules.len()
                                        )),
                                )
                                .child(
                                    outline_button("sa-add-rule", "+ Add rule").on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.smart_album_rules.push(SmartRuleDraftRow {
                                                field: "filename".into(),
                                                operator: "contains".into(),
                                                value: String::new(),
                                            });
                                            let idx = this.smart_album_rules.len() - 1;
                                            this.smart_album_active_rule = idx;
                                            this.smart_album_field = "filename".into();
                                            this.smart_album_op = "contains".into();
                                            this.smart_album_value.clear();
                                            this.smart_album_value_input
                                                .update(cx, |i, cx| i.clear(cx));
                                            cx.notify();
                                        }),
                                    ),
                                ),
                        )
                        .children(app.smart_album_rules.iter().enumerate().map(|(ri, row)| {
                            let is_sel = ri == active_idx;
                            let field_lbl = SMART_FIELDS
                                .iter()
                                .find(|(k, _)| *k == row.field)
                                .map(|(_, l)| *l)
                                .unwrap_or(&row.field);
                            let summary = if row.operator == "missing" {
                                format!("{field_lbl} is missing")
                            } else {
                                format!("{field_lbl} {} “{}”", row.operator, row.value)
                            };
                            let val_copy = row.value.clone();
                            let f_copy = row.field.clone();
                            let o_copy = row.operator.clone();
                            div()
                                .id(gpui::ElementId::Name(format!("sa-row-{ri}").into()))
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(if is_sel {
                                    Theme::selection()
                                } else {
                                    Theme::panel_raised()
                                })
                                .border_1()
                                .border_color(if is_sel {
                                    Theme::accent()
                                } else {
                                    Theme::border_subtle()
                                })
                                .flex()
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.smart_album_active_rule = ri;
                                    this.smart_album_field = f_copy.clone();
                                    this.smart_album_op = o_copy.clone();
                                    this.smart_album_value = val_copy.clone();
                                    this.smart_album_value_input
                                        .update(cx, |i, cx| i.set_value(val_copy.clone(), cx));
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(Theme::text())
                                        .child(summary),
                                )
                                .child(
                                    ghost_button(
                                        gpui::ElementId::Name(format!("sa-del-{ri}").into()),
                                        "×",
                                        false,
                                    )
                                    .text_color(Theme::text_dim())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if ri < this.smart_album_rules.len() {
                                            this.smart_album_rules.remove(ri);
                                            if this.smart_album_active_rule
                                                >= this.smart_album_rules.len()
                                            {
                                                this.smart_album_active_rule =
                                                    this.smart_album_rules.len().saturating_sub(1);
                                            }
                                            if let Some(cur) = this
                                                .smart_album_rules
                                                .get(this.smart_album_active_rule)
                                                .cloned()
                                            {
                                                this.smart_album_field = cur.field;
                                                this.smart_album_op = cur.operator;
                                                this.smart_album_value = cur.value.clone();
                                                this.smart_album_value_input
                                                    .update(cx, |i, cx| i.set_value(cur.value, cx));
                                            }
                                            cx.notify();
                                        }
                                    })),
                                )
                        })),
                )
                // Active rule editor
                .when_some(active_row, |el, row| {
                    let ops = operators_for_field(&row.field);
                    el.child(
                        div()
                            .p(px(12.0))
                            .rounded(px(8.0))
                            .bg(Theme::panel())
                            .border_1()
                            .border_color(Theme::border_subtle())
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_faint())
                                    .child(format!("EDIT RULE #{}", active_idx + 1)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(4.0))
                                    .children(SMART_FIELDS.iter().map(|(fk, fl)| {
                                        let fk_owned = (*fk).to_owned();
                                        ghost_button(
                                            gpui::ElementId::Name(format!("sa-f-{fk}").into()),
                                            *fl,
                                            row.field == *fk,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            let default_op = operators_for_field(&fk_owned)[0].0;
                                            let default_val = match fk_owned.as_str() {
                                                "rating" => "3",
                                                "pick" => "pick",
                                                "label" => "red",
                                                "edited" => "true",
                                                "format" => "raw",
                                                _ => "",
                                            };
                                            if let Some(r) =
                                                this.smart_album_rules.get_mut(active_idx)
                                            {
                                                r.field = fk_owned.clone();
                                                r.operator = default_op.to_owned();
                                                r.value = default_val.to_owned();
                                            }
                                            this.smart_album_field = fk_owned.clone();
                                            this.smart_album_op = default_op.to_owned();
                                            this.smart_album_value = default_val.to_owned();
                                            this.smart_album_value_input
                                                .update(cx, |i, cx| i.set_value(default_val, cx));
                                            cx.notify();
                                        }))
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(4.0))
                                    .children(ops.iter().map(|(ok, ol)| {
                                        let ok_owned = (*ok).to_owned();
                                        ghost_button(
                                            gpui::ElementId::Name(format!("sa-o-{ok}").into()),
                                            *ol,
                                            row.operator == *ok,
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(r) =
                                                this.smart_album_rules.get_mut(active_idx)
                                            {
                                                r.operator = ok_owned.clone();
                                            }
                                            this.smart_album_op = ok_owned.clone();
                                            cx.notify();
                                        }))
                                    })),
                            )
                            .when(row.operator != "missing", |el| {
                                match row.field.as_str() {
                                    "pick" => el.child(
                                        div()
                                            .flex()
                                            .gap(px(4.0))
                                            .children(
                                                [
                                                    ("pick", "Picked"),
                                                    ("none", "Unflagged"),
                                                    ("reject", "Rejected"),
                                                ]
                                                .into_iter()
                                                .map(|(v, lbl)| {
                                                    let vo = v.to_owned();
                                                    ghost_button(
                                                        gpui::ElementId::Name(
                                                            format!("sa-vp-{v}").into(),
                                                        ),
                                                        lbl,
                                                        row.value == v,
                                                    )
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        if let Some(r) = this
                                                            .smart_album_rules
                                                            .get_mut(active_idx)
                                                        {
                                                            r.value = vo.clone();
                                                        }
                                                        this.smart_album_value = vo.clone();
                                                        cx.notify();
                                                    }))
                                                }),
                                            ),
                                    ),
                                    "label" => el.child(
                                        div()
                                            .flex()
                                            .gap(px(6.0))
                                            .children(COLOR_LABELS.into_iter().map(|lbl| {
                                                let lo = lbl.to_owned();
                                                ghost_button(
                                                    gpui::ElementId::Name(
                                                        format!("sa-vl-{lbl}").into(),
                                                    ),
                                                    lbl,
                                                    row.value == lbl,
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Some(r) = this
                                                        .smart_album_rules
                                                        .get_mut(active_idx)
                                                    {
                                                        r.value = lo.clone();
                                                    }
                                                    this.smart_album_value = lo.clone();
                                                    cx.notify();
                                                }))
                                            })),
                                    ),
                                    "edited" => el.child(
                                        div()
                                            .flex()
                                            .gap(px(6.0))
                                            .children(
                                                [("true", "Edited"), ("false", "Unedited")]
                                                    .into_iter()
                                                    .map(|(v, lbl)| {
                                                        let vo = v.to_owned();
                                                        ghost_button(
                                                            gpui::ElementId::Name(
                                                                format!("sa-ve-{v}").into(),
                                                            ),
                                                            lbl,
                                                            row.value == v,
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                if let Some(r) = this
                                                                    .smart_album_rules
                                                                    .get_mut(active_idx)
                                                                {
                                                                    r.value = vo.clone();
                                                                }
                                                                this.smart_album_value = vo.clone();
                                                                cx.notify();
                                                            },
                                                        ))
                                                    }),
                                            ),
                                    ),
                                    _ => el.child(app.smart_album_value_input.clone()),
                                }
                            }),
                    )
                }),
        )
        // Footer
        .child(
            div()
                .px(px(20.0))
                .py(px(14.0))
                .border_t_1()
                .border_color(Theme::border_subtle())
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    outline_button("sa-cancel", "Cancel").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.smart_album_editor_open = false;
                            this.smart_album_edit_id = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    primary_button(
                        "sa-save",
                        if is_editing {
                            "Save Smart Album"
                        } else {
                            "Create Smart Album"
                        },
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        let name = this.modal_name_input.read(cx).value().trim().to_owned();
                        let name = if name.is_empty() {
                            "Smart Album".into()
                        } else {
                            name
                        };
                        let rule = this.current_smart_rule_json();
                        if let Some(edit_id) = this.smart_album_edit_id.take() {
                            if let Some(col) = this
                                .workspace
                                .collections
                                .iter_mut()
                                .find(|c| c.id == edit_id)
                            {
                                col.name = name;
                                col.rule = Some(rule);
                            }
                            this.catalog_view = CatalogView::Smart(edit_id);
                            this.recompute_library_query();
                            this.persist_workspace(cx);
                        } else {
                            let id = this.create_collection("smart", name, Some(rule), cx);
                            this.catalog_view = CatalogView::Smart(id);
                            this.recompute_library_query();
                        }
                        this.modal_name_input.update(cx, |i, cx| i.clear(cx));
                        this.smart_album_editor_open = false;
                        cx.notify();
                    })),
                ),
        );

    modal_backdrop(
        "smart-album-backdrop",
        768.0,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.smart_album_editor_open = false;
                this.smart_album_edit_id = None;
                cx.notify();
            });
        },
        content,
    )
}

/// Trash confirmation modal for an Exact Duplicate group matching `DuplicateWorkspace.tsx`.
pub fn render_duplicate_trash_confirm(
    app: &DarkroomApp,
    group_key: &str,
    cx: &mut Context<DarkroomApp>,
) -> impl IntoElement {
    let e_close = cx.entity().clone();
    let group = app.duplicate_groups.iter().find(|g| g.key == group_key);
    let keeper_id = group
        .map(|g| {
            app.duplicate_keepers
                .get(&g.key)
                .cloned()
                .unwrap_or_else(|| g.default_keeper_id.clone())
        })
        .unwrap_or_default();
    let target_ids: Vec<String> = group
        .map(|g| {
            g.member_ids
                .iter()
                .filter(|id| **id != keeper_id)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let keeper_name = app
        .entry_by_id(&keeper_id)
        .map(|e| e.relative_path.clone())
        .unwrap_or_else(|| keeper_id.clone());
    let target_count = target_ids.len();

    let content = div()
        .p(px(16.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(Theme::red_border())
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .text_size(px(13.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(Theme::red_text())
                .child(format!("Verify & trash {target_count} duplicate(s)?")),
        )
        .child(
            div()
                .text_size(px(11.5))
                .text_color(Theme::text_muted())
                .child(format!(
                    "Keeping: {keeper_name}. Darkroom re-verifies SHA-256 byte equality before moving duplicates to OS Trash."
                )),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    outline_button("dup-confirm-cancel", "Cancel").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.duplicate_confirm_group_id = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    danger_button("dup-confirm-trash", "Verify & Trash").on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.duplicate_confirm_group_id = None;
                            let (Some(cid), Some(sid)) =
                                (this.catalog_id.clone(), this.session_id.clone())
                            else {
                                return;
                            };
                            let backend = this.backend.clone();
                            let rt = this.tokio_rt.clone();
                            let k = keeper_id.clone();
                            let t = target_ids.clone();
                            let n = t.len();
                            cx.spawn(async move |this, cx| {
                                let res = rt
                                    .spawn(async move {
                                        backend
                                            .invoke(
                                                "darkroom:catalog-trash-exact-duplicates",
                                                json!([{
                                                    "catalogId": cid,
                                                    "sessionId": sid,
                                                    "keeperId": k,
                                                    "targetIds": t,
                                                }]),
                                            )
                                            .await
                                    })
                                    .await;
                                let _ = this.update(cx, |app, cx| {
                                    if let Ok(Err(e)) = res {
                                        app.import_error = Some(e.clone());
                                        app.duplicate_action_ledger
                                            .insert(0, format!("Trash failed: {e}"));
                                    } else {
                                        app.duplicate_action_ledger.insert(
                                            0,
                                            format!("Verified & trashed {n} duplicate file(s)."),
                                        );
                                        app.refresh_active_catalog(cx);
                                    }
                                    cx.notify();
                                });
                            })
                            .detach();
                        },
                    )),
                ),
        );

    top_modal_backdrop(
        "dup-trash-confirm-backdrop",
        380.0,
        true,
        move |_, cx| {
            e_close.update(cx, |this, cx| {
                this.duplicate_confirm_group_id = None;
                cx.notify();
            });
        },
        content,
    )
}
