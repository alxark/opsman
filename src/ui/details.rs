use gpui::{Context, Div, Role, Window, div, prelude::*, px};

use super::{Opsman, Settings, header};
use crate::{core::ResourceTable, i18n};

impl Opsman {
    pub(super) fn close_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.as_mut().and_then(|s| s.row.take()).is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    pub(super) fn details(
        &self,
        table: &ResourceTable,
        index: usize,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let row = table.rows.get(index)?;
        let colors = &self.colors;
        let lang = cx.global::<Settings>().language;
        let title = row.cells.first().map_or_else(
            || lang.get(i18n::DETAILS).to_owned(),
            |name| format!("{} · {}", lang.get(i18n::DETAILS), name.display(lang)),
        );
        let close = div()
            .id("close-details")
            .role(Role::Button)
            .aria_label(lang.get(i18n::CLOSE_DETAILS))
            .tab_index(0)
            .cursor_pointer()
            .size(px(28.0))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .hover(|style| style.bg(colors.hover))
            .focus_visible(|style| style.bg(colors.selection))
            .child("×")
            .on_click(cx.listener(|this, _, window, cx| this.close_details(window, cx)));
        let fields = table
            .columns
            .iter()
            .map(|&(label, _)| label)
            .zip(&row.cells)
            .chain(row.details.iter().map(|(key, value)| (*key, value)));
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .min_w_0()
                .min_h_0()
                .border_color(colors.border)
                .child(
                    header(colors)
                        .h(px(40.0))
                        .px_3()
                        .justify_between()
                        .bg(colors.panel)
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_ellipsis_middle()
                                .child(title.clone()),
                        )
                        .child(close),
                )
                .child(
                    div()
                        .id(("resource-details", index))
                        .role(Role::Region)
                        .aria_label(title)
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .children(fields.map(|(key, value)| {
                                    div()
                                        .flex_1()
                                        .min_w(px(176.0))
                                        .px_3()
                                        .py_2()
                                        .border_b_1()
                                        .border_color(colors.row_border)
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(colors.muted)
                                                .child(lang.get(key)),
                                        )
                                        .child(div().child(value.display(lang).to_owned()))
                                })),
                        ),
                ),
        )
    }
}
