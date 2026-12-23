use gpui::{Context, Div, FontWeight, Pixels, Role, div, prelude::*, px, relative};

use super::{Column, Opsman, Palette, Resize, Settings, header};
use crate::config::Layout;
use crate::i18n::{self, Language};

const MIN_COLUMN: Pixels = px(96.0);

fn side_width(available: Pixels, layout: Layout, open: bool) -> Pixels {
    if open && layout == Layout::Vertical {
        (available * 0.4).clamp(px(180.0), px(420.0))
    } else {
        px(0.0)
    }
}

fn column_width(available: Pixels, count: usize, requested: Option<Pixels>) -> Pixels {
    match requested {
        Some(width) => width.max(MIN_COLUMN),
        None => (available / count as f32).max(px(184.0)),
    }
}

fn message(colors: &Palette, text: &'static str) -> Div {
    div()
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .text_center()
        .text_color(colors.muted)
        .p_5()
        .child(text)
}

fn cell(width: Pixels, value: impl IntoElement) -> Div {
    div()
        .relative()
        .flex_none()
        .w(width)
        .px_3()
        .py_2()
        .child(value)
}

fn table_row(colors: &Palette) -> Div {
    div().flex().border_b_1().border_color(colors.row_border)
}

impl Opsman {
    pub(super) fn workspace(
        &self,
        lang: Language,
        available: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = &self.colors;
        let body = div().flex_1().min_w_0().flex().flex_col();
        let Some(selected) = &self.selected else {
            return body
                .child(header(colors).child(lang.get(i18n::RESOURCES)))
                .child(message(colors, lang.get(i18n::SELECT_RESOURCE)));
        };
        let connection = &self.branches[selected.index].connection;
        let body = body.child(
            header(colors)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_ellipsis_middle()
                        .text_color(colors.muted)
                        .child(connection.name.clone()),
                )
                .child(div().text_color(colors.separator).child("/"))
                .child(div().flex_none().child(lang.get(selected.kind.label)))
                .when(selected.filters.active(), |bar| {
                    bar.child(div().flex_1()).child(self.reset_button(lang, cx))
                }),
        );
        match &selected.table {
            None => body.child(message(colors, lang.get(i18n::LOADING))),
            Some(Err(error)) => {
                body.child(message(colors, lang.get(*error)).text_color(colors.error))
            }
            Some(Ok(table)) => {
                let layout = cx.global::<Settings>().layout;
                let filters = &selected.filters;
                let mut visible = table
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| filters.matches(row))
                    .peekable();
                let empty = visible.peek().is_none();
                let details = selected
                    .row
                    .filter(|_| filters.error().is_none())
                    .and_then(|index| self.details(table, index, cx));
                let side = side_width(available, layout, details.is_some());
                let count = table.columns.len();
                let mut widths = Vec::with_capacity(count);
                let mut columns = table_row(colors)
                    .flex_none()
                    .bg(colors.panel)
                    .font_weight(FontWeight::SEMIBOLD);
                for (index, &(label, _)) in table.columns.iter().enumerate() {
                    let column = Column {
                        provider: connection.provider.id(),
                        resource: selected.kind.id,
                        index,
                    };
                    let width = column_width(
                        available - side,
                        count,
                        self.column_widths.get(&column).copied(),
                    );
                    widths.push(width);
                    let title = lang.get(label);
                    let mut heading = cell(width, title);
                    if count > 1 {
                        let divider = self
                            .divider(Resize::Column(column), width, cx)
                            .aria_label(format!("{}: {title}", lang.get(i18n::COLUMN_WIDTH)))
                            .aria_min_numeric_value(MIN_COLUMN.into())
                            .right_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(div().w(px(1.0)).h(px(18.0)).bg(colors.separator));
                        heading = heading.child(divider);
                    }
                    columns = columns.child(heading);
                }
                let rows = div()
                    .id(("resources", selected.index))
                    .role(if table.rows.iter().any(|r| !r.details.is_empty()) {
                        Role::ListBox
                    } else {
                        Role::List
                    })
                    .aria_label(lang.get(selected.kind.label))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(visible.map(|(index, row)| {
                        let active = selected.row == Some(index);
                        table_row(colors)
                            .id(("resource-row", index))
                            .role(Role::ListItem)
                            .when(!row.details.is_empty(), |item| {
                                item.role(Role::ListBoxOption)
                                    .when_some(row.cells.first(), |item, name| {
                                        item.aria_label(name.display(lang).to_owned())
                                    })
                                    .aria_selected(active)
                                    .tab_index(0)
                                    .cursor_pointer()
                                    .when(active, |item| {
                                        item.bg(colors.selection).text_color(colors.selected_text)
                                    })
                                    .when(!active, |item| {
                                        item.hover(|style| style.bg(colors.hover))
                                    })
                                    .focus_visible(|style| style.border_color(colors.accent))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(selected) = &mut this.selected {
                                            selected.row = Some(index);
                                            cx.notify();
                                        }
                                    }))
                            })
                            .children(
                                row.cells.iter().zip(&widths).map(|(value, &width)| {
                                    cell(width, value.display(lang).to_owned())
                                }),
                            )
                    }));
                let list = div()
                    .id(("table", selected.index))
                    .when(!empty, |list| list.flex_1())
                    .when(empty, |list| list.flex_none())
                    .min_w_0()
                    .min_h_0()
                    .overflow_x_scroll()
                    .child(
                        div()
                            .when(!empty, |inner| inner.h_full())
                            .min_w(widths.iter().copied().sum::<Pixels>())
                            .flex()
                            .flex_col()
                            .child(columns)
                            .children(self.filter_row(table, &widths, lang, cx))
                            .when(!empty, |inner| inner.child(rows)),
                    );
                let list = div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(list)
                    .when(empty, |body| {
                        let error = filters.error();
                        let fallback = if table.rows.is_empty() {
                            i18n::EMPTY
                        } else {
                            i18n::NO_MATCHES
                        };
                        body.child(
                            message(colors, lang.get(error.unwrap_or(fallback)))
                                .when(error.is_some(), |m| m.text_color(colors.error)),
                        )
                    });
                body.child(
                    div()
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .when(layout == Layout::Horizontal, |split| split.flex_col())
                        .child(list)
                        .when_some(details, |split, panel| {
                            split.child(match layout {
                                Layout::Vertical => panel.w(side).border_l_1(),
                                Layout::Horizontal => panel.h(relative(0.45)).border_t_1(),
                            })
                        }),
                )
            }
        }
    }
}

#[test]
fn only_vertical_details_take_width_from_the_table() {
    assert_eq!(side_width(px(800.0), Layout::Vertical, false), px(0.0));
    assert_eq!(side_width(px(800.0), Layout::Horizontal, true), px(0.0));
    assert_eq!(side_width(px(800.0), Layout::Vertical, true), px(320.0));
    assert_eq!(side_width(px(360.0), Layout::Vertical, true), px(180.0));
}

#[test]
fn columns_start_even_and_respect_manual_widths_in_narrow_windows() {
    assert_eq!(column_width(px(800.0), 4, None), px(200.0));
    assert_eq!(column_width(px(360.0), 4, None), px(184.0));
    assert_eq!(column_width(px(360.0), 4, Some(px(320.0))), px(320.0));
    assert_eq!(column_width(px(800.0), 4, Some(px(-10.0))), MIN_COLUMN);
}
