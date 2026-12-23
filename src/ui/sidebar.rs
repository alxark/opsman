use gpui::{Context, Div, Pixels, Role, Stateful, div, prelude::*, px, svg};

use super::{Opsman, Palette, Status, header};
use crate::i18n::{self, Language};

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
        .gap_2()
        .rounded_md()
        .p_2()
        .border_1()
        .border_color(gpui::transparent_black())
        .focus_visible(|style| style.border_color(colors.accent))
}

impl Opsman {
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

        for (index, branch) in self.branches.iter().enumerate() {
            let connection = &branch.connection;
            tree = tree.child(
                row(
                    colors,
                    (connection.provider.id(), index),
                    connection.name.clone(),
                )
                .aria_level(1)
                .aria_expanded(branch.expanded)
                .hover(|style| style.bg(colors.hover))
                .child(
                    div()
                        .w(px(10.0))
                        .text_color(colors.muted)
                        .child(if branch.expanded { "▾" } else { "▸" }),
                )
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
                        .child(connection.name.clone()),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.toggle(index, cx))),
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
                    for &kind in session.resources() {
                        let selected = self
                            .selected
                            .as_ref()
                            .is_some_and(|s| s.index == index && s.kind == kind);
                        tree = tree.child(
                            row(colors, (kind.id, index), lang.get(kind.label).to_owned())
                                .aria_level(2)
                                .aria_selected(selected)
                                .ml_6()
                                .pl_5()
                                .when(selected, |row| {
                                    row.bg(colors.selection).text_color(colors.selected_text)
                                })
                                .when(!selected, |row| row.hover(|style| style.bg(colors.hover)))
                                .child(lang.get(kind.label))
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.select(index, kind, cx)),
                                ),
                        );
                    }
                }
            }
        }

        div()
            .w(width)
            .flex_none()
            .flex()
            .flex_col()
            .bg(colors.panel)
            .border_r_1()
            .border_color(colors.border)
            .child(header(colors).child(lang.get(i18n::CONNECTIONS)))
            .child(tree)
    }
}
