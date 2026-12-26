mod calendar;
mod input;
mod namespaces;
mod query;

use gpui::{
    AnimationExt, Context, Div, Entity, Pixels, Role, SpringAnimation, SpringConfig, Stateful,
    Toggled, anchored, deferred, div, point, prelude::*, px,
};

use super::{Opsman, Palette};
use crate::{
    core::{FilterKind, ResourceRow, ResourceTable},
    i18n::{self, Language, Text},
};
use calendar::Calendar;
pub(super) use input::{Changed, Input};
pub(super) use namespaces::{NamespaceFilter, Picker, namespace_filter};
pub(super) use query::Query;

#[derive(Default)]
struct Field {
    query: Query,
    input: Option<Entity<Input>>,
}

#[derive(Default)]
pub(super) struct Filters {
    fields: Vec<Field>,
    open: Option<usize>,
    calendar: Calendar,
    picker: Option<namespaces::Picker>,
}

impl Filters {
    pub fn new(table: &ResourceTable, cx: &mut Context<Opsman>) -> Self {
        let mut filters = Self::default();
        if table
            .columns
            .iter()
            .all(|&(_, kind)| kind == FilterKind::None)
        {
            return filters;
        }
        for (index, &(label, kind)) in table.columns.iter().enumerate() {
            let mut field = Field::default();
            if matches!(kind, FilterKind::Regex | FilterKind::Ip) {
                let hint = if kind == FilterKind::Regex {
                    i18n::REGEX_HINT
                } else {
                    i18n::IP_HINT
                };
                let input = cx.new(|cx| Input::new(label, hint, cx));
                cx.subscribe(&input, move |this, input, _: &Changed, cx| {
                    let query = Query::parse(kind, &input.read(cx).text);
                    this.update_filters(cx, |f| {
                        if let Some(field) = f.fields.get_mut(index)
                            && field.input.as_ref() == Some(&input)
                        {
                            field.query = query;
                        }
                    });
                })
                .detach();
                field.input = Some(input);
            }
            filters.fields.push(field);
        }
        filters
    }

    pub fn dismiss(&mut self) -> bool {
        self.picker.take().is_some() || self.open.take().is_some()
    }

    pub fn active(&self) -> bool {
        self.fields
            .iter()
            .any(|field| !matches!(field.query, Query::Any))
    }

    pub fn matches(&self, row: &ResourceRow) -> bool {
        self.fields
            .iter()
            .zip(&row.cells)
            .all(|(field, cell)| field.query.matches(cell))
    }

    pub fn error(&self) -> Option<Text> {
        self.fields.iter().find_map(|field| match field.query {
            Query::Invalid(error) => Some(error),
            _ => None,
        })
    }
}

fn filter_popup(id: &'static str, colors: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .occlude()
        .rounded_md()
        .shadow_lg()
        .bg(colors.background)
        .text_color(colors.text)
        .border_1()
        .border_color(colors.border)
        .p_2()
}

pub(super) fn button(
    id: impl Into<gpui::ElementId>,
    colors: &Palette,
    label: impl Into<gpui::SharedString>,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .tab_index(0)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .hover(|style| style.bg(colors.hover))
        .focus_visible(|style| style.bg(colors.selection).text_color(colors.selected_text))
}

pub(super) fn checkbox(
    id: impl Into<gpui::ElementId>,
    colors: &Palette,
    label: impl Into<gpui::SharedString>,
    checked: bool,
) -> Stateful<Div> {
    let label = label.into();
    let (off, on) = (colors.switch_off, colors.switch_on);
    let slide = SpringAnimation::new(SpringConfig::new(900., 60., 1.)).to(checked);
    let track = div()
        .relative()
        .flex_none()
        .w(px(42.))
        .h(px(24.))
        .rounded_full()
        .with_spring("switch", slide, move |track, phase| {
            track.bg(phase.interpolate_clamped(off, on)).child(
                div()
                    .absolute()
                    .top(px(2.))
                    .left(phase.interpolate_clamped(px(2.), px(20.)))
                    .size(px(20.))
                    .rounded_full()
                    .bg(gpui::white())
                    .shadow_sm(),
            )
        });
    button(id, colors, label.clone())
        .role(Role::Switch)
        .aria_toggled(if checked {
            Toggled::True
        } else {
            Toggled::False
        })
        .justify_start()
        .text_color(colors.text)
        .max_w_full()
        .gap_2()
        .min_h(px(36.))
        .px_2()
        .child(track)
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_ellipsis_middle()
                .child(label),
        )
}

