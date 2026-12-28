use gpui::{
    Context, Div, Entity, KeyDownEvent, Role, Window, anchored, deferred, div, point, prelude::*,
    px,
};

use super::{Changed, Input, Query, button, filter_popup};
use crate::{
    core::FilterKind,
    i18n::{self, Language, Text},
    ui::{Opsman, Status, tabs::TabRequest},
};

pub(in crate::ui) struct Picker {
    index: usize,
    input: Entity<Input>,
    search: Query,
    error: Option<Text>,
    _request: Option<TabRequest>,
}

impl Opsman {
    fn dismiss_namespaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.namespace_picker = None;
        self.focus_tab(window, cx);
        cx.notify();
    }

    fn open_namespaces(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let branch = &self.branches[index];
        let Status::Connected(session) = &branch.status else {
            return;
        };
        let request = branch.namespaces.is_none().then(|| {
            let session = session.clone();
            let worker = self
                .runtime
                .spawn(async move { session.namespaces().await });
            TabRequest::new(worker, cx, move |this, result, _| match result {
                Ok(names) => this.branches[index].namespaces = Some(names),
                Err(error) => {
                    if let Some(picker) = &mut this.tabs.namespace_picker {
                        picker.error = Some(error);
                    }
                }
            })
        });
        if let Some(tab) = self.tabs.active_mut() {
            tab.filters.dismiss();
            tab.log_picker = None;
        }
        let input = cx.new(|cx| Input::new(i18n::NAMESPACE, i18n::REGEX_HINT, cx));
        window.focus(&input.read(cx).focus.clone(), cx);
        cx.subscribe(&input, |this, input, _: &Changed, cx| {
            if let Some(picker) = &mut this.tabs.namespace_picker
                && picker.input == input
            {
                picker.search = Query::parse(FilterKind::Regex, &input.read(cx).text);
                cx.notify();
            }
        })
        .detach();
        self.tabs.namespace_picker = Some(Picker {
            index,
            input,
            search: Query::Any,
            error: None,
            _request: request,
        });
        cx.notify();
    }

    pub(in crate::ui) fn namespace_select(
        &self,
        index: usize,
        lang: Language,
        cx: &Context<Self>,
    ) -> Div {
        let branch = &self.branches[index];
        let colors = &self.colors;
        let label = branch
            .subtype
            .as_deref()
            .unwrap_or(lang.get(i18n::ALL_NAMESPACES));
        let picker = self
            .tabs
            .namespace_picker
            .as_ref()
            .filter(|p| p.index == index);
        let trigger = button(
            "namespace-select",
            colors,
            format!("{}: {label}", lang.get(i18n::NAMESPACE)),
        )
        .aria_expanded(picker.is_some())
        .h(px(28.))
        .min_w_0()
        .max_w(px(210.))
        .gap_2()
        .px_2()
        .bg(colors.background)
        .border_1()
        .border_color(colors.border)
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_ellipsis_middle()
                .child(label.to_owned()),
        )
        .child("▾")
        .when(picker.is_none(), |trigger| {
            trigger.on_click(
                cx.listener(move |this, _, window, cx| this.open_namespaces(index, window, cx)),
            )
        });
        div()
            .relative()
            .flex()
            .min_w_0()
            .child(trigger)
            .when_some(picker, |anchor, picker| {
                anchor.child(
                    deferred(
                        anchored()
                            .snap_to_window_with_margin(px(6.))
                            .offset(point(px(0.), px(32.)))
                            .child(self.namespace_popup(picker, lang, cx)),
                    )
                    .priority(1),
                )
            })
    }

    fn namespace_popup(
        &self,
        picker: &Picker,
        lang: Language,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let colors = &self.colors;
        let index = picker.index;
        let branch = &self.branches[index];
        let option = |i, name: Option<&str>| {
            let selected = name == branch.subtype.as_deref();
            let label = name.unwrap_or(lang.get(i18n::ALL_NAMESPACES)).to_owned();
            let namespace = name.map(str::to_owned);
            button(("namespace", i), colors, label.clone())
                .role(Role::ListBoxOption)
                .aria_selected(selected)
                .justify_start()
                .gap_2()
                .px_2()
                .py_1()
                .when(selected, |b| {
                    b.bg(colors.selection).text_color(colors.selected_text)
                })
                .child(
                    div()
                        .w(px(14.))
                        .flex_none()
                        .child(if selected { "✓" } else { "" }),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_ellipsis_middle()
                        .child(label),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.dismiss_namespaces(window, cx);
                    this.select_namespace(index, namespace.clone(), cx);
                }))
        };
        let mut list = div()
            .id("namespace-options")
            .role(Role::ListBox)
            .aria_label(lang.get(i18n::NAMESPACE))
            .max_h(px(210.))
            .overflow_y_scroll()
            .child(option(0, None));
        match (&picker.search, picker.error, &branch.namespaces) {
            (Query::Invalid(error), _, _) => {
                list = list.child(div().p_2().text_color(colors.error).child(lang.get(*error)))
            }
            (_, Some(error), _) => {
                list = list.child(div().p_2().text_color(colors.error).child(lang.get(error)))
            }
            (_, _, None) => list = list.child(div().p_2().child(lang.get(i18n::LOADING))),
            (_, _, Some(names)) => {
                let mut found = false;
                for (i, name) in names
                    .iter()
                    .enumerate()
                    .filter(|(_, n)| picker.search.matches_text(n))
                {
                    found = true;
                    list = list.child(option(i + 1, Some(name)));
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
            .gap_2()
            .font_weight(gpui::FontWeight::NORMAL)
            .on_mouse_down_out(
                cx.listener(|this, _, window, cx| this.dismiss_namespaces(window, cx)),
            )
            .on_key_down(|event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "down" => window.focus_next(cx),
                    "up" => window.focus_prev(cx),
                    _ => return,
                }
                cx.stop_propagation();
            })
            .child(
                div()
                    .h(px(30.))
                    .border_1()
                    .border_color(colors.border)
                    .child(picker.input.clone()),
            )
            .child(list)
    }
}

#[test]
fn namespace_search_matches_regex_and_rejects_bad_patterns() {
    let search = Query::parse(FilterKind::Regex, r"^prod-\d+$");
    assert!(search.matches_text("prod-12"));
    assert!(!search.matches_text("prod-web"));
    assert!(!Query::parse(FilterKind::Regex, "[").matches_text("prod-12"));
    assert!(Query::Any.matches_text("prod-12"));
}
