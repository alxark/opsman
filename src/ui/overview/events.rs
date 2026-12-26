use std::collections::BTreeSet;

use gpui::{ClipboardItem, Context, Div, FontWeight, Window, div, prelude::*, px};

use super::{OverviewTab, Palette, Picker, Query, card};
use crate::{
    core::{ResourceAction, overview::Event},
    i18n::{self, Language},
    ui::filters::{NamespaceFilter, button, checkbox, namespace_filter},
};

pub(super) const PAGE: usize = 50;

impl NamespaceFilter for OverviewTab {
    fn picker(&mut self) -> Option<&mut Picker> {
        self.picker.as_mut()
    }

    fn open_namespaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Ok(events)) = &self.events else {
            return;
        };
        let mut names: BTreeSet<_> = self.selected_namespaces.iter().cloned().collect();
        names.extend(events.iter().map(|event| event.namespace.clone()));
        self.picker = Some(Picker::new(
            &self.selected_namespaces,
            Some(Ok(names.into_iter().collect())),
            window,
            cx,
        ));
        cx.notify();
    }

    fn set_namespaces(&mut self, reset: bool, window: &mut Window, cx: &mut Context<Self>) {
        if reset {
            self.selected_namespaces.clear();
        } else if let Some(picker) = self.picker.take() {
            self.selected_namespaces = picker.selection();
        }
        self.limit = PAGE;
        self.dismiss_picker(window, cx);
    }

    fn dismiss_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picker = None;
        if let Some(app) = self.owner.upgrade() {
            window.focus(&app.read(cx).focus.clone(), cx);
        }
        cx.notify();
    }
}

fn age(event: &Event, now: jiff::Timestamp) -> String {
    let Some(time) = event.last_seen else {
        return "—".into();
    };
    let seconds = (now.as_second() - time.as_second()).max(0);
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        3600..86400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    }
}

fn row() -> Div {
    div().flex().gap_2().items_center().py_1().text_xs()
}

fn cell(width: f32, text: impl Into<gpui::SharedString>) -> Div {
    div().flex_none().w(px(width)).truncate().child(text.into())
}

impl OverviewTab {
    pub(super) fn events(&self, colors: &Palette, lang: Language, cx: &mut Context<Self>) -> Div {
        let title = div()
            .font_weight(FontWeight::SEMIBOLD)
            .child(lang.get(i18n::EVENTS));
        let events = match &self.events {
            Some(Ok(items)) => items,
            Some(Err(error)) => return card(colors).child(title).child(lang.get(*error)),
            None => return card(colors).child(title).child(lang.get(i18n::LOADING)),
        };
        let warnings = events.iter().filter(|e| e.category == "Warning").count();
        let controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(title)
            .child(
                checkbox(
                    "warnings",
                    colors,
                    format!("{} ({warnings})", lang.get(i18n::WARNINGS_ONLY)),
                    self.warnings_only,
                )
                .text_xs()
                .on_click(cx.listener(|tab, _, _, cx| {
                    tab.warnings_only = !tab.warnings_only;
                    tab.limit = PAGE;
                    cx.notify();
                })),
            )
            .child(namespace_filter(
                &self.selected_namespaces,
                self.picker.as_ref(),
                colors,
                lang,
                cx,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w(px(160.))
                    .h(px(30.))
                    .child(self.filter.clone()),
            );
        let mut panel = card(colors).child(controls);
        if let Query::Invalid(error) = self.query {
            return panel.child(div().text_color(colors.error).child(lang.get(error)));
        }
        let mut rows = events
            .iter()
            .enumerate()
            .filter(|(_, event)| {
                (!self.warnings_only || event.category == "Warning")
                    && (self.selected_namespaces.is_empty()
                        || self.selected_namespaces.contains(&event.namespace))
                    && (self.query.matches_text(&event.message)
                        || self.query.matches_text(&event.reason)
                        || self.query.matches_text(&event.object))
            })
            .peekable();
        if rows.peek().is_none() {
            return panel.child(lang.get(i18n::NO_MATCHES));
        }
        let header = row()
            .text_color(colors.muted)
            .child(cell(66., lang.get(i18n::LAST_SEEN)))
            .child(cell(62., lang.get(i18n::EVENT_TYPE)))
            .child(cell(108., lang.get(i18n::NAMESPACE)))
            .child(cell(188., lang.get(i18n::OBJECT)))
            .child(cell(128., lang.get(i18n::REASON)))
            .child(cell(44., "×"))
            .child(lang.get(i18n::MESSAGE));
        let now = jiff::Timestamp::now();
        let mut table = div().min_w(px(960.)).child(header);
        for (i, event) in rows.by_ref().take(self.limit) {
            let object = if let Some(ResourceAction::Yaml { title, source }) = &event.action {
                let title = title.clone();
                let source = source.clone();
                button(("event-yaml", i), colors, format!("YAML · {title}"))
                    .w(px(188.))
                    .flex_none()
                    .justify_start()
                    .text_color(colors.accent)
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_ellipsis_middle()
                            .child(event.object.clone()),
                    )
                    .on_click(cx.listener(move |tab, _, window, cx| {
                        let _ = tab.owner.update(cx, |app, cx| {
                            app.open_yaml(tab.index, title.clone(), source.clone(), window, cx);
                        });
                    }))
                    .into_any_element()
            } else {
                cell(188., event.object.clone()).into_any_element()
            };
            let message = gpui::SharedString::from(event.message.clone());
            table = table.child(
                row()
                    .border_t_1()
                    .border_color(colors.border)
                    .child(cell(66., age(event, now)))
                    .child(
                        cell(62., event.category.clone())
                            .when(event.category == "Warning", |v| v.text_color(colors.error)),
                    )
                    .child(cell(108., event.namespace.clone()))
                    .child(object)
                    .child(cell(128., event.reason.clone()))
                    .child(cell(44., event.count.to_string()))
                    .child(div().flex_1().min_w_0().child(message.clone()))
                    .child(
                        button(("copy-event", i), colors, lang.get(i18n::COPY))
                            .flex_none()
                            .px_1()
                            .py_1()
                            .child(lang.get(i18n::COPY))
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    message.to_string(),
                                ))
                            }),
                    ),
            );
        }
        panel = panel.child(div().id("event-table").overflow_x_scroll().child(table));
        if rows.next().is_some() {
            panel = panel.child(
                button("more-events", colors, lang.get(i18n::SHOW_MORE))
                    .py_1()
                    .text_color(colors.accent)
                    .child(lang.get(i18n::SHOW_MORE))
                    .on_click(cx.listener(|tab, _, _, cx| {
                        tab.limit += PAGE;
                        cx.notify();
                    })),
            );
        }
        panel
    }
}
