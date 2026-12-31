use std::sync::Arc;

use gpui::{
    Context, Div, Entity, Orientation, Pixels, Role, ScrollHandle, Stateful, Task, Window, div,
    prelude::*, px,
};

use super::{
    Opsman, Status,
    filters::{Filters, Picker, Preset, button},
    header,
    logs::LogView,
    overview::OverviewTab,
    yaml::YamlTab,
};
use crate::config::{Layout, Settings};
use crate::core::overview::Overview;
use crate::core::{
    ListOptions, LogSource, ResourceKind, ResourceTable, Result, WORKLOAD_PAGE, YamlSource,
};
use crate::i18n::{self, Language, Text};

pub(super) struct TabRequest {
    worker: tokio::task::AbortHandle,
    _delivery: Task<()>,
}

impl Drop for TabRequest {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

impl TabRequest {
    pub(super) fn new<T: Send + 'static>(
        request: tokio::task::JoinHandle<Result<T>>,
        cx: &mut Context<Opsman>,
        apply: impl FnOnce(&mut Opsman, Result<T>, &mut Context<Opsman>) + 'static,
    ) -> Self {
        Self {
            worker: request.abort_handle(),
            _delivery: cx.spawn(async move |this, cx| {
                let result = request.await.unwrap_or(Err(i18n::LIST_FAILED));
                let _ = this.update(cx, |this, cx| {
                    apply(this, result, cx);
                    cx.notify();
                });
            }),
        }
    }
}

pub(super) enum Summary {
    VisibleRows,
    Loading { _request: TabRequest },
    All(Result<Vec<(Text, usize)>>),
}

pub(super) struct Tab {
    pub index: usize,
    pub kind: ResourceKind,
    pub object: Option<String>,
    pub diagnostics: Option<super::details::Diagnostics>,
    pub table: Option<Result<ResourceTable>>,
    pub summary: Summary,
    pub row: Option<usize>,
    pub details_width: Option<Pixels>,
    pub details_height: f32,
    pub log_picker: Option<super::details::LogPicker>,
    pub filters: Filters,
    preset: Option<Preset>,
    pub page_error: Option<Text>,
    pub rows_scroll: ScrollHandle,
    pub table_scroll: ScrollHandle,
    request: Option<TabRequest>,
}

impl Tab {
    pub fn select_row(&mut self, row: Option<usize>) {
        self.row = row;
        self.log_picker = None;
        self.diagnostics = None;
    }

    pub(super) fn receive<T: Send + 'static>(
        &self,
        request: tokio::task::JoinHandle<Result<T>>,
        cx: &mut Context<Opsman>,
        apply: impl FnOnce(&mut Tab, Result<T>, &mut Context<Opsman>) + 'static,
    ) -> TabRequest {
        let (index, kind) = (self.index, self.kind);
        let object = self.object.clone();
        TabRequest::new(request, cx, move |this, result, cx| {
            if let Some(position) = this.tabs.position(index, kind, object.as_deref())
                && let Some(tab) = this.tabs.items[position].table_mut()
            {
                apply(tab, result, cx);
            }
        })
    }

    fn invalidate_namespace(&mut self, index: usize) {
        if self.index == index && self.kind.namespaced && self.object.is_none() {
            self.reset_table();
        }
    }

    fn reset_table(&mut self) {
        self.request = None;
        self.summary = Summary::VisibleRows;
        self.table = None;
        self.page_error = None;
        self.select_row(None);
        self.filters.dismiss();
        self.rows_scroll.set_offset(Default::default());
    }

    fn append_page(&mut self, result: Result<ResourceTable>) {
        if let Some(Ok(table)) = &mut self.table {
            match result {
                Ok(page) => {
                    self.page_error = None;
                    table.append(page);
                }
                Err(error) => self.page_error = Some(error),
            }
        }
    }
}

enum Page {
    Overview {
        index: usize,
        page: Overview,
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
            Self::Overview { index, page, .. } => (
                *index,
                lang.get(match page {
                    Overview::Cluster => i18n::OVERVIEW,
                    Overview::Storage => i18n::STORAGE_OVERVIEW,
                })
                .to_owned(),
            ),
            Self::Table(tab) => {
                let kind = lang.get(tab.kind.label);
                (
                    tab.index,
                    match &tab.object {
                        Some(path) => format!("{kind} · {path}"),
                        None => kind.to_owned(),
                    },
                )
            }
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
    pub namespace_picker: Option<Picker>,
}

impl Tabs {
    pub fn overview_active(&self, index: usize, page: Overview) -> bool {
        matches!(self.items.get(self.active), Some(Page::Overview { index: i, page: p, .. }) if (*i, *p) == (index, page))
    }

