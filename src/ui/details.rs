mod diagnostics;
pub(super) use diagnostics::Diagnostics;

use gpui::{Context, Div, Pixels, Role, Window, div, prelude::*, px};

use super::{
    Opsman, Settings,
    filters::{button, checkbox},
    header,
};
use crate::{
    config::Layout,
    core::{Cell, LogChoice, ResourceAction, ResourceTable, combine_logs},
    i18n,
};

fn field_columns(layout: Layout, available: Pixels) -> u16 {
    match layout {
        Layout::Vertical => 1,
        Layout::Horizontal => ((available / px(176.)) as u16).clamp(1, 3),
    }
}

pub(super) struct LogPicker {
    action: usize,
    checked: Vec<bool>,
}

impl Opsman {
    pub(super) fn close_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.active().is_some_and(|tab| tab.object.is_some()) {
            self.close_active_tab(window, cx);
            return;
        }
        if let Some(tab) = self.tabs.active_mut()
            && tab.row.is_some()
        {
            tab.select_row(None);
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    fn log_action(
        &self,
        position: usize,
        title: &str,
        all_label: i18n::Text,
        choices: &[LogChoice],
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = &self.colors;
        let lang = cx.global::<Settings>().language;
        let logs = lang.get(i18n::LOGS);
        let open = |id: &'static str, label: String, selected: Vec<LogChoice>| {
            let title = title.to_owned();
            button((id, position), colors, label.clone())
                .min_w_0()
                .border_1()
                .border_color(colors.border)
                .px_2()
                .py_1()
                .text_color(colors.accent)
                .child(div().truncate().text_ellipsis_middle().child(label))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(tab) = this.tabs.active()
                        && let Some((title, source)) = combine_logs(&title, selected.clone(), lang)
                    {
                        this.open_logs(tab.index, title, source, window, cx);
                    }
                }))
        };
        let group = div().min_w_0().flex().flex_col().items_start().gap_1();
        if let [only] = choices {
            return group.child(open(
                "logs",
                format!("{logs} · {}", only.name),
                choices.to_vec(),
            ));
        }
        let picker = self
            .tabs
            .active()
            .and_then(|tab| tab.log_picker.as_ref())
            .filter(|picker| picker.action == position);
        let expanded = picker.is_some();
        let count = choices.len();
        let group = group.child(
            button(("logs", position), colors, logs)
                .aria_expanded(expanded)
                .border_1()
                .border_color(colors.border)
                .px_2()
                .py_1()
                .gap_1()
                .text_color(colors.accent)
                .child(logs)
                .child(if expanded { "▴" } else { "▾" })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(tab) = this.tabs.active_mut() {
                        tab.log_picker = (!expanded).then(|| LogPicker {
                            action: position,
                            checked: vec![false; count],
                        });
                        cx.notify();
                    }
                })),
        );
        let Some(picker) = picker else { return group };
        let mut group = group.child(open(
            "logs-all",
            lang.get(all_label).to_owned(),
            choices.to_vec(),
        ));
        let mut selected = Vec::new();
        for (i, (choice, &checked)) in choices.iter().zip(&picker.checked).enumerate() {
            if checked {
                selected.push(choice.clone());
            }
            group = group.child(
                checkbox(("log-choice", i), colors, choice.name.clone(), checked).on_click(
                    cx.listener(move |this, _, _, cx| {
                        if let Some(value) = this
                            .tabs
                            .active_mut()
                            .and_then(|tab| tab.log_picker.as_mut())
                            .and_then(|picker| picker.checked.get_mut(i))
                        {
                            *value = !*value;
                            cx.notify();
                        }
                    }),
                ),
            );
        }
        group.when(!selected.is_empty(), |group| {
            let label = format!("{} ({})", lang.get(i18n::OPEN_SELECTED), selected.len());
            group.child(open("logs-selected", label, selected))
        })
    }

    pub(super) fn details(
        &self,
        table: &ResourceTable,
        index: usize,
        available: Pixels,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let row = table.rows.get(index)?;
        let colors = &self.colors;
        let settings = cx.global::<Settings>();
        let lang = settings.language;
        let columns = field_columns(settings.layout, available);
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
        let actions = row
            .actions
            .iter()
            .enumerate()
            .map(|(position, action)| match action {
                ResourceAction::Inspect(query) => self.inspect_button(position, query, lang, cx),
                ResourceAction::Yaml { title, source } => {
                    let title = title.clone();
                    let source = source.clone();
                    div().child(
                        button(("yaml", position), colors, lang.get(i18n::OPEN_YAML))
                            .border_1()
                            .border_color(colors.border)
                            .px_2()
                            .py_1()
                            .text_color(colors.accent)
                            .child("YAML ↗")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(tab) = this.tabs.active() {
                                    this.open_yaml(
                                        tab.index,
                                        title.clone(),
                                        source.clone(),
                                        window,
                                        cx,
                                    );
                                }
                            })),
                    )
                }
                ResourceAction::Logs {
                    title,
                    all_label,
                    choices,
                } => self.log_action(position, title, *all_label, choices, cx),
            });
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
                        .when(!row.actions.is_empty(), |panel| {
                            panel.child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_start()
                                    .gap_2()
                                    .px_3()
                                    .py_2()
                                    .border_b_1()
                                    .border_color(colors.row_border)
                                    .child(
                                        div()
                                            .py_1()
                                            .text_xs()
                                            .text_color(colors.muted)
                                            .child(lang.get(i18n::ACTIONS)),
                                    )
                                    .children(actions),
                            )
                        })
                        .children(self.diagnostic_panel(lang, cx))
                        .child(
                            div()
                                .grid()
                                .grid_cols(columns)
                                .children(fields.enumerate().map(|(field, (key, value))| {
                                    div()
                                        .min_w_0()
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
                                        .child(match value {
                                            Cell::Link(kind, path) => self.object_link(
                                                ("field-link", field),
                                                *kind,
                                                path,
                                                lang,
                                                cx,
                                            ),
                                            _ => div().child(value.display(lang).to_owned()),
                                        })
                                })),
                        ),
                ),
        )
    }
}

#[test]
fn detail_fields_follow_panel_layout_and_available_width() {
    assert_eq!(field_columns(Layout::Vertical, px(1200.)), 1);
    for (width, columns) in [(150., 1), (351., 1), (352., 2), (528., 3), (1200., 3)] {
        assert_eq!(field_columns(Layout::Horizontal, px(width)), columns);
    }
}
