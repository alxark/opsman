use std::collections::BTreeSet;

use gpui::{Context, Div, Entity, Window, anchored, deferred, div, point, prelude::*, px};

use super::{
    button, checkbox, filter_popup,
    input::{Changed, Input},
    query::Query,
};
use crate::core::{FilterKind, Result, WORKLOAD_PAGE};
use crate::i18n::{self, Language};
use crate::ui::{Opsman, Status, tabs::Tab};

pub(super) struct Picker {
    input: Entity<Input>,
    search: Query,
    choices: Option<Result<Vec<String>>>,
    checked: BTreeSet<String>,
}

impl Opsman {
    fn open_namespaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.active_mut() else {
            return;
        };
        let Status::Connected(session) = &self.branches[tab.index].status else {
            return;
        };
        let input = cx.new(|cx| Input::new(i18n::NAMESPACE, i18n::REGEX_HINT, cx));
        window.focus(&input.read(cx).focus.clone(), cx);
        cx.subscribe(&input, |this, input, _: &Changed, cx| {
            if let Some(p) = this
                .tabs
                .active_mut()
                .and_then(|t| t.filters.picker.as_mut())
                && p.input == input
            {
                p.search = Query::parse(FilterKind::Regex, &input.read(cx).text);
                cx.notify();
            }
        })
        .detach();
        tab.filters.dismiss();
        tab.filters.picker = Some(Picker {
            input: input.clone(),
            search: Query::Any,
            choices: None,
            checked: tab.options.namespaces.iter().cloned().collect(),
        });
        let session = session.clone();
        let request = self
            .runtime
            .spawn(async move { session.namespaces().await });
        cx.spawn(async move |this, cx| {
            let result = request.await.unwrap_or(Err(i18n::LIST_FAILED));
            let _ = this.update(cx, |this, cx| {
                if let Some(p) = this
                    .tabs
                    .active_mut()
                    .and_then(|t| t.filters.picker.as_mut())
                    && p.input == input
                {
                    p.choices = Some(result);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn set_namespaces(&mut self, reset: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.active_mut() else {
            return;
        };
        let picker = tab.filters.picker.take();
        let selected = if reset {
            Vec::new()
        } else if let Some(picker) = picker {
            picker.checked.into_iter().collect()
        } else {
            return;
        };
        window.focus(&self.focus, cx);
        if tab.options.namespaces == selected {
            cx.notify();
            return;
        }
        tab.options.namespaces = selected;
        tab.options.limit = WORKLOAD_PAGE;
        self.refresh_tab(cx);
    }

    pub(in crate::ui) fn namespace_bar(
        &self,
        tab: &Tab,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = &self.colors;
        let picker = tab.filters.picker.as_ref();
        let summary = if tab.options.namespaces.is_empty() {
            lang.get(i18n::ALL).to_owned()
        } else {
            tab.options.namespaces.join(", ")
        };
        let title = format!("{}: {summary}", lang.get(i18n::NAMESPACE));
        let open = picker.is_some();
        let trigger = button("namespace-filter", colors, title.clone())
            .aria_expanded(open)
            .w(px(224.))
            .min_w_0()
            .h(px(30.))
            .gap_1()
            .px_2()
            .justify_between()
            .bg(colors.background)
            .border_1()
            .border_color(colors.border)
            .child(div().min_w_0().truncate().child(title))
            .child("▾")
            .on_click(cx.listener(move |this, _, window, cx| {
                if !open {
                    this.open_namespaces(window, cx);
                }
            }));
        let mut bar = div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap_1()
            .px_2()
            .py_1()
            .text_xs()
            .bg(colors.panel)
            .child(div().relative().min_w_0().child(trigger).when_some(
                picker,
                |anchor, picker| {
                    anchor.child(
                        deferred(
                            anchored()
                                .snap_to_window_with_margin(px(6.))
                                .offset(point(px(0.), px(32.)))
                                .child(self.namespace_popup(picker, lang, cx)),
                        )
                        .priority(1),
                    )
                },
            ));
        if !tab.options.namespaces.is_empty() {
            bar = bar.child(
                button("reset-namespaces", colors, lang.get(i18n::RESET))
                    .px_2()
                    .h(px(28.))
                    .text_color(colors.accent)
                    .child(lang.get(i18n::RESET))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.set_namespaces(true, window, cx)),
                    ),
            );
        }
        if let Some(Ok(table)) = &tab.table
            && table.has_more
        {
            let more = format!("{} (+{WORKLOAD_PAGE})", lang.get(i18n::SHOW_MORE));
            bar = bar
                .child(
                    div()
                        .text_color(colors.muted)
                        .child(lang.get(i18n::PARTIAL_LIST)),
                )
                .child(
                    button("more-workloads", colors, more.clone())
                        .px_2()
                        .h(px(28.))
                        .text_color(colors.accent)
                        .child(more)
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(tab) = this.tabs.active_mut() {
                                tab.options.limit = tab.options.limit.saturating_add(WORKLOAD_PAGE);
                                window.focus(&this.focus, cx);
                                this.refresh_tab(cx);
                            }
                        })),
                );
        }
        bar
    }

