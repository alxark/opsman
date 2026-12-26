use gpui::{
    Context, Div, DragMoveEvent, Empty, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent,
    Pixels, Point, Role, div, prelude::*, px, relative, rgb,
};

use super::{Column, Opsman, Palette, Resize, Settings};
use crate::config::Layout;
use crate::i18n::{self, Language, Text};

const MIN_COLUMN: Pixels = px(96.0);
const MIN_DETAILS: Pixels = px(180.);
const MIN_HEIGHT_RATIO: f32 = 0.2;
const MAX_HEIGHT_RATIO: f32 = 0.8;

fn side_width(available: Pixels, layout: Layout, open: bool, requested: Option<Pixels>) -> Pixels {
    if open && layout == Layout::Vertical {
        requested
            .unwrap_or_else(|| (available * 0.4).min(px(420.)))
            .clamp(MIN_DETAILS, max_details_width(available))
    } else {
        px(0.0)
    }
}

fn max_details_width(available: Pixels) -> Pixels {
    (available - px(160.)).max(MIN_DETAILS)
}

#[derive(Clone, Copy)]
struct DetailsDrag {
    tab: (usize, &'static str),
    layout: Layout,
    width: Pixels,
    height: f32,
}

impl DetailsDrag {
    fn coordinate(self, position: Point<Pixels>) -> Pixels {
        match self.layout {
            Layout::Vertical => position.x,
            Layout::Horizontal => position.y,
        }
    }

    fn moved(mut self, delta: Pixels, height: Pixels) -> Self {
        match self.layout {
            Layout::Vertical => self.width -= delta,
            Layout::Horizontal => self.height -= delta / height.max(px(1.)),
        }
        self
    }

