use gpui::{
    Bounds, Context, Div, Pixels, Point, Role, Size, Stateful, canvas, div, fill, point,
    prelude::*, px, size, svg,
};

use super::{Opsman, Palette, Status, header};
use crate::core::{ResourceKind, overview::Overview};
use crate::i18n::{self, Language};

const FOLDER_ICON: &[u8] = include_bytes!("../../assets/icons/folder.svg");

fn row(colors: &Palette, id: (&'static str, usize), label: String) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::TreeItem)
        .aria_label(label)
        .tab_index(0)
        .cursor_pointer()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .rounded_md()
        .p(px(6.))
        .border_1()
        .border_color(gpui::transparent_black())
        .focus_visible(|style| style.border_color(colors.accent))
}

fn guide_dots(area: Size<Pixels>, last: bool) -> impl Iterator<Item = Point<Pixels>> {
    let pitch = px(4.);
    let mid = area.height / 2.;
    let rows = (mid / pitch).round().max(1.) as usize;
    let columns = (area.width / pitch) as usize;
    let step = mid / rows as f32;
    let vertical = if last { rows } else { rows * 2 };
    (0..vertical)
        .map(move |i| point(pitch / 2., step * (i as f32 + 0.5)))
        .chain((1..columns).map(move |i| point(pitch * (i as f32 + 0.5), mid)))
}

fn tree_guide(colors: &Palette, last: bool, continue_parent: bool) -> impl IntoElement {
    let color = colors.separator;
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            for center in guide_dots(bounds.size, last) {
                let dot = Bounds::centered_at(bounds.origin + center, size(px(2.), px(2.)));
                window.paint_quad(fill(dot, color).corner_radii(px(1.)));
            }
            if continue_parent {
                for center in guide_dots(size(px(0.), bounds.size.height), false) {
                    let dot = Bounds::centered_at(
                        bounds.origin + center - point(px(26.), px(0.)),
                        size(px(2.), px(2.)),
                    );
                    window.paint_quad(fill(dot, color).corner_radii(px(1.)));
                }
            }
        },
    )
    .ml_8()
    .w_4()
    .flex_none()
}

#[test]
fn last_branch_stops_at_the_row_midpoint() {
    let area = size(px(16.), px(32.));
    let middle = point(px(14.), px(16.));
    assert!(guide_dots(area, true).any(|p| p == middle));
    assert!(guide_dots(area, true).all(|p| p.y <= middle.y));
    assert!(guide_dots(area, false).any(|p| p.y > middle.y));
}

fn folder_icon(colors: &Palette) -> impl IntoElement {
    svg()
        .data(FOLDER_ICON)
        .size(px(16.0))
        .text_color(colors.muted)
        .flex_none()
}

fn disclosure(colors: &Palette, expanded: bool) -> Div {
    div()
        .w(px(10.0))
        .flex_none()
        .text_color(colors.muted)
        .child(if expanded { "▾" } else { "▸" })
}

