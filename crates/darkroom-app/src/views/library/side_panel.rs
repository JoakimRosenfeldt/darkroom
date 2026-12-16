use darkroom_engine::library_query::{
    CatalogView, CollectionNode, FolderNode, KeywordNode, count_smart_rule_matches,
};
use gpui::{Context, Div, IntoElement, MouseButton, div, prelude::*, px};

use crate::state::app_state::DarkroomApp;
use crate::ui::icons::{IconName, icon};
use crate::ui::theme::Theme;
use crate::ui::widgets::{divider_h, ghost_button, outline_button};

fn nav_row(
    id: impl Into<gpui::ElementId>,
    lead_icon: Option<IconName>,
    label: String,
    badge: Option<&'static str>,
    count: Option<usize>,
    active: bool,
    indent: f32,
) -> gpui::Stateful<Div> {
    let icon_color = if active {
        Theme::accent()
    } else {
        Theme::text_dim()
    };
    div()
        .id(id)
        .w_full()
        .pl(px(8.0 + indent))
        .pr(px(8.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .bg(if active {
            Theme::selection()
        } else {
            Theme::panel()
        })
        .text_color(if active {
            Theme::text()
        } else {
            Theme::text_muted()
        })
        .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .text_size(px(12.0))
        .cursor_pointer()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(7.0))
                .min_w_0()
                .flex_1()
                .when_some(lead_icon, |el, ic| {
                    el.child(icon(ic, 13.0, icon_color).flex_shrink_0())
                })
                .child(div().truncate().child(label))
                .when_some(badge, |el, b| {
                    el.child(
                        div()
                            .px(px(4.0))
                            .py(px(1.0))
                            .rounded(px(3.0))
                            .bg(Theme::panel_raised())
                            .border_1()
                            .border_color(Theme::accent())
                            .text_size(px(8.5))
                            .font_family(Theme::mono_font())
                            .text_color(Theme::accent())
                            .flex_shrink_0()
                            .child(b),
                    )
                }),
        )
        .when_some(count, |el, c| {
            el.child(
                div()
                    .text_size(px(10.5))
                    .font_family(Theme::mono_font())
                    .text_color(if active {
                        Theme::text_muted()
                    } else {
                        Theme::text_faint()
                    })
                    .flex_shrink_0()
                    .child(c.to_string()),
            )
        })
}

fn render_folder_nodes(
    app: &DarkroomApp,
    nodes: &[FolderNode],
    depth: usize,
    cx: &mut Context<DarkroomApp>,
) -> Vec<gpui::AnyElement> {
    let mut out = Vec::new();
    for node in nodes {
        let path = node.path.clone();
        let active = app.catalog_view == CatalogView::Folder(path.clone());
        let has_children = !node.children.is_empty();
        let expanded = app.expanded_folders.contains(&path);
        let path_toggle = path.clone();
        let path_select = path.clone();

        let row = div()
            .id(gpui::ElementId::Name(format!("folder-row-{path}").into()))
            .w_full()
            .pl(px(8.0 + (depth as f32) * 14.0))
            .pr(px(8.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .bg(if active {
                Theme::selection()
            } else {
                Theme::panel()
            })
            .text_color(if active {
                Theme::text()
            } else {
                Theme::text_muted()
            })
            .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
            .flex()
            .items_center()
            .gap(px(4.0))
            .text_size(px(12.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.catalog_view = CatalogView::Folder(path_select.clone());
                this.recompute_library_query();
                cx.notify();
            }))
            .child(if has_children {
                div()
                    .id(gpui::ElementId::Name(format!("folder-exp-{path}").into()))
                    .w(px(14.0))
                    .h(px(14.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if !this.expanded_folders.remove(&path_toggle) {
                                this.expanded_folders.insert(path_toggle.clone());
                            }
                            cx.notify();
                        }),
                    )
                    .child(icon(
                        if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        },
                        11.0,
                        Theme::text_dim(),
                    ))
                    .into_any_element()
            } else {
                div().w(px(14.0)).flex_shrink_0().into_any_element()
            })
            .child(
                icon(
                    IconName::Folder,
                    13.0,
                    if active {
                        Theme::accent()
                    } else {
                        Theme::text_dim()
                    },
                )
                .flex_shrink_0(),
            )
            .child(div().flex_1().min_w_0().truncate().child(node.name.clone()))
            .child(
                div()
                    .text_size(px(10.5))
                    .font_family(Theme::mono_font())
                    .text_color(Theme::text_faint())
                    .flex_shrink_0()
                    .child(node.photo_count.to_string()),
            );

        out.push(row.into_any_element());
        if has_children && expanded {
            out.extend(render_folder_nodes(app, &node.children, depth + 1, cx));
        }
    }
    out
}