    fn apply(self, view: &mut Opsman, available: Pixels, cx: &mut Context<Opsman>) {
        let Some(tab) = view.tabs.active_mut() else {
            return;
        };
        if self.tab != (tab.index, tab.kind.id) || self.layout != cx.global::<Settings>().layout {
            return;
        }
        match self.layout {
            Layout::Vertical => {
                tab.details_width =
                    Some(self.width.clamp(MIN_DETAILS, max_details_width(available)));
            }
            Layout::Horizontal => {
                tab.details_height = self.height.clamp(MIN_HEIGHT_RATIO, MAX_HEIGHT_RATIO);
            }
        }
        cx.notify();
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

fn state_counts(states: impl Iterator<Item = Text>) -> Vec<(Text, usize)> {
    let mut counts = Vec::new();
    for state in states {
        if let Some((_, count)) = counts.iter_mut().find(|(label, _)| *label == state) {
            *count += 1;
        } else {
            counts.push((state, 1));
        }
    }
    sort_counts(&mut counts);
    counts
}

pub(super) fn sort_counts(counts: &mut [(Text, usize)]) {
    counts.sort_by_key(|&(state, _)| match state {
        i18n::RUNNING | i18n::HEALTHY | i18n::ENABLED => 0,
        i18n::SUCCEEDED => 1,
        i18n::PARTIAL | i18n::PENDING => 2,
        i18n::UNAVAILABLE | i18n::FAILED | i18n::NOT_READY_COUNT => 3,
        i18n::SUSPENDED => 4,
        _ => 5,
    });
}

pub(super) fn stacked_bar(
    colors: &Palette,
    lang: Language,
    counts: &[(Text, usize)],
) -> (Div, Div, usize) {
    let total: usize = counts.iter().map(|(_, count)| count).sum();
    let mut bar = div()
        .flex()
        .h(px(8.))
        .bg(colors.border)
        .rounded_md()
        .overflow_hidden();
    let mut labels = div().flex().flex_wrap().items_center().gap_1();
    for &(state, count) in counts {
        let color = match state {
            i18n::RUNNING | i18n::HEALTHY | i18n::ENABLED => rgb(0x24a574),
            i18n::SUCCEEDED => colors.accent,
            i18n::PARTIAL | i18n::PENDING => rgb(0xe4a11b),
            i18n::UNAVAILABLE | i18n::FAILED | i18n::NOT_READY_COUNT => colors.error,
            _ => colors.muted,
        };
        bar = bar.child(
            div()
                .w(relative(count as f32 / total as f32))
                .h_full()
                .bg(color),
        );
        labels = labels.child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .rounded_md()
                .bg(color.opacity(0.15))
                .px_2()
                .py_1()
                .child(div().size(px(8.)).rounded_full().bg(color))
                .child(format!("{}: {count}", lang.get(state))),
        );
    }
    (bar, labels, total)
}

fn summary(colors: &Palette, lang: Language, states: impl Iterator<Item = Text>) -> Div {
    let (bar, labels, total) = stacked_bar(colors, lang, &state_counts(states));
    div()
        .flex()
        .flex_col()
        .text_xs()
        .flex_none()
        .gap_1()
        .px_2()
        .pb_2()
        .bg(colors.panel)
        .border_b_1()
        .border_color(colors.border)
        .child(
            labels
                .child(div().flex_1())
                .child(format!("{}: {total}", lang.get(i18n::TOTAL))),
        )
        .child(bar)
}

impl Opsman {
    fn details_split(
        &self,
        split: Div,
        panel: Div,
        drag: DetailsDrag,
        available: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let lang = cx.global::<Settings>().language;
        let handle = self
            .splitter("details-divider".into(), drag.layout)
            .aria_label(lang.get(i18n::DETAILS_SIZE))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, _| {
                    this.grab_offset = drag.coordinate(event.position);
                }),
            )
            .on_drag(drag, |_, _, _, cx| cx.new(|_| Empty))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let mut next = drag;
                match (drag.layout, event.keystroke.key.as_str()) {
                    (Layout::Vertical, "left") => next.width += px(16.),
                    (Layout::Vertical, "right") => next.width -= px(16.),
                    (Layout::Horizontal, "up") => next.height += 0.05,
                    (Layout::Horizontal, "down") => next.height -= 0.05,
                    _ => return,
                }
                next.apply(this, available, cx);
            }));
        let (panel, handle) = match drag.layout {
            Layout::Vertical => (
                panel.w(drag.width).border_l_1(),
                handle
                    .left(px(-5.))
                    .aria_numeric_value(drag.width.into())
                    .aria_min_numeric_value(MIN_DETAILS.into())
                    .aria_max_numeric_value(max_details_width(available).into()),
            ),
            Layout::Horizontal => (
                panel.h(relative(drag.height)).border_t_1(),
                handle
                    .top(px(-5.))
                    .aria_numeric_value((drag.height * 100.).into())
                    .aria_min_numeric_value((MIN_HEIGHT_RATIO * 100.).into())
                    .aria_max_numeric_value((MAX_HEIGHT_RATIO * 100.).into()),
            ),
        };
        split
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DetailsDrag>, _, cx| {
                    let start = *event.drag(cx);
                    let delta = start.coordinate(event.event.position) - this.grab_offset;
                    start
                        .moved(delta, event.bounds.size.height)
                        .apply(this, available, cx);
                }),
            )
            .child(panel.relative().child(handle))
    }

    pub(super) fn workspace(
        &self,
        lang: Language,
        available: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = &self.colors;
        let body = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .children(self.tab_strip(Layout::Horizontal, lang, cx));
        let Some(panel) = self.tab_panel(lang, cx) else {
            return body.child(message(colors, lang.get(i18n::SELECT_RESOURCE)));
        };
        let Some(selected) = self.tabs.active() else {
            return body.child(panel.children(self.tabs.active_view()));
        };
        let connection = &self.branches[selected.index].connection;
        let panel = panel.when(
            selected.kind.namespaced && selected.table.is_some(),
            |panel| panel.child(self.namespace_bar(selected, lang, cx)),
        );
        let panel = match &selected.table {
            None => panel.child(message(colors, lang.get(i18n::LOADING))),
            Some(Err(error)) => {
                panel.child(message(colors, lang.get(*error)).text_color(colors.error))
            }
            Some(Ok(table)) => {
                let layout = cx.global::<Settings>().layout;
                let filters = &selected.filters;
                let visible = table
                    .rows
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| filters.matches(row))
                    .collect::<Vec<_>>();
                let empty = visible.is_empty();
                let panel = panel.when(selected.kind.namespaced, |panel| {
                    panel.child(summary(
                        colors,
                        lang,
                        visible.iter().filter_map(|(_, row)| row.state),
                    ))
                });
                let details = selected
                    .row
                    .filter(|_| filters.error().is_none())
                    .and_then(|index| self.details(table, index, cx));
                let side = side_width(available, layout, details.is_some(), selected.details_width);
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
                    .track_scroll(&selected.rows_scroll)
                    .role(if table.rows.iter().any(|r| r.has_details()) {
                        Role::ListBox
                    } else {
                        Role::List
                    })
                    .aria_label(lang.get(selected.kind.label))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(visible.into_iter().map(|(index, row)| {
                        let active = selected.row == Some(index);
                        table_row(colors)
                            .id(("resource-row", index))
                            .role(Role::ListItem)
                            .when(row.has_details(), |item| {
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
                                        if let Some(selected) = this.tabs.active_mut() {
                                            selected.select_row(Some(index));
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
                    .track_scroll(&selected.table_scroll)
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
                panel.child(
                    div()
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .when(layout == Layout::Horizontal, |split| split.flex_col())
                        .child(list)
                        .when_some(details, |split, panel| {
                            let drag = DetailsDrag {
                                tab: (selected.index, selected.kind.id),
                                layout,
                                width: side,
                                height: selected.details_height,
                            };
                            self.details_split(split, panel, drag, available, cx)
                        }),
                )
            }
        };
        body.child(panel)
    }
}

#[test]
fn summary_counts_only_the_states_in_the_visible_rows() {
    let states = [i18n::FAILED, i18n::RUNNING, i18n::RUNNING, i18n::FAILED];
    assert_eq!(
        state_counts(states.into_iter()),
        [(i18n::RUNNING, 2), (i18n::FAILED, 2)]
    );
    assert!(state_counts(std::iter::empty()).is_empty());
    assert_eq!(
        state_counts([i18n::INACTIVE, i18n::PARTIAL, i18n::HEALTHY].into_iter()),
        [(i18n::HEALTHY, 1), (i18n::PARTIAL, 1), (i18n::INACTIVE, 1)]
    );
}

#[test]
fn dragging_toward_the_table_expands_details_from_the_original_size() {
    let start = DetailsDrag {
        tab: (0, "pods"),
        layout: Layout::Vertical,
        width: px(320.),
        height: 0.45,
    };
    let delta = gpui::point(px(-40.), px(-60.));
    let right = start.moved(start.coordinate(delta), px(400.));
    assert_eq!(right.width, px(360.));
    assert_eq!(right.height, start.height);
    let start = DetailsDrag {
        layout: Layout::Horizontal,
        ..start
    };
    let bottom = start.moved(start.coordinate(delta), px(400.));
    assert!((bottom.height - 0.60).abs() < f32::EPSILON);
    assert_eq!(bottom.width, start.width);
}

#[test]
fn only_vertical_details_take_width_from_the_table() {
    assert_eq!(
        side_width(px(800.0), Layout::Vertical, false, Some(px(500.))),
        px(0.0)
    );
    assert_eq!(
        side_width(px(800.0), Layout::Horizontal, true, Some(px(500.))),
        px(0.0)
    );
    assert_eq!(
        side_width(px(800.0), Layout::Vertical, true, None),
        px(320.0)
    );
    assert_eq!(
        side_width(px(360.0), Layout::Vertical, true, None),
        px(180.0)
    );
    assert_eq!(
        side_width(px(800.), Layout::Vertical, true, Some(px(520.))),
        px(520.)
    );
    assert_eq!(
        side_width(px(360.), Layout::Vertical, true, Some(px(520.))),
        px(200.)
    );
}

#[test]
fn columns_start_even_and_respect_manual_widths_in_narrow_windows() {
    assert_eq!(column_width(px(800.0), 4, None), px(200.0));
    assert_eq!(column_width(px(360.0), 4, None), px(184.0));
    assert_eq!(column_width(px(360.0), 4, Some(px(320.0))), px(320.0));
    assert_eq!(column_width(px(800.0), 4, Some(px(-10.0))), MIN_COLUMN);
}