    fn namespace_popup(
        &self,
        picker: &Picker,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let colors = &self.colors;
        let mut list = div()
            .id("namespace-options")
            .max_h(px(180.))
            .overflow_y_scroll();
        match (&picker.search, &picker.choices) {
            (Query::Invalid(error), _) | (_, Some(Err(error))) => {
                list = list.child(div().p_2().text_color(colors.error).child(lang.get(*error)));
            }
            (_, None) => list = list.child(lang.get(i18n::LOADING)),
            (_, Some(Ok(names))) => {
                let mut found = false;
                for (i, name) in names
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| picker.search.matches_text(n))
                {
                    found = true;
                    let checked = picker.checked.contains(name);
                    let name = name.clone();
                    list = list.child(
                        checkbox(("namespace", i), colors, name.clone(), checked)
                            .px_1()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(p) = this
                                    .tabs
                                    .active_mut()
                                    .and_then(|t| t.filters.picker.as_mut())
                                {
                                    if !p.checked.remove(&name) {
                                        p.checked.insert(name.clone());
                                    }
                                    cx.notify();
                                }
                            })),
                    );
                }
                if !found {
                    list = list.child(div().p_2().child(lang.get(i18n::NO_MATCHES)));
                }
            }
        }
        filter_popup("namespace-popup", colors)
            .w(px(280.))
            .flex()
            .flex_col()
            .gap_1()
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                if let Some(tab) = this.tabs.active_mut() {
                    tab.filters.picker = None;
                    window.focus(&this.focus, cx);
                    cx.notify();
                }
            }))
            .child(
                div()
                    .h(px(30.))
                    .border_1()
                    .border_color(colors.border)
                    .rounded_md()
                    .child(picker.input.clone()),
            )
            .child(list)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(
                        button("clear-namespace", colors, lang.get(i18n::RESET))
                            .px_2()
                            .h(px(28.))
                            .child(lang.get(i18n::RESET))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_namespaces(true, window, cx)
                            })),
                    )
                    .child(
                        button("apply-namespace", colors, lang.get(i18n::APPLY))
                            .px_2()
                            .h(px(28.))
                            .text_color(colors.accent)
                            .child(lang.get(i18n::APPLY))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.set_namespaces(false, window, cx)
                            })),
                    ),
            )
    }
}

#[test]
fn namespace_search_matches_regex_and_rejects_bad_patterns() {
    let search = Query::parse(FilterKind::Regex, "^(dev|prod)-[0-9]+$");
    assert!(search.matches_text("prod-12"));
    assert!(!search.matches_text("prod-web"));
    assert!(!Query::parse(FilterKind::Regex, "[").matches_text("prod-12"));
    assert!(Query::Any.matches_text("prod-12"));
}