fn render_collection_tree(
    app: &DarkroomApp,
    parent_id: Option<&str>,
    depth: usize,
    cx: &mut Context<DarkroomApp>,
) -> Vec<gpui::AnyElement> {
    let mut nodes: Vec<&CollectionNode> = app
        .workspace
        .collections
        .iter()
        .filter(|c| c.parent_id.as_deref() == parent_id)
        .collect();
    nodes.sort_by_key(|c| c.order);

    let mut out = Vec::new();
    for col in nodes {
        let cid = col.id.clone();
        let is_set = col.kind == "set";
        let is_smart = col.kind == "smart";
        let is_album = col.kind == "album";
        let is_target = app.workspace.target_album_id.as_deref() == Some(cid.as_str());
        let active = (is_smart && app.catalog_view == CatalogView::Smart(cid.clone()))
            || (is_album && app.catalog_view == CatalogView::Album(cid.clone()));
        let expanded = app
            .view_settings
            .expanded_collection_ids
            .iter()
            .any(|id| id == &cid);
        let has_children = app
            .workspace
            .collections
            .iter()
            .any(|c| c.parent_id.as_deref() == Some(cid.as_str()));
        let menu_open = app.collection_menu_id.as_deref() == Some(cid.as_str());

        let count = if is_smart {
            col.rule.as_ref().map(|r| {
                count_smart_rule_matches(
                    r,
                    &app.entries,
                    &app.entry_metadata,
                    &app.archived_ids,
                    &app.workspace,
                )
            })
        } else if is_album {
            Some(col.entry_ids.len())
        } else {
            None
        };

        let ic = if is_set {
            IconName::Folder
        } else if is_smart {
            IconName::Sliders
        } else {
            IconName::Album
        };

        let cid_click = cid.clone();
        let cid_exp = cid.clone();
        let cid_menu = cid.clone();
        let col_name = col.name.clone();

        let row = div()
            .id(gpui::ElementId::Name(format!("col-row-{cid}").into()))
            .w_full()
            .pl(px(8.0 + (depth as f32) * 14.0))
            .pr(px(4.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .bg(if active {
                Theme::selection()
            } else {
                Theme::panel()
            })
            .text_color(if active {
                Theme::text()
            } else {
                Theme::text_muted()
            })
            .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
            .flex()
            .items_center()
            .gap(px(4.0))
            .text_size(px(12.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.collection_menu_id = None;
                if is_set {
                    this.toggle_collection_expanded(&cid_click, cx);
                } else {
                    this.catalog_view = if is_smart {
                        CatalogView::Smart(cid_click.clone())
                    } else {
                        CatalogView::Album(cid_click.clone())
                    };
                    this.recompute_library_query();
                    cx.notify();
                }
            }))
            .child(if is_set {
                div()
                    .id(gpui::ElementId::Name(format!("col-exp-{cid}").into()))
                    .w(px(14.0))
                    .h(px(14.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.toggle_collection_expanded(&cid_exp, cx);
                        }),
                    )
                    .child(icon(
                        if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        },
                        11.0,
                        Theme::text_dim(),
                    ))
                    .into_any_element()
            } else {
                div().w(px(14.0)).flex_shrink_0().into_any_element()
            })
            .child(
                icon(
                    ic,
                    13.0,
                    if active {
                        Theme::accent()
                    } else {
                        Theme::text_dim()
                    },
                )
                .flex_shrink_0(),
            )
            .child(div().flex_1().min_w_0().truncate().child(col_name.clone()))
            .when(is_target, |el| {
                el.child(
                    div()
                        .px(px(4.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .border_1()
                        .border_color(Theme::accent())
                        .text_size(px(8.5))
                        .font_family(Theme::mono_font())
                        .text_color(Theme::accent())
                        .flex_shrink_0()
                        .child("TARGET"),
                )
            })
            .when_some(count, |el, c| {
                el.child(
                    div()
                        .text_size(px(10.5))
                        .font_family(Theme::mono_font())
                        .text_color(Theme::text_faint())
                        .flex_shrink_0()
                        .child(c.to_string()),
                )
            })
            .child(
                div()
                    .id(gpui::ElementId::Name(format!("col-more-{cid}").into()))
                    .w(px(20.0))
                    .h(px(20.0))
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .text_color(Theme::text_dim())
                    .hover(|s| s.bg(Theme::panel_raised()).text_color(Theme::text()))
                    .flex_shrink_0()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if this.collection_menu_id.as_deref() == Some(cid_menu.as_str()) {
                                this.collection_menu_id = None;
                            } else {
                                this.collection_menu_id = Some(cid_menu.clone());
                                this.keyword_menu_id = None;
                                this.collection_plus_menu_open = false;
                            }
                            cx.notify();
                        }),
                    )
                    .child("···"),
            );

        out.push(row.into_any_element());

        if menu_open {
            let cid_ren = cid.clone();
            let cid_up = cid.clone();
            let cid_dn = cid.clone();
            let cid_tgt = cid.clone();
            let cid_edit = cid.clone();
            let cid_dup = cid.clone();
            let cid_del = cid.clone();
            let cid_child = cid.clone();
            let cur_name = col_name.clone();
            out.push(
                div()
                    .ml(px(14.0 + (depth as f32) * 14.0))
                    .mr(px(4.0))
                    .my(px(2.0))
                    .p(px(4.0))
                    .rounded(px(6.0))
                    .bg(Theme::panel_raised())
                    .border_1()
                    .border_color(Theme::border())
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .when(is_set, |el| {
                        let cid_c2 = cid_child.clone();
                        el.child(
                            ghost_button(
                                gpui::ElementId::Name(format!("cm-add-alb-{cid}").into()),
                                "New album in set",
                                false,
                            )
                            .justify_start()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.collection_menu_id = None;
                                this.collection_new_parent_id = Some(cid_c2.clone());
                                this.new_collection_kind = Some("album".into());
                                this.modal_name_input.update(cx, |i, cx| i.clear(cx));
                                cx.notify();
                            })),
                        )
                    })
                    .child(
                        ghost_button(
                            gpui::ElementId::Name(format!("cm-ren-{cid}").into()),
                            "Rename",
                            false,
                        )
                        .justify_start()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.collection_menu_id = None;
                            this.collection_rename_id = Some(cid_ren.clone());
                            this.modal_name_input
                                .update(cx, |i, cx| i.set_value(cur_name.clone(), cx));
                            cx.notify();
                        })),
                    )
                    .child(
                        ghost_button(
                            gpui::ElementId::Name(format!("cm-up-{cid}").into()),
                            "Move up",
                            false,
                        )
                        .justify_start()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.collection_menu_id = None;
                            this.move_collection(&cid_up, -1, cx);
                        })),
                    )
                    .child(
                        ghost_button(
                            gpui::ElementId::Name(format!("cm-dn-{cid}").into()),
                            "Move down",
                            false,
                        )
                        .justify_start()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.collection_menu_id = None;
                            this.move_collection(&cid_dn, 1, cx);
                        })),
                    )
                    .when(is_album, |el| {
                        el.child(
                            ghost_button(
                                gpui::ElementId::Name(format!("cm-tgt-{cid}").into()),
                                if is_target {
                                    "Clear target album"
                                } else {
                                    "Set as target album"
                                },
                                false,
                            )
                            .justify_start()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.collection_menu_id = None;
                                if this.workspace.target_album_id.as_deref()
                                    == Some(cid_tgt.as_str())
                                {
                                    this.workspace.target_album_id = None;
                                } else {
                                    this.workspace.target_album_id = Some(cid_tgt.clone());
                                }
                                this.persist_workspace(cx);
                                cx.notify();
                            })),
                        )
                    })
                    .when(is_smart, |el| {
                        el.child(
                            ghost_button(
                                gpui::ElementId::Name(format!("cm-edit-{cid}").into()),
                                "Edit rule…",
                                false,
                            )
                            .justify_start()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.collection_menu_id = None;
                                this.open_smart_album_editor(Some(cid_edit.clone()), cx);
                            })),
                        )
                    })
                    .when(!is_set, |el| {
                        el.child(
                            ghost_button(
                                gpui::ElementId::Name(format!("cm-dup-{cid}").into()),
                                "Duplicate",
                                false,
                            )
                            .justify_start()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.collection_menu_id = None;
                                this.duplicate_collection(&cid_dup, cx);
                            })),
                        )
                    })
                    .child(
                        ghost_button(
                            gpui::ElementId::Name(format!("cm-del-{cid}").into()),
                            "Delete…",
                            false,
                        )
                        .justify_start()
                        .text_color(Theme::red_text())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.collection_menu_id = None;
                            this.delete_album_id = Some(cid_del.clone());
                            cx.notify();
                        })),
                    )
                    .into_any_element(),
            );
        }

        if is_set && expanded && has_children {
            out.extend(render_collection_tree(app, Some(&cid), depth + 1, cx));
        }
    }
    out
}

