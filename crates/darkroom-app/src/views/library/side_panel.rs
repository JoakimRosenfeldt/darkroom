use darkroom_engine::library_query::{CatalogView, FolderNode};
use gpui::{Context, Div, IntoElement, div, prelude::*, px};

use crate::state::app_state::DarkroomApp;
use crate::ui::theme::Theme;
use crate::ui::widgets::{divider_h, secondary_button};

fn nav_row(
    id: impl Into<gpui::ElementId>,
    label: String,
    count: Option<usize>,
    active: bool,
    indent: f32,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .pl(px(10.0 + indent))
        .pr(px(10.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .bg(if active {
            Theme::selection()
        } else {
            Theme::panel()
        })
        .text_color(if active {
            Theme::accent()
        } else {
            Theme::text_muted()
        })
        .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
        .flex()
        .items_center()
        .justify_between()
        .text_size(px(12.0))
        .cursor_pointer()
        .child(div().truncate().child(label))
        .when_some(count, |el, c| {
            el.child(
                div()
                    .text_size(px(11.0))
                    .text_color(Theme::text_faint())
                    .child(c.to_string()),
            )
        })
}

fn render_folder_nodes(
    nodes: &[FolderNode],
    depth: usize,
    active_view: &CatalogView,
    cx: &mut Context<DarkroomApp>,
) -> Vec<gpui::AnyElement> {
    let mut out = Vec::new();
    for node in nodes {
        let path = node.path.clone();
        let active = *active_view == CatalogView::Folder(path.clone());
        let id = gpui::ElementId::Name(format!("folder-{}", path).into());
        out.push(
            nav_row(
                id,
                format!("▸ {}", node.name),
                Some(node.photo_count),
                active,
                (depth as f32) * 12.0,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.catalog_view = CatalogView::Folder(path.clone());
                this.recompute_library_query();
                cx.notify();
            }))
            .into_any_element(),
        );
        if depth < 3 {
            out.extend(render_folder_nodes(
                &node.children,
                depth + 1,
                active_view,
                cx,
            ));
        }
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
    let dup_count: usize = app
        .duplicate_groups
        .iter()
        .map(|g| g.member_ids.len())
        .sum();
    let archive_count = app.archived_ids.len();
    let hidden_count = app.workspace.excluded_entry_ids.len();
    let (root_count, ref folder_nodes) = app.folder_tree;

    div()
        .w(px(248.0))
        .h_full()
        .flex_shrink_0()
        .bg(Theme::panel())
        .border_r_1()
        .border_color(Theme::border_subtle())
        .flex()
        .flex_col()
        // Header
        .child(
            div()
                .h(px(56.0))
                .px(px(14.0))
                .border_b_1()
                .border_color(Theme::border_subtle())
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(Theme::text())
                        .child("Catalog"),
                )
                .child(
                    div()
                        .id("side-add-folder")
                        .w(px(26.0))
                        .h(px(26.0))
                        .rounded(px(6.0))
                        .bg(Theme::panel_raised())
                        .border_1()
                        .border_color(Theme::border_subtle())
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(Theme::text_muted())
                        .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_catalog_manager(cx);
                        }))
                        .child("+"),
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
                .gap(px(4.0))
                // Primary scopes
                .child(
                    nav_row(
                        "nav-all",
                        "All photos".into(),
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
                        "Quick Collection".into(),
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
                        "Exact Duplicates".into(),
                        Some(dup_count),
                        app.catalog_view == CatalogView::Duplicates,
                        0.0,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.catalog_view = CatalogView::Duplicates;
                        this.recompute_library_query();
                        cx.notify();
                    })),
                )
                .when(archive_count > 0, |el| {
                    el.child(
                        nav_row(
                            "nav-archive",
                            "Archive".into(),
                            Some(archive_count),
                            app.catalog_view == CatalogView::Archive,
                            0.0,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.catalog_view = CatalogView::Archive;
                            this.recompute_library_query();
                            cx.notify();
                        })),
                    )
                })
                // Folders section
                .child(
                    div()
                        .pt(px(12.0))
                        .pb(px(4.0))
                        .px(px(6.0))
                        .text_size(px(10.5))
                        .text_color(Theme::text_faint())
                        .child("FOLDERS"),
                )
                .when(root_count > 0, |el| {
                    el.child(
                        nav_row(
                            "folder-root",
                            "Root".into(),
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
                .children(render_folder_nodes(folder_nodes, 0, &app.catalog_view, cx))
                // Collections / Albums / Smart Albums section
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
                                .text_size(px(10.5))
                                .text_color(Theme::text_faint())
                                .child("COLLECTIONS"),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .id("add-album-btn")
                                        .px(px(5.0))
                                        .py(px(1.0))
                                        .rounded(px(4.0))
                                        .text_size(px(10.5))
                                        .text_color(Theme::text_dim())
                                        .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let n = this.workspace.collections.len() + 1;
                                            let id = this.create_collection(
                                                "album",
                                                format!("Album {n}"),
                                                None,
                                                cx,
                                            );
                                            this.catalog_view = CatalogView::Album(id);
                                            this.recompute_library_query();
                                            cx.notify();
                                        }))
                                        .child("+ Album"),
                                )
                                .child(
                                    div()
                                        .id("add-smart-btn")
                                        .px(px(5.0))
                                        .py(px(1.0))
                                        .rounded(px(4.0))
                                        .text_size(px(10.5))
                                        .text_color(Theme::text_dim())
                                        .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                                        .cursor_pointer()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.smart_album_editor_open = true;
                                            cx.notify();
                                        }))
                                        .child("+ Smart"),
                                ),
                        ),
                )
                .children(app.workspace.collections.iter().map(|col| {
                    let cid = col.id.clone();
                    let is_smart = col.kind == "smart";
                    let is_target =
                        app.workspace.target_album_id.as_deref() == Some(col.id.as_str());
                    let active = if is_smart {
                        app.catalog_view == CatalogView::Smart(cid.clone())
                    } else {
                        app.catalog_view == CatalogView::Album(cid.clone())
                    };
                    let mut label = if is_smart {
                        format!("⚙ {}", col.name)
                    } else {
                        col.name.clone()
                    };
                    if is_target {
                        label.push_str(" [TARGET]");
                    }
                    let count = if is_smart {
                        None
                    } else {
                        Some(col.entry_ids.len())
                    };
                    nav_row(
                        gpui::ElementId::Name(format!("col-{}", cid).into()),
                        label,
                        count,
                        active,
                        0.0,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.catalog_view = if is_smart {
                            CatalogView::Smart(cid.clone())
                        } else {
                            CatalogView::Album(cid.clone())
                        };
                        this.recompute_library_query();
                        cx.notify();
                    }))
                    .into_any_element()
                }))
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
                                .text_size(px(10.5))
                                .text_color(Theme::text_faint())
                                .child("KEYWORDS"),
                        )
                        .child(
                            div()
                                .id("add-kw-btn")
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .text_size(px(10.5))
                                .text_color(Theme::text_dim())
                                .hover(|s| s.bg(Theme::panel_hover()).text_color(Theme::text()))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let n = this.workspace.keywords.len() + 1;
                                    this.add_keyword(format!("Keyword {n}"), cx);
                                }))
                                .child("+"),
                        ),
                )
                .children(app.workspace.keywords.iter().map(|kw| {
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
                    nav_row(
                        gpui::ElementId::Name(format!("kw-{}", kid).into()),
                        format!("# {}", kw.name),
                        Some(assigned_count),
                        assigned_all,
                        0.0,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_keyword_on_selection(&kid, cx);
                    }))
                    .into_any_element()
                })),
        )
        .child(divider_h())
        // Footer
        .child(
            div()
                .p(px(12.0))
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
                                .text_size(px(12.0))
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
                                .text_size(px(11.0))
                                .text_color(Theme::text_faint())
                                .child(format!("{} photos", app.entries.len())),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(
                            secondary_button("footer-manage", "Manage").on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.open_catalog_manager(cx);
                                },
                            )),
                        )
                        .when(quick_count > 0, |el| {
                            el.child(
                                secondary_button("footer-clear-quick", "Clear Quick").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.workspace.quick_entry_ids.clear();
                                        this.recompute_library_query();
                                        this.persist_workspace(cx);
                                        cx.notify();
                                    }),
                                ),
                            )
                        })
                        .when(hidden_count > 0, |el| {
                            el.child(
                                secondary_button(
                                    "footer-restore-hidden",
                                    format!("Restore hidden ({hidden_count})"),
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.workspace.excluded_entry_ids.clear();
                                    this.recompute_library_query();
                                    this.persist_workspace(cx);
                                    cx.notify();
                                })),
                            )
                        }),
                ),
        )
}