impl Opsman {
    fn update_filters(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Filters)) {
        let Some(selected) = self.tabs.active_mut() else {
            return;
        };
        let Some(Ok(table)) = &selected.table else {
            return;
        };
        change(&mut selected.filters);
        if let Some(row) = selected.row.and_then(|i| table.rows.get(i))
            && selected.filters.error().is_none()
            && !selected.filters.matches(row)
        {
            selected.select_row(None);
        }
        cx.notify();
    }

    pub(super) fn reset_button(&self, lang: Language, cx: &mut Context<Self>) -> impl IntoElement {
        let title = lang.get(i18n::RESET_FILTERS);
        button("reset-filters", &self.colors, title)
            .flex_none()
            .px_2()
            .py_1()
            .text_xs()
            .text_color(self.colors.accent)
            .child(title)
            .on_click(cx.listener(|this, _, window, cx| {
                if let Some(selected) = this.tabs.active_mut()
                    && let Some(Ok(table)) = &selected.table
                {
                    selected.filters = Filters::new(table, cx);
                    window.focus(&this.focus, cx);
                    if selected.options.namespaces.is_empty() {
                        cx.notify();
                    } else {
                        selected.options = Default::default();
                        this.refresh_tab(cx);
                    }
                }
            }))
    }

    pub(super) fn filter_row(
        &self,
        table: &ResourceTable,
        widths: &[Pixels],
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let filters = &self.tabs.active()?.filters;
        if filters.fields.is_empty() {
            return None;
        }
        let colors = &self.colors;
        let mut row = div()
            .flex()
            .flex_none()
            .bg(colors.panel)
            .border_b_1()
            .border_color(colors.border)
            .text_xs();
        for (index, field) in filters.fields.iter().enumerate() {
            let (label, kind) = table.columns[index];
            let mut cell = div().w(widths[index]).flex_none().px_2().py_1();
            let mut control = div()
                .relative()
                .h(px(30.))
                .rounded_md()
                .border_1()
                .bg(colors.background)
                .border_color(colors.border);
            if let Some(input) = &field.input {
                if matches!(field.query, Query::Invalid(_)) {
                    control = control.border_color(colors.error);
                }
                control = control.child(input.clone());
            } else if kind != FilterKind::None {
                let open = filters.open == Some(index);
                let summary = match &field.query {
                    Query::Choices(choices) => choices
                        .iter()
                        .map(|&c| lang.get(c))
                        .collect::<Vec<_>>()
                        .join(", "),
                    Query::Dates(from, to) if from == to => from.to_string(),
                    Query::Dates(from, to) => format!("{from}–{to}"),
                    _ if kind == FilterKind::DateRange => lang.get(i18n::RANGE).to_owned(),
                    _ => lang.get(i18n::ALL).to_owned(),
                };
                let trigger = button(
                    ("filter", index),
                    colors,
                    format!("{}: {summary}", lang.get(label)),
                )
                .aria_expanded(open)
                .size_full()
                .px_2()
                .gap_1()
                .justify_between()
                .when(matches!(field.query, Query::Any), |b| {
                    b.text_color(colors.muted)
                })
                .child(div().min_w_0().truncate().child(summary))
                .child("▾")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.update_filters(cx, |f| {
                        f.open = (!open).then_some(index);
                        if kind == FilterKind::DateRange {
                            f.calendar = Calendar::new(&f.fields[index].query);
                        }
                    });
                }));
                control = control.child(trigger);
                if open {
                    let content = match kind {
                        FilterKind::Multi(choices) => {
                            self.choice_list(index, choices, &field.query, lang, cx)
                        }
                        _ => self.calendar(index, filters, lang, cx),
                    };
                    let popup = filter_popup("filter-popup", colors)
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.update_filters(cx, |f| f.open = None);
                        }))
                        .child(content)
                        .child(
                            button("clear-filter", colors, lang.get(i18n::RESET))
                                .h(px(26.))
                                .text_color(colors.accent)
                                .child(lang.get(i18n::RESET))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.update_filters(cx, |f| {
                                        f.fields[index].query = Query::Any;
                                        f.open = None;
                                    });
                                    window.focus(&this.focus, cx);
                                })),
                        );
                    control = control.child(
                        deferred(
                            anchored()
                                .snap_to_window_with_margin(px(6.))
                                .offset(point(px(0.), px(32.)))
                                .child(popup),
                        )
                        .priority(1),
                    );
                }
            } else {
                row = row.child(cell);
                continue;
            }
            cell = cell.child(control);
            row = row.child(cell);
        }
        Some(row)
    }

    fn choice_list(
        &self,
        index: usize,
        choices: &[Text],
        query: &Query,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .w(px(196.))
            .children(choices.iter().enumerate().map(|(i, &choice)| {
                let selected = matches!(query, Query::Choices(items) if items.contains(&choice));
                let title = lang.get(choice);
                checkbox(("choice", i), &self.colors, title, selected).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.update_filters(cx, |f| f.fields[index].query.toggle(choice));
                    },
                ))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Cell;

    #[test]
    fn filters_intersect_columns_but_accept_any_selected_label() {
        let row = |name: &str, status| ResourceRow {
            actions: Vec::new(),
            state: None,
            cells: vec![Cell::Value(name.into()), Cell::Label(status)],
            details: vec![],
        };
        let mut filters = Filters::default();
        filters.fields.push(Field {
            query: Query::parse(FilterKind::Regex, r"^worker-\d+$"),
            input: None,
        });
        filters.fields.push(Field::default());
        filters.fields[1].query.toggle(i18n::READY);
        filters.fields[1].query.toggle(i18n::UNKNOWN);
        assert!(filters.matches(&row("worker-1", i18n::UNKNOWN)));
        assert!(filters.matches(&row("worker-2", i18n::READY)));
        assert!(!filters.matches(&row("worker-2", i18n::NOT_READY)));
        assert!(!filters.matches(&row("old-worker-1", i18n::READY)));
        filters.fields[1].query.toggle(i18n::READY);
        filters.fields[1].query.toggle(i18n::UNKNOWN);
        assert!(filters.matches(&row("worker-2", i18n::NOT_READY)));
        filters.fields[0].query = Query::parse(FilterKind::Regex, "[");
        assert_eq!(filters.error(), Some(i18n::INVALID_REGEX));
    }
}
