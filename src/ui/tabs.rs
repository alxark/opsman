use std::sync::Arc;

use gpui::{
    Context, Div, Entity, Orientation, Pixels, Role, ScrollHandle, Stateful, Task, Window, div,
    prelude::*, px,
};

use super::{
    Opsman, Status,
    filters::{Filters, button},
    header,
    logs::LogView,
    overview::OverviewTab,
    yaml::YamlTab,
};
use crate::config::{Layout, Settings};
use crate::core::{ListOptions, LogSource, ResourceKind, ResourceTable, Result, YamlSource};
use crate::i18n::{self, Language};

pub(super) struct Tab {
    pub index: usize,
    pub kind: ResourceKind,
    pub table: Option<Result<ResourceTable>>,
    pub row: Option<usize>,
    pub details_width: Option<Pixels>,
    pub details_height: f32,
    pub log_picker: Option<super::details::LogPicker>,
    pub filters: Filters,
    pub options: ListOptions,
    pub rows_scroll: ScrollHandle,
    pub table_scroll: ScrollHandle,
    _task: Option<Task<()>>,
}

impl Tab {
    pub fn select_row(&mut self, row: Option<usize>) {
        self.row = row;
        self.log_picker = None;
    }
}

enum Page {
    Overview {
        index: usize,
        view: Entity<OverviewTab>,
    },
    Table(Box<Tab>),
    Yaml {
        index: usize,
        title: String,
        view: Entity<YamlTab>,
    },
    Logs {
        index: usize,
        title: String,
        source: Arc<dyn LogSource>,
        view: Entity<LogView>,
    },
}

impl Page {
    fn label(&self, lang: Language) -> (usize, String) {
        match self {
            Self::Overview { index, .. } => (*index, lang.get(i18n::OVERVIEW).to_owned()),
            Self::Table(tab) => (tab.index, lang.get(tab.kind.label).to_owned()),
            Self::Yaml { index, title, .. } => (*index, format!("YAML · {title}")),
            Self::Logs { index, title, .. } => {
                (*index, format!("{} · {title}", lang.get(i18n::LOGS)))
            }
        }
    }