    fn overview_position(&self, index: usize, page: Overview) -> Option<usize> {
        self.items
            .iter()
            .position(|p| matches!(p, Page::Overview { index: i, page: target, .. } if (*i, *target) == (index, page)))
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

    fn position(&self, index: usize, kind: ResourceKind, object: Option<&str>) -> Option<usize> {
        self.items.iter().position(
            |page| matches!(page, Page::Table(tab) if tab.index == index && tab.kind == kind && tab.object.as_deref() == object),
        )
    }

    fn activate(&mut self, position: usize) {
        self.namespace_picker = None;
        if let Some(tab) = self.active_mut() {
            tab.filters.dismiss();
            tab.log_picker = None;
        }
        self.active = position;
        self.reveal_active();
    }

    fn open(&mut self, index: usize, kind: ResourceKind) -> bool {
        self.open_target(index, kind, None)
    }

    fn open_target(&mut self, index: usize, kind: ResourceKind, object: Option<String>) -> bool {
        if let Some(position) = self.position(index, kind, object.as_deref()) {
            let refresh =
                self.active == position && self.active().is_some_and(|tab| tab.table.is_some());
            self.activate(position);
            return refresh;
        }
        self.items.push(Page::Table(Box::new(Tab {
            index,
            kind,
            object,
            diagnostics: None,
            table: None,
            summary: Summary::VisibleRows,
            row: None,
            details_width: None,
            details_height: 0.45,
            log_picker: None,
            filters: Filters::default(),
            preset: None,
            page_error: None,
            rows_scroll: ScrollHandle::new(),
            table_scroll: ScrollHandle::new(),
            request: None,
        })));
        self.activate(self.items.len() - 1);
        true
    }

    fn close(&mut self, position: usize) {
        self.namespace_picker = None;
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
    pub(super) fn select_namespace(
        &mut self,
        index: usize,
        namespace: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let branch = &mut self.branches[index];
        if branch.subtype == namespace {
            return;
        }
        branch.subtype = namespace;
        for page in &mut self.tabs.items {
            match page {
                Page::Table(tab) => tab.invalidate_namespace(index),
                Page::Overview { index: i, view, .. } if *i == index => {
                    view.update(cx, |tab, _| tab.invalidate());
                }
                _ => {}
            }
        }
        self.load_active_if_needed(cx);
        cx.notify();
    }

    pub(super) fn load_active_if_needed(&mut self, cx: &mut Context<Self>) {
        match self.tabs.items.get(self.tabs.active) {
            Some(Page::Overview { index, view, .. }) if view.read(cx).stale => {
                self.update_overview(*index, cx);
            }
            Some(Page::Table(tab)) if tab.table.is_none() && tab.request.is_none() => {
                self.load_table(false, cx);
            }
            _ => {}
        }
    }

    pub(super) fn open_overview(
        &mut self,
        index: usize,
        page: Overview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.set_expanded(index, true, cx);
        if let Some(position) = self.tabs.overview_position(index, page) {
            self.tabs.activate(position);
        } else {
            let owner = cx.weak_entity();
            let view = cx.new(|cx| OverviewTab::new(index, owner, cx));
            self.tabs.items.push(Page::Overview { index, page, view });
            self.tabs.activate(self.tabs.items.len() - 1);
        }
        self.load_active_if_needed(cx);
        cx.notify();
    }

    pub(super) fn update_overview(&self, index: usize, cx: &mut Context<Self>) {
        if let Some(Page::Overview {
            index: active,
            page,
            view,
        }) = self.tabs.items.get(self.tabs.active)
            && *active == index
        {
            view.update(cx, |tab, cx| {
                let branch = &self.branches[index];
                tab.refresh(
                    *page,
                    &branch.status,
                    branch.subtype.clone(),
                    &self.runtime,
                    cx,
                )
            });
        }
    }

    fn close_tab(&mut self, position: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.close(position);
        self.load_active_if_needed(cx);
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
            self.load_active_if_needed(cx);
            cx.notify();
        }
    }

    pub(super) fn open_filtered(
        &mut self,
        index: usize,
        kind: ResourceKind,
        preset: Preset,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.tabs.open(index, kind);
        if let Some(tab) = self.tabs.active_mut() {
            tab.preset = Some(preset);
            self.load_table(false, cx);
        }
    }

    pub(super) fn open_object(
        &mut self,
        kind: ResourceKind,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let index = match self.tabs.items.get(self.tabs.active) {
            Some(Page::Table(tab)) => tab.index,
            Some(Page::Overview { index, .. }) => *index,
            _ => return,
        };
        window.focus(&self.focus, cx);
        self.tabs.open_target(index, kind, Some(path));
        self.load_active_if_needed(cx);
        cx.notify();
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

    pub(super) fn focus_tab(&self, window: &mut Window, cx: &mut Context<Self>) {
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
        self.load_table(false, cx);
    }

    pub(super) fn load_table(&mut self, append: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.active_mut() else {
            return;
        };
        let index = tab.index;
        let kind = tab.kind;
        let Status::Connected(session) = &self.branches[index].status else {
            return;
        };
        let session = session.clone();
        let options = if append {
            let Some(Ok(table)) = &mut tab.table else {
                return;
            };
            if tab.request.is_some() || tab.filters.error().is_some() {
                return;
            }
            if !table.buffered.is_empty() {
                table.reveal_buffered(WORKLOAD_PAGE);
                cx.notify();
                return;
            }
            let Some(next) = &table.next else { return };
            next.clone()
        } else if let Some(object) = tab.object.clone() {
            tab.reset_table();
            ListOptions {
                object: Some(object),
                ..Default::default()
            }
        } else {
            tab.reset_table();
            let namespace = self.branches[index]
                .subtype
                .as_deref()
                .filter(|_| kind.namespaced);
            tab.summary = match session.clone().summary(kind, namespace) {
                Some(query) => Summary::Loading {
                    _request: tab.receive(self.runtime.spawn(query), cx, |tab, mut result, _| {
                        if let Ok(counts) = &mut result {
                            super::workspace::sort_counts(counts);
                        }
                        tab.summary = Summary::All(result);
                    }),
                },
                None => Summary::VisibleRows,
            };
            ListOptions {
                namespace: namespace.map(str::to_owned),
                ..Default::default()
            }
        };
        tab.page_error = None;
        let request = self
            .runtime
            .spawn(async move { session.list(kind, &options).await });
        tab.request = Some(tab.receive(request, cx, move |tab, result, cx| {
            tab.request = None;
            if append {
                tab.append_page(result);
            } else {
                if tab.object.is_none()
                    && let Ok(table) = &result
                {
                    if let Some(preset) = tab.preset.take() {
                        tab.filters = Filters::with_preset(table, preset, cx);
                    } else if tab.filters.columns != table.columns {
                        tab.filters = Filters::new(table, cx);
                    }
                }
                tab.table = Some(result);
            }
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
        let branch = &self.branches[index];
        let connection = self.connection_label(&branch.connection);
        let namespace = branch
            .subtype
            .as_deref()
            .unwrap_or(lang.get(i18n::ALL_NAMESPACES));
        let tab = self.tabs.active();
        let refresh = lang.get(i18n::REFRESH);
        let colors = &self.colors;
        let object = tab.and_then(|t| t.object.as_ref());
        let cluster = branch.connection.provider.is_cluster();
        let folder = tab.filter(|_| !cluster).and_then(|tab| {
            branch
                .folders
                .iter()
                .find(|(f, _)| f.kinds.contains(&tab.kind))
                .map(|(f, _)| lang.get(f.label))
        });
        let panel = match page {
            Page::Overview { index, page, .. } => div().id((
                match page {
                    Overview::Cluster => "overview-panel",
                    Overview::Storage => "storage-overview-panel",
                },
                *index,
            )),
            Page::Table(tab) => match object {
                Some(path) => div().id(gpui::SharedString::from(format!(
                    "object-{index}-{}-{path}",
                    tab.kind.id
                ))),
                None => div().id((tab.kind.id, tab.index)),
            },
            Page::Logs { .. } => div().id("log-panel"),
            Page::Yaml { .. } => div().id("yaml-panel"),
        }
        .role(Role::TabPanel)
        .aria_label(if let Some(folder) = folder {
            format!("{connection} / {folder} / {label}")
        } else if object.is_some() || !cluster {
            format!("{connection} / {label}")
        } else {
            format!("{connection} / {namespace} / {label}")
        })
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
            .when(
                cluster && matches!(branch.status, Status::Connected(_)) && object.is_none(),
                |bar| {
                    bar.child(div().text_color(colors.separator).child("/"))
                        .child(self.namespace_select(index, lang, cx))
                },
            )
            .when_some(folder, |bar, folder| {
                bar.child(div().text_color(colors.separator).child("/"))
                    .child(folder)
            })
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
                tab.is_some_and(|tab| matches!(tab.table, Some(Ok(_))) && tab.filters.active()),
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
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.branches[index].namespaces = None;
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
            let connection = self.connection_label(&self.branches[index].connection);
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
                        .when(
                            matches!(page, Page::Table(t) if t.object.is_none()),
                            |label| label.flex_none(),
                        )
                        .when(vertical, |label| label.text_color(colors.muted))
                        .child(kind),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.tabs.activate(position);
                    this.load_active_if_needed(cx);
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
    const PODS: ResourceKind = ResourceKind {
        id: "pods",
        label: i18n::PODS,
        namespaced: true,
    };

    #[test]
    fn dropping_a_tab_request_aborts_the_pending_worker() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let worker = runtime.spawn(async {});
        let request = TabRequest {
            worker: worker.abort_handle(),
            _delivery: Task::ready(()),
        };
        drop(request);
        assert!(runtime.block_on(worker).unwrap_err().is_cancelled());
    }

    #[test]
    fn object_tabs_are_pinned_to_their_path_without_replacing_the_list() {
        let mut tabs = Tabs::default();
        tabs.open(0, PODS);
        tabs.active_mut().unwrap().select_row(Some(8));
        for (index, path) in [(0, "dev/db"), (0, "prod/db"), (1, "dev/db")] {
            assert!(tabs.open_target(index, PODS, Some(path.into())));
            let tab = tabs.active_mut().unwrap();
            tab.table = Some(Err(i18n::FORBIDDEN));
            tab.invalidate_namespace(index);
            assert!(tab.table.is_some());
        }
        assert!(!tabs.open_target(0, PODS, Some("dev/db".into())));
        assert_eq!(tabs.items.len(), 4);
        assert_eq!(tabs.active, 1);
        assert!(!tabs.open(0, PODS));
        assert_eq!(tabs.active().unwrap().row, Some(8));
    }

    #[test]
    fn switching_namespace_invalidates_only_scoped_tabs_of_that_connection() {
        let mut tabs = Tabs::default();
        for (index, kind) in [(0, PODS), (0, NODES), (1, PODS)] {
            tabs.open(index, kind);
            let tab = tabs.active_mut().unwrap();
            tab.table = Some(Ok(ResourceTable {
                columns: &[],
                rows: vec![],
                next: Some(ListOptions::default()),
                buffered: Default::default(),
            }));
            tab.summary = Summary::All(Ok(vec![(i18n::HEALTHY, 1)]));
            tab.page_error = Some(i18n::FORBIDDEN);
            tab.select_row(Some(0));
        }
        for page in &mut tabs.items {
            let tab = page.table_mut().unwrap();
            tab.invalidate_namespace(0);
            let stale = tab.index == 0 && tab.kind == PODS;
            assert_eq!(tab.table.is_none(), stale);
            assert_eq!(matches!(tab.summary, Summary::VisibleRows), stale);
            assert_eq!(tab.page_error.is_none(), stale);
            assert_eq!(tab.row.is_none(), stale);
        }
    }

    #[test]
    fn appending_a_page_keeps_selection_and_errors_leave_the_cursor_retryable() {
        use crate::core::{Cell, ResourceRow};

        let page = |name: &str, next| ResourceTable {
            columns: &[],
            rows: vec![ResourceRow {
                cells: vec![Cell::Value(name.into())],
                details: vec![],
                actions: vec![],
                state: None,
            }],
            next,
            buffered: Default::default(),
        };
        let mut tabs = Tabs::default();
        tabs.open(0, PODS);
        let tab = tabs.active_mut().unwrap();
        tab.table = Some(Ok(page("first", Some(ListOptions::default()))));
        tab.summary = Summary::All(Ok(vec![(i18n::HEALTHY, 300)]));
        tab.select_row(Some(0));
        tab.append_page(Err(i18n::FORBIDDEN));
        assert_eq!(tab.page_error, Some(i18n::FORBIDDEN));
        let table = tab.table.as_ref().unwrap().as_ref().unwrap();
        assert!(table.has_more());
        assert_eq!(table.rows.len(), 1);
        tab.append_page(Ok(page("second", None)));
        assert_eq!(tab.page_error, None);
        assert_eq!(tab.row, Some(0));
        assert!(
            matches!(&tab.summary, Summary::All(Ok(counts)) if counts == &[(i18n::HEALTHY, 300)])
        );
        let table = tab.table.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0].cells[0].display(Language::En), "first");
        assert!(!table.has_more());
    }

    #[test]
    fn tabs_are_unique_per_connection_and_resource_and_keep_their_state() {
        let mut tabs = Tabs::default();
        assert!(tabs.open(0, NAMESPACES));
        assert!(!tabs.open(0, NAMESPACES));
        assert!(tabs.open(1, NAMESPACES));
        let first = tabs.position(0, NAMESPACES, None).unwrap();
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