fn leaf(
    colors: &Palette,
    id: (&'static str, usize),
    title: &'static str,
    selected: bool,
) -> Stateful<Div> {
    row(colors, id, title.to_owned())
        .aria_selected(selected)
        .flex_1()
        .min_w_0()
        .when(selected, |row| {
            row.bg(colors.selection).text_color(colors.selected_text)
        })
        .when(!selected, |row| row.hover(|style| style.bg(colors.hover)))
        .child(folder_icon(colors))
        .child(div().min_w_0().truncate().child(title))
}

impl Opsman {
    fn resource_row(
        &self,
        index: usize,
        kind: ResourceKind,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = &self.colors;
        let selected = self
            .tabs
            .active()
            .is_some_and(|s| s.index == index && s.kind == kind && s.object.is_none());
        leaf(colors, (kind.id, index), lang.get(kind.label), selected).on_click(
            cx.listener(move |this, _, window, cx| this.open_tab(index, kind, window, cx)),
        )
    }

    pub(super) fn sidebar(
        &self,
        width: Pixels,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = &self.colors;
        let mut tree = div()
            .id("connections")
            .role(Role::Tree)
            .aria_label(lang.get(i18n::CONNECTIONS))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_2()
            .children(
                self.messages
                    .iter()
                    .map(|message| div().p_2().child(lang.get(*message))),
            );

        let mut visible = false;
        for (index, branch) in self.branches.iter().enumerate() {
            let connection = &branch.connection;
            if self.profile_hidden(connection) {
                continue;
            }
            visible = true;
            let display = self.connection_label(connection);
            let cluster = connection.provider.is_cluster();
            let selected = self.tabs.overview_active(index, Overview::Cluster);
            let expanded = branch.expanded;
            let toggle = lang.get(if expanded {
                i18n::COLLAPSE
            } else {
                i18n::EXPAND
            });
            tree = tree.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .child(
                        super::filters::button(
                            ("expand", index),
                            colors,
                            format!("{toggle} {display}"),
                        )
                        .aria_expanded(expanded)
                        .flex_none()
                        .w(px(26.))
                        .h(px(34.))
                        .child(disclosure(colors, expanded))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_expanded(index, !expanded, cx)
                        })),
                    )
                    .child(
                        row(
                            colors,
                            (connection.provider.id(), index),
                            match &branch.subtype {
                                Some(namespace) => format!("{display} [{namespace}]"),
                                None => display.clone(),
                            },
                        )
                        .aria_level(1)
                        .aria_expanded(branch.expanded)
                        .aria_selected(selected)
                        .flex_1()
                        .min_w_0()
                        .when(selected, |row| {
                            row.bg(colors.selection).text_color(colors.selected_text)
                        })
                        .when(!selected, |row| row.hover(|style| style.bg(colors.hover)))
                        .child(
                            svg()
                                .data(connection.provider.icon())
                                .size(px(21.0))
                                .flex_none()
                                .text_color(colors.accent),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_ellipsis_middle()
                                .child(display),
                        )
                        .when_some(branch.subtype.as_deref(), |row, namespace| {
                            row.child(
                                div()
                                    .italic()
                                    .text_xs()
                                    .ml_1()
                                    .min_w_0()
                                    .max_w(gpui::relative(0.5))
                                    .truncate()
                                    .text_ellipsis_middle()
                                    .child(format!("[{namespace}]")),
                            )
                        })
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                if cluster {
                                    this.open_overview(index, Overview::Cluster, window, cx)
                                } else {
                                    this.set_expanded(index, !expanded, cx)
                                }
                            },
                        )),
                    ),
            );
            if !branch.expanded {
                continue;
            }
            let hint = || {
                div()
                    .pl_8()
                    .pr_2()
                    .py_2()
                    .text_xs()
                    .text_color(colors.muted)
            };
            match &branch.status {
                Status::Disconnected => {}
                Status::Connecting => tree = tree.child(hint().child(lang.get(i18n::CONNECTING))),
                Status::Failed(message) => {
                    tree = tree
                        .child(hint().text_color(colors.error).child(lang.get(*message)))
                        .child(hint().child(lang.get(i18n::RETRY)));
                }
                Status::Connected(session) => {
                    let resources = session.resources();
                    let folders = &branch.folders;
                    for (position, &kind) in resources.iter().enumerate() {
                        let last = folders.is_empty() && position + 1 == resources.len();
                        tree = tree.child(
                            div()
                                .flex()
                                .child(tree_guide(colors, last, false))
                                .child(self.resource_row(index, kind, lang, cx).aria_level(2)),
                        );
                    }
                    for (position, &(folder, expanded)) in folders.iter().enumerate() {
                        let title = lang.get(folder.label);
                        let toggle = row(colors, (folder.id, index), title.to_owned())
                            .aria_level(2)
                            .aria_expanded(expanded)
                            .flex_1()
                            .min_w_0()
                            .hover(|style| style.bg(colors.hover))
                            .child(disclosure(colors, expanded))
                            .child(folder_icon(colors))
                            .child(div().min_w_0().truncate().child(title))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let (_, open) = &mut this.branches[index].folders[position];
                                *open = !*open;
                                cx.notify();
                            }));
                        tree = tree.child(
                            div()
                                .flex()
                                .child(tree_guide(colors, position + 1 == folders.len(), false))
                                .child(toggle),
                        );
                        if expanded {
                            if let Some(page) = folder.overview {
                                let overview = leaf(
                                    colors,
                                    ("storage-overview", index),
                                    lang.get(i18n::OVERVIEW),
                                    self.tabs.overview_active(index, page),
                                )
                                .aria_level(3)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_overview(index, page, window, cx)
                                }));
                                tree = tree.child(
                                    div()
                                        .flex()
                                        .pl(px(26.))
                                        .child(tree_guide(
                                            colors,
                                            false,
                                            position + 1 < folders.len(),
                                        ))
                                        .child(overview),
                                );
                            }
                            for (i, &kind) in folder.kinds.iter().enumerate() {
                                tree = tree.child(
                                    div()
                                        .flex()
                                        .pl(px(26.))
                                        .child(tree_guide(
                                            colors,
                                            i + 1 == folder.kinds.len(),
                                            position + 1 < folders.len(),
                                        ))
                                        .child(
                                            self.resource_row(index, kind, lang, cx).aria_level(3),
                                        ),
                                );
                            }
                        }
                    }
                }
            }
        }

        if !visible && !self.branches.is_empty() {
            tree = tree.child(
                div()
                    .p_2()
                    .text_color(colors.muted)
                    .child(lang.get(i18n::ALL_HIDDEN)),
            );
        }
        div()
            .w(width)
            .flex_none()
            .flex()
            .flex_col()
            .bg(colors.panel)
            .border_r_1()
            .border_color(colors.border)
            .child(
                header(colors)
                    .h(px(48.0))
                    .px_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(lang.get(i18n::CONNECTIONS)),
                    )
                    .child(
                        super::filters::button("profiles", colors, lang.get(i18n::PROFILES))
                            .flex_none()
                            .size(px(32.))
                            .text_lg()
                            .child("⚙")
                            .on_click(cx.listener(|_, _, _, cx| {
                                let owner = cx.weak_entity();
                                cx.defer(move |cx| super::profiles::open(owner, cx));
                            })),
                    ),
            )
            .child(tree)
    }
}