fn render_keyword_tree(
    app: &DarkroomApp,
    parent_id: Option<&str>,
    depth: usize,
    cx: &mut Context<DarkroomApp>,
) -> Vec<gpui::AnyElement> {
    let mut nodes: Vec<&KeywordNode> = app
        .workspace
        .keywords
        .iter()
        .filter(|k| k.parent_id.as_deref() == parent_id)
        .collect();
    nodes.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

    let mut out = Vec::new();
    for kw in nodes {
        let kid = kw.id.clone();
        let assigned_count = app
            .workspace
            .entry_keyword_ids
            .values()
            .filter(|list| list.contains(&kid))
            .count();
        let assigned_all = !app.selected_entry_ids.is_empty()
            && app.selected_entry_ids.iter().all(|eid| {
                app.workspace
                    .entry_keyword_ids
                    .get(eid)
                    .is_some_and(|l| l.contains(&kid))
            });
        let assigned_some = !assigned_all
            && app.selected_entry_ids.iter().any(|eid| {
                app.workspace
                    .entry_keyword_ids
                    .get(eid)
                    .is_some_and(|l| l.contains(&kid))
            });
        let menu_open = app.keyword_menu_id.as_deref() == Some(kid.as_str());
        let kid_toggle = kid.clone();
        let kid_menu = kid.clone();
        let kw_name = kw.name.clone();

        let row = div()
            .id(gpui::ElementId::Name(format!("kw-row-{kid}").into()))
            .w_full()
            .pl(px(8.0 + (depth as f32) * 14.0))
            .pr(px(4.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .bg(if assigned_all {
                Theme::selection()
            } else {
                Theme::panel()
            })
            .text_color(if assigned_all {
                Theme::text()
            } else {
                Theme::text_muted()
            })
            .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
            .flex()
            .items_center()
            .gap(px(6.0))
            .text_size(px(12.0))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_keyword_on_selection(&kid_toggle, cx);
            }))
            .child(
                div()
                    .w(px(13.0))
                    .h(px(13.0))
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(if assigned_all || assigned_some {
                        Theme::accent()
                    } else {
                        Theme::border()
                    })
                    .bg(if assigned_all {
                        Theme::accent()
                    } else {
                        Theme::panel_raised()
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(9.0))
                    .text_color(Theme::bg())
                    .flex_shrink_0()
                    .child(if assigned_all {
                        "✓"
                    } else if assigned_some {
                        "–"
                    } else {
                        ""
                    }),
            )
            .child(div().flex_1().min_w_0().truncate().child(kw_name.clone()))
            .child(
                div()
                    .text_size(px(10.5))
                    .font_family(Theme::mono_font())
                    .text_color(Theme::text_faint())
                    .flex_shrink_0()
                    .child(assigned_count.to_string()),
            )
            .child(
                div()
                    .id(gpui::ElementId::Name(format!("kw-more-{kid}").into()))
                    .w(px(20.0))
                    .h(px(20.0))
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.0))
                    .text_color(Theme::text_dim())
                    .hover(|s| s.bg(Theme::panel_raised()).text_color(Theme::text()))
                    .flex_shrink_0()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if this.keyword_menu_id.as_deref() == Some(kid_menu.as_str()) {
                                this.keyword_menu_id = None;
                            } else {
                                this.keyword_menu_id = Some(kid_menu.clone());
                                this.collection_menu_id = None;
                            }
                            cx.notify();
                        }),
                    )
                    .child("···"),
            );

        out.push(row.into_any_element());

        if menu_open {
            let kid_child = kid.clone();
            let kid_ren = kid.clone();
            let kid_del = kid.clone();
            let cur_name = kw_name.clone();
            out.push(
                div()
                    .ml(px(14.0 + (depth as f32) * 14.0))
                    .mr(px(4.0))
                    .my(px(2.0))
                    .p(px(4.0))
                    .rounded(px(6.0))
                    .bg(Theme::panel_raised())
                    .border_1()
                    .border_color(Theme::border())
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        ghost_button(
                            gpui::ElementId::Name(format!("km-child-{kid}").into()),
                            "Add child keyword",
                            false,
                        )
                        .justify_start()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.keyword_menu_id = None;
                            this.keyword_new_parent_id = Some(kid_child.clone());
                            this.new_keyword_mode = true;
                            this.modal_name_input.update(cx, |i, cx| i.clear(cx));
                            cx.notify();
                        })),
                    )
                    .child(
                        ghost_button(
                            gpui::ElementId::Name(format!("km-ren-{kid}").into()),
                            "Rename",
                            false,
                        )
                        .justify_start()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.keyword_menu_id = None;
                            this.keyword_rename_id = Some(kid_ren.clone());
                            this.modal_name_input
                                .update(cx, |i, cx| i.set_value(cur_name.clone(), cx));
                            cx.notify();
                        })),
                    )
                    .child(
                        ghost_button(
                            gpui::ElementId::Name(format!("km-del-{kid}").into()),
                            "Delete",
                            false,
                        )
                        .justify_start()
                        .text_color(Theme::red_text())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.keyword_menu_id = None;
                            this.delete_keyword(&kid_del, cx);
                        })),
                    )
                    .into_any_element(),
            );
        }

        out.extend(render_keyword_tree(app, Some(&kid), depth + 1, cx));
    }
    out
}