    fn table_mut(&mut self) -> Option<&mut Tab> {
        match self {
            Self::Table(tab) => Some(tab),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(super) struct Tabs {
    items: Vec<Page>,
    active: usize,
    scroll: ScrollHandle,
}

impl Tabs {
    pub fn overview_active(&self, index: usize) -> bool {
        matches!(self.items.get(self.active), Some(Page::Overview { index: i, .. }) if *i == index)
    }

    fn overview_position(&self, index: usize) -> Option<usize> {
        self.items
            .iter()
            .position(|p| matches!(p, Page::Overview { index: i, .. } if *i == index))
    }

    pub fn has_tabs(&self) -> bool {
        !self.items.is_empty()
    }

    pub fn active_view(&self) -> Option<gpui::AnyView> {
        match self.items.get(self.active)? {
            Page::Overview { view, .. } => Some(view.clone().into()),
            Page::Logs { view, .. } => Some(view.clone().into()),
            Page::Yaml { view, .. } => Some(view.clone().into()),
            Page::Table(_) => None,
        }
    }

    pub fn active(&self) -> Option<&Tab> {
        match self.items.get(self.active)? {
            Page::Table(tab) => Some(tab),
            _ => None,
        }
    }

    pub fn active_mut(&mut self) -> Option<&mut Tab> {
        self.items.get_mut(self.active)?.table_mut()
    }

    fn position(&self, index: usize, kind: ResourceKind) -> Option<usize> {
        self.items.iter().position(
            |page| matches!(page, Page::Table(tab) if tab.index == index && tab.kind == kind),
        )
    }

    fn activate(&mut self, position: usize) {
        if let Some(tab) = self.active_mut() {
            tab.filters.dismiss();
            tab.log_picker = None;
        }
        self.active = position;
        self.reveal_active();
    }

    fn open(&mut self, index: usize, kind: ResourceKind) -> bool {
        if let Some(position) = self.position(index, kind) {
            let refresh =
                self.active == position && self.active().is_some_and(|tab| tab.table.is_some());
            self.activate(position);
            return refresh;
        }
        self.items.push(Page::Table(Box::new(Tab {
            index,
            kind,
            table: None,
            row: None,
            details_width: None,
            details_height: 0.45,
            log_picker: None,
            filters: Filters::default(),
            options: ListOptions::default(),
            rows_scroll: ScrollHandle::new(),
            table_scroll: ScrollHandle::new(),
            _task: None,
        })));
        self.activate(self.items.len() - 1);
        true
    }

    fn close(&mut self, position: usize) {
        self.items.remove(position);
        if position < self.active || self.active == self.items.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.reveal_active();
    }

    pub fn reveal_active(&self) {
        if !self.items.is_empty() {
            self.scroll.scroll_to_item(self.active);
        }
    }
}

impl Opsman {
    pub(super) fn open_overview(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.set_expanded(index, true, cx);
        if let Some(position) = self.tabs.overview_position(index) {
            self.tabs.activate(position);
        } else {
            let owner = cx.weak_entity();
            let view = cx.new(|cx| OverviewTab::new(index, owner, cx));
            self.tabs.items.push(Page::Overview { index, view });
            self.tabs.activate(self.tabs.items.len() - 1);
            self.update_overview(index, cx);
        }
        cx.notify();
    }

    pub(super) fn update_overview(&self, index: usize, cx: &mut Context<Self>) {
        if let Some(position) = self.tabs.overview_position(index)
            && let Page::Overview { view, .. } = &self.tabs.items[position]
        {
            view.update(cx, |tab, cx| {
                tab.refresh(&self.branches[index].status, &self.runtime, cx)
            });
        }
    }

    fn close_tab(&mut self, position: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.close(position);
        self.focus_tab(window, cx);
        cx.notify();
    }

    pub(super) fn close_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.has_tabs() {
            self.close_tab(self.tabs.active, window, cx);
        } else {
            window.remove_window();
        }
    }

    pub(super) fn open_tab(
        &mut self,
        index: usize,
        kind: ResourceKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let needs_load = self.tabs.open(index, kind);
        if needs_load {
            self.refresh_tab(cx);
        } else {
            cx.notify();
        }
    }

    pub(super) fn open_logs(
        &mut self,
        index: usize,
        title: String,
        source: Arc<dyn LogSource>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let position = self.tabs.items.iter().position(|page| {
            matches!(page, Page::Logs { index: i, title: t, .. } if *i == index && *t == title)
        });
        if let Some(position) = position {
            self.tabs.activate(position);
        } else {
            let view = cx.new(|cx| LogView::new(&self.runtime, source.clone(), false, cx));
            self.tabs.items.push(Page::Logs {
                index,
                title,
                source,
                view,
            });
            self.tabs.activate(self.tabs.items.len() - 1);
        }
        cx.notify();
    }

    fn focus_tab(&self, window: &mut Window, cx: &mut Context<Self>) {
        match self.tabs.items.get(self.tabs.active) {
            Some(Page::Yaml { view, .. }) => window.focus(&view.read(cx).focus.clone(), cx),
            _ => window.focus(&self.focus, cx),
        }
    }

    pub(super) fn open_yaml(
        &mut self,
        index: usize,
        title: String,
        source: Arc<dyn YamlSource>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let position = self.tabs.items.iter().position(|page| {
            matches!(page, Page::Yaml { index: i, title: t, .. } if *i == index && *t == title)
        });
        if let Some(position) = position {
            self.tabs.activate(position);
        } else {
            let view = cx.new(|cx| YamlTab::new(source, &self.runtime, cx));
            self.tabs.items.push(Page::Yaml { index, title, view });
            self.tabs.activate(self.tabs.items.len() - 1);
        }
        self.focus_tab(window, cx);
        cx.notify();
    }

    pub(super) fn refresh_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(Page::Overview { index, .. }) = self.tabs.items.get(self.tabs.active) {
            if matches!(self.branches[*index].status, Status::Failed(_)) {
                self.set_expanded(*index, true, cx);
            } else {
                self.update_overview(*index, cx);
            }
            return;
        }
        if let Some(Page::Yaml { view, .. }) = self.tabs.items.get(self.tabs.active) {
            view.update(cx, |tab, cx| tab.refresh(&self.runtime, cx));
            return;
        }
        if let Some(Page::Logs { source, view, .. }) = self.tabs.items.get_mut(self.tabs.active) {
            let wrap = view.read(cx).wrap_lines;
            *view = cx.new(|cx| LogView::new(&self.runtime, source.clone(), wrap, cx));
            cx.notify();
            return;
        }
        let Some(tab) = self.tabs.active_mut() else {
            return;
        };
        let index = tab.index;
        let kind = tab.kind;
        let Status::Connected(session) = &self.branches[index].status else {
            return;
        };
        let session = session.clone();
        let columns = tab
            .table
            .take()
            .and_then(|result| result.ok())
            .map(|table| table.columns);
        tab.select_row(None);
        tab.filters.dismiss();
        let options = tab.options.clone();
        let request = self
            .runtime
            .spawn(async move { session.list(kind, &options).await });
        // The tab owns the task, so closing it cancels delivery even if the same resource reopens.
        tab._task = Some(cx.spawn(async move |this, cx| {
            let result = request.await.unwrap_or(Err(i18n::LIST_FAILED));
            let _ = this.update(cx, |this, cx| {
                let Some(position) = this.tabs.position(index, kind) else {
                    return;
                };
                let Some(tab) = this.tabs.items[position].table_mut() else {
                    return;
                };
                if let Ok(table) = &result
                    && columns != Some(table.columns)
                {
                    tab.filters = Filters::new(table, cx);
                }
                tab.table = Some(result);
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(super) fn tab_panel(
        &self,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let page = self.tabs.items.get(self.tabs.active)?;
        let (index, label) = page.label(lang);
        let connection = &self.branches[index].connection.name;
        let tab = self.tabs.active();
        let refresh = lang.get(i18n::REFRESH);
        let colors = &self.colors;
        let panel = match page {
            Page::Overview { index, .. } => div().id(("overview-panel", *index)),
            Page::Table(tab) => div().id((tab.kind.id, tab.index)),
            Page::Logs { .. } => div().id("log-panel"),
            Page::Yaml { .. } => div().id("yaml-panel"),
        }
        .role(Role::TabPanel)
        .aria_label(format!("{connection} / {label}"))
        .flex_1()
        .min_h_0()
        .min_w_0()
        .flex()
        .flex_col();
        let bar = header(colors)
            .h(px(40.0))
            .px_2()
            .gap_2()
            .bg(colors.panel)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_ellipsis_middle()
                    .text_color(colors.muted)
                    .child(connection.clone()),
            )
            .child(div().text_color(colors.separator).child("/"))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_ellipsis_middle()
                    .child(label),
            )
            .child(div().flex_1())
            .when(
                tab.is_some_and(|tab| {
                    matches!(tab.table, Some(Ok(_)))
                        && (tab.filters.active() || !tab.options.namespaces.is_empty())
                }),
                |bar| bar.child(self.reset_button(lang, cx)),
            )
            .when(tab.is_none_or(|tab| tab.table.is_some()), |bar| {
                bar.child(
                    button("refresh", colors, refresh)
                        .flex_none()
                        .px_2()
                        .py_1()
                        .gap_1()
                        .text_color(colors.accent)
                        .child("↻")
                        .child(refresh)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.focus_tab(window, cx);
                            this.refresh_tab(cx);
                        })),
                )
            });
        Some(panel.child(bar))
    }

    pub(super) fn tab_strip(
        &self,
        layout: Layout,
        lang: Language,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if self.tabs.items.is_empty() || cx.global::<Settings>().tabs != layout {
            return None;
        }
        let colors = &self.colors;
        let mut strip = div()
            .id("resource-tabs")
            .role(Role::TabList)
            .aria_label(lang.get(i18n::TABS))
            .track_scroll(&self.tabs.scroll)
            .flex()
            .flex_none()
            .p_1()
            .gap_1()
            .bg(colors.panel)
            .border_color(colors.border);
        strip = match layout {
            Layout::Vertical => strip
                .aria_orientation(Orientation::Vertical)
                .flex_col()
                .min_h_0()
                .border_r_1()
                .overflow_y_scroll(),
            Layout::Horizontal => strip
                .aria_orientation(Orientation::Horizontal)
                .h(px(48.0))
                .border_b_1()
                .overflow_x_scroll(),
        };
        let vertical = layout == Layout::Vertical;
        for (position, page) in self.tabs.items.iter().enumerate() {
            let active = position == self.tabs.active;
            let (index, kind) = page.label(lang);
            let connection = &self.branches[index].connection.name;
            let title = format!("{connection} / {kind}");
            let label = div()
                .id(("tab", position))
                .role(Role::Tab)
                .aria_label(title.clone())
                .aria_selected(active)
                .tab_index(0)
                .cursor_pointer()
                .flex()
                .flex_1()
                .min_w_0()
                .when(vertical, |label| label.flex_col().justify_center())
                .when(!vertical, |label| label.items_center().gap_1())
                .px_2()
                .rounded_md()
                .focus_visible(|style| style.bg(colors.accent.opacity(0.2)))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_ellipsis_middle()
                        .child(connection.clone()),
                )
                .when(!vertical, |label| {
                    label.child(div().text_color(colors.separator).child("/"))
                })
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_ellipsis_middle()
                        .when(matches!(page, Page::Table(_)), |label| label.flex_none())
                        .when(vertical, |label| label.text_color(colors.muted))
                        .child(kind),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.tabs.activate(position);
                    this.focus_tab(window, cx);
                    cx.notify();
                }));
            let close = button(
                ("close-tab", position),
                colors,
                format!("{}: {title}", lang.get(i18n::CLOSE_TAB)),
            )
            .flex_none()
            .size(px(24.0))
            .child("×")
            .on_click(cx.listener(move |this, _, window, cx| {
                this.close_tab(position, window, cx);
            }));
            strip = strip.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(if vertical { 48.0 } else { 38.0 }))
                    .when(!vertical, |tab| tab.w(px(232.0)))
                    .pr_1()
                    .rounded_md()
                    .text_xs()
                    .when(active, |tab| {
                        tab.bg(colors.selection).text_color(colors.selected_text)
                    })
                    .when(!active, |tab| tab.hover(|style| style.bg(colors.hover)))
                    .child(label.h_full())
                    .child(close),
            );
        }
        Some(strip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMESPACES: ResourceKind = ResourceKind {
        id: "namespaces",
        label: i18n::NAMESPACES,
        namespaced: false,
    };
    const NODES: ResourceKind = ResourceKind {
        id: "nodes",
        label: i18n::NODES,
        namespaced: false,
    };

    #[test]
    fn tabs_are_unique_per_connection_and_resource_and_keep_their_state() {
        let mut tabs = Tabs::default();
        assert!(tabs.open(0, NAMESPACES));
        assert!(!tabs.open(0, NAMESPACES));
        assert!(tabs.open(1, NAMESPACES));
        let first = tabs.position(0, NAMESPACES).unwrap();
        tabs.items[first].table_mut().unwrap().table = Some(Err(i18n::FORBIDDEN));
        assert!(tabs.active().unwrap().table.is_none());
        assert!(tabs.open(0, NODES));
        tabs.active_mut().unwrap().row = Some(4);
        tabs.active_mut().unwrap().details_width = Some(px(500.));
        tabs.active_mut().unwrap().details_height = 0.6;
        assert!(!tabs.open(0, NAMESPACES));
        assert_eq!(tabs.active().unwrap().details_width, None);
        assert_eq!(tabs.active().unwrap().details_height, 0.45);
        assert!(matches!(
            tabs.active().unwrap().table,
            Some(Err(i18n::FORBIDDEN))
        ));
        assert!(tabs.open(0, NAMESPACES));
        assert!(!tabs.open(0, NODES));
        assert_eq!(tabs.active().unwrap().row, Some(4));
        assert_eq!(tabs.active().unwrap().details_width, Some(px(500.)));
        assert_eq!(tabs.active().unwrap().details_height, 0.6);
        assert_eq!(tabs.items.len(), 3);
    }

    #[test]
    fn closing_tabs_preserves_the_active_tab_or_selects_a_neighbor() {
        let mut tabs = Tabs::default();
        for index in 0..4 {
            tabs.open(index, NAMESPACES);
        }
        tabs.activate(1);
        tabs.close(0);
        assert_eq!(tabs.active().unwrap().index, 1);
        tabs.close(0);
        assert_eq!(tabs.active().unwrap().index, 2);
        tabs.activate(1);
        tabs.close(1);
        assert_eq!(tabs.active().unwrap().index, 2);
        tabs.close(0);
        assert!(tabs.active().is_none());
        assert!(tabs.open(0, NODES));
        assert!(tabs.active().unwrap().kind == NODES);
    }
}
