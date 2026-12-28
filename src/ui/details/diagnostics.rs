use gpui::{Context, Div, ElementId, div, prelude::*};

use crate::{
    core::{Inspection, Report, ResourceKind, Result},
    i18n::{self, Language},
    ui::{Opsman, Status, filters::button, tabs::TabRequest},
};

const PAGE: usize = 50;

pub(in crate::ui) struct Diagnostics {
    position: usize,
    result: Option<Result<Report>>,
    limit: usize,
    _request: TabRequest,
}

impl Opsman {
    pub(super) fn object_link(
        &self,
        id: impl Into<ElementId>,
        kind: ResourceKind,
        path: &str,
        lang: Language,
        cx: &Context<Self>,
    ) -> Div {
        let label = format!("{} · {path}", lang.get(kind.label));
        let path = path.to_owned();
        div().child(
            button(id, &self.colors, label)
                .justify_start()
                .text_color(self.colors.accent)
                .child(div().min_w_0().child(format!("{path} ↗")))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_object(kind, path.clone(), window, cx);
                })),
        )
    }

    fn toggle_inspection(&mut self, position: usize, query: Inspection, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.active_mut() else {
            return;
        };
        if tab
            .diagnostics
            .take()
            .is_some_and(|d| d.position == position)
        {
            cx.notify();
            return;
        }
        let Status::Connected(session) = &self.branches[tab.index].status else {
            return;
        };
        let session = session.clone();
        let task = self
            .runtime
            .spawn(async move { session.inspect(&query).await });
        tab.diagnostics = Some(Diagnostics {
            position,
            limit: PAGE,
            result: None,
            _request: tab.receive(task, cx, move |tab, result, _| {
                if let Some(d) = &mut tab.diagnostics
                    && d.position == position
                {
                    d.result = Some(result);
                }
            }),
        });
        cx.notify();
    }

    pub(super) fn inspect_button(
        &self,
        position: usize,
        query: &Inspection,
        lang: Language,
        cx: &Context<Self>,
    ) -> Div {
        let label = lang.get(match query {
            Inspection::Events { .. } => i18n::EVENTS,
            Inspection::Related { target, .. } => target.label,
        });
        let expanded = self
            .tabs
            .active()
            .and_then(|t| t.diagnostics.as_ref())
            .is_some_and(|d| d.position == position);
        let query = query.clone();
        div().child(
            button(("inspect", position), &self.colors, label)
                .aria_expanded(expanded)
                .border_1()
                .border_color(self.colors.border)
                .px_2()
                .py_1()
                .gap_1()
                .text_color(self.colors.accent)
                .child(label)
                .child(if expanded { "▴" } else { "▾" })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_inspection(position, query.clone(), cx);
                })),
        )
    }

    pub(super) fn diagnostic_panel(&self, lang: Language, cx: &Context<Self>) -> Option<Div> {
        let d = self.tabs.active()?.diagnostics.as_ref()?;
        let colors = &self.colors;
        let mut panel = div()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(colors.row_border);
        let count = match &d.result {
            None => return Some(panel.child(lang.get(i18n::LOADING))),
            Some(Err(error)) => {
                return Some(panel.text_color(colors.error).child(lang.get(*error)));
            }
            Some(Ok(Report::Links(kind, paths))) => {
                panel =
                    panel.children(
                        paths.iter().take(d.limit).enumerate().map(|(i, path)| {
                            self.object_link(("related", i), *kind, path, lang, cx)
                        }),
                    );
                paths.len()
            }
            Some(Ok(Report::Events(events))) => {
                panel = panel.children(events.iter().take(d.limit).map(|event| {
                    let time = event
                        .last_seen
                        .map(|t| t.strftime("%Y-%m-%d %H:%M:%S UTC").to_string())
                        .unwrap_or_else(|| "—".into());
                    div()
                        .py_1()
                        .child(div().text_xs().text_color(colors.muted).child(time))
                        .child(
                            div()
                                .when(event.category == "Warning", |v| v.text_color(colors.error))
                                .child(format!(
                                    "{} · {} ×{}",
                                    event.category, event.reason, event.count
                                )),
                        )
                        .child(event.message.clone())
                }));
                events.len()
            }
        };
        if count == 0 {
            panel = panel.child(lang.get(i18n::NO_MATCHES));
        } else if count > d.limit {
            let label = format!("{} ({}/{count})", lang.get(i18n::SHOW_MORE), d.limit);
            panel = panel.child(
                button("more-results", colors, label.clone())
                    .text_color(colors.accent)
                    .child(label)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(d) = this
                            .tabs
                            .active_mut()
                            .and_then(|tab| tab.diagnostics.as_mut())
                        {
                            d.limit += PAGE;
                            cx.notify();
                        }
                    })),
            );
        }
        Some(panel)
    }
}