pub fn render_side_panel(app: &DarkroomApp, cx: &mut Context<DarkroomApp>) -> Div {
    let total_active = app
        .entries
        .iter()
        .filter(|e| {
            !app.archived_ids.contains(&e.id)
                && !app.workspace.excluded_entry_ids.contains(&e.id)
        })
        .count();
    let quick_count = app.workspace.quick_entry_ids.len();
    let dup_group_count = app.duplicate_groups.len();
    let archive_count = app.archived_ids.len();
    let hidden_count = app.workspace.excluded_entry_ids.len();
    let (root_count, ref folder_nodes) = app.folder_tree;
    let has_catalog = app.catalog_id.is_some() || !app.entries.is_empty();

    div()
        .w(px(248.0))
        .h_full()
        .flex_shrink_0()
        .bg(Theme::panel())
        .border_r_1()
        .border_color(Theme::border_subtle())
        .flex()
        .flex_col()
        // Header: 48px "CATALOG" + 24x24 IconPlus
        .child(
            div()
                .h(px(48.0))
                .px(px(14.0))
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(Theme::text_faint())
                        .child("CATALOG"),
                )
                .child(
                    div()
                        .id("side-add-folder")
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(|s| s.bg(Theme::panel_hover()))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.create_or_add_folder_dialog(cx);
                        }))
                        .child(icon(IconName::Plus, 14.0, Theme::text_muted())),
                ),
        )
        // Scrollable nav body
        .child(
            div()
                .id("side-panel-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(10.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .when(!has_catalog, |el| {
                    el.child(
                        div()
                            .p(px(10.0))
                            .rounded(px(8.0))
                            .border_1()
                            .border_color(Theme::border_subtle())
                            .bg(Theme::panel_raised())
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(Theme::text_muted())
                                    .child("No catalog open."),
                            )
                            .child(
                                outline_button("side-empty-add", "Add folder").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.create_or_add_folder_dialog(cx);
                                    }),
                                ),
                            ),
                    )
                })
                .when(has_catalog, |el| {
                    el
                        // Primary scopes
                        .child(
                            nav_row(
                                "nav-all",
                                Some(IconName::Grid),
                                "All photos".into(),
                                None,
                                Some(total_active),
                                app.catalog_view == CatalogView::All,
                                0.0,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.catalog_view = CatalogView::All;
                                this.recompute_library_query();
                                cx.notify();
                            })),
                        )
                        .child(
                            nav_row(
                                "nav-quick",
                                Some(IconName::Album),
                                "Quick Collection".into(),
                                None,
                                Some(quick_count),
                                app.catalog_view == CatalogView::Quick,
                                0.0,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.catalog_view = CatalogView::Quick;
                                this.recompute_library_query();
                                cx.notify();
                            })),
                        )
                        .child(
                            nav_row(
                                "nav-duplicates",
                                Some(IconName::Copy),
                                "Exact Duplicates".into(),
                                None,
                                Some(dup_group_count),
                                app.catalog_view == CatalogView::Duplicates,
                                0.0,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.catalog_view = CatalogView::Duplicates;
                                this.recompute_library_query();
                                cx.notify();
                            })),
                        )
                        // Folders
                        .when(root_count > 0 || !folder_nodes.is_empty(), |el| {
                            el.child(
                                div()
                                    .pt(px(12.0))
                                    .pb(px(4.0))
                                    .px(px(6.0))
                                    .text_size(px(10.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(Theme::text_faint())
                                    .child("FOLDERS"),
                            )
                            .when(root_count > 0, |el| {
                                el.child(
                                    nav_row(
                                        "folder-root",
                                        Some(IconName::Folder),
                                        "Root".into(),
                                        None,
                                        Some(root_count),
                                        app.catalog_view == CatalogView::Folder(String::new()),
                                        0.0,
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.catalog_view = CatalogView::Folder(String::new());
                                        this.recompute_library_query();
                                        cx.notify();
                                    })),
                                )
                            })
                            .children(render_folder_nodes(app, folder_nodes, 0, cx))
                        })
                        // Collections section with `+` dropdown menu
                        .child(
                            div()
                                .pt(px(12.0))
                                .pb(px(4.0))
                                .px(px(6.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_faint())
                                        .child("COLLECTIONS"),
                                )
                                .child(
                                    div()
                                        .id("col-plus-btn")
                                        .w(px(22.0))
                                        .h(px(22.0))
                                        .rounded(px(4.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .hover(|s| s.bg(Theme::panel_hover()))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.collection_plus_menu_open =
                                                !this.collection_plus_menu_open;
                                            this.collection_menu_id = None;
                                            cx.notify();
                                        }))
                                        .child(icon(IconName::Plus, 13.0, Theme::text_muted())),
                                ),
                        )
                        .when(app.collection_plus_menu_open, |el| {
                            el.child(
                                div()
                                    .mx(px(4.0))
                                    .mb(px(4.0))
                                    .p(px(4.0))
                                    .rounded(px(6.0))
                                    .bg(Theme::panel_raised())
                                    .border_1()
                                    .border_color(Theme::border())
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        ghost_button("col-new-album", "New album", false)
                                            .justify_start()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.collection_plus_menu_open = false;
                                                this.collection_new_parent_id = None;
                                                this.new_collection_kind = Some("album".into());
                                                this.modal_name_input
                                                    .update(cx, |i, cx| i.clear(cx));
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        ghost_button("col-new-set", "New collection set", false)
                                            .justify_start()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.collection_plus_menu_open = false;
                                                this.collection_new_parent_id = None;
                                                this.new_collection_kind = Some("set".into());
                                                this.modal_name_input
                                                    .update(cx, |i, cx| i.clear(cx));
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        ghost_button("col-new-smart", "New Smart Album…", false)
                                            .justify_start()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.collection_plus_menu_open = false;
                                                this.open_smart_album_editor(None, cx);
                                            })),
                                    ),
                            )
                        })
                        .children(render_collection_tree(app, None, 0, cx))
                        // Keywords section
                        .child(
                            div()
                                .pt(px(12.0))
                                .pb(px(4.0))
                                .px(px(6.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(Theme::text_faint())
                                        .child("KEYWORDS"),
                                )
                                .child(
                                    div()
                                        .id("add-kw-btn")
                                        .w(px(22.0))
                                        .h(px(22.0))
                                        .rounded(px(4.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .hover(|s| s.bg(Theme::panel_hover()))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.keyword_new_parent_id = None;
                                            this.new_keyword_mode = true;
                                            this.modal_name_input.update(cx, |i, cx| i.clear(cx));
                                            cx.notify();
                                        }))
                                        .child(icon(IconName::Plus, 13.0, Theme::text_muted())),
                                ),
                        )
                        .children(render_keyword_tree(app, None, 0, cx))
                        // Archive at bottom of catalog tree
                        .when(
                            archive_count > 0 || app.catalog_view == CatalogView::Archive,
                            |el| {
                                el.child(div().pt(px(10.0)).child(divider_h())).child(
                                    div().pt(px(6.0)).child(
                                        nav_row(
                                            "nav-archive",
                                            Some(IconName::Archive),
                                            "Archive".into(),
                                            None,
                                            Some(archive_count),
                                            app.catalog_view == CatalogView::Archive,
                                            0.0,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.catalog_view = CatalogView::Archive;
                                            this.recompute_library_query();
                                            cx.notify();
                                        })),
                                    ),
                                )
                            },
                        )
                }),
        )
        .child(divider_h())
        // Footer matching SidePanel.tsx
        .child(
            div()
                .px(px(12.0))
                .py(px(10.0))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(Theme::text())
                                .truncate()
                                .child(
                                    app.folder_name
                                        .clone()
                                        .unwrap_or_else(|| "No active catalog".into()),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_family(Theme::mono_font())
                                .text_color(Theme::text_faint())
                                .child(format!("{} assets", app.entries.len())),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("footer-manage")
                                .text_size(px(11.0))
                                .text_color(Theme::text_muted())
                                .hover(|s| s.text_color(Theme::text()))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_catalog_manager(cx);
                                }))
                                .child("Manage"),
                        )
                        .when(quick_count > 0, |el| {
                            el.child(
                                div()
                                    .id("footer-clear-quick")
                                    .text_size(px(11.0))
                                    .text_color(Theme::text_muted())
                                    .hover(|s| s.text_color(Theme::text()))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.workspace.quick_entry_ids.clear();
                                        this.recompute_library_query();
                                        this.persist_workspace(cx);
                                        cx.notify();
                                    }))
                                    .child("Clear Quick"),
                            )
                        })
                        .when(hidden_count > 0, |el| {
                            el.child(
                                div()
                                    .id("footer-restore-hidden")
                                    .text_size(px(11.0))
                                    .text_color(Theme::accent())
                                    .hover(|s| s.text_color(Theme::text()))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.workspace.excluded_entry_ids.clear();
                                        this.recompute_library_query();
                                        this.persist_workspace(cx);
                                        cx.notify();
                                    }))
                                    .child(format!("Restore hidden ({hidden_count})")),
                            )
                        }),
                ),
        )
}
