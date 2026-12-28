mod cards;
mod events;
mod storage;

use gpui::{Context, Entity, ScrollHandle, Task, WeakEntity, Window, div, prelude::*};
use tokio::{runtime::Handle, sync::mpsc, task::AbortHandle};

use super::{
    Opsman, Palette, Settings, Status,
    filters::{Changed, Input, Query},
};
use crate::{
    core::{
        FilterKind, ResourceKind, Result,
        overview::{Event, Nodes, Overview, Resources, Update},
    },
    i18n::{self, Text},
};

struct Workload {
    kind: ResourceKind,
    counts: Option<Result<Vec<(Text, usize)>>>,
}

pub(super) struct OverviewTab {
    index: usize,
    owner: WeakEntity<Opsman>,
    status: Option<Text>,
    endpoint: String,
    version: Option<String>,
    node_kind: Option<ResourceKind>,
    nodes: Option<Result<Nodes>>,
    namespaces: Option<Result<usize>>,
    usage: Option<Result<Resources>>,
    workloads: Vec<Workload>,
    storage: Option<storage::Storage>,
    events: Option<Result<Vec<Event>>>,
    warnings_only: bool,
    pub(super) stale: bool,
    filter: Entity<Input>,
    query: Query,
    limit: usize,
    scroll: ScrollHandle,
    updated: Option<jiff::Timestamp>,
    request: Option<(AbortHandle, Task<()>)>,
}

impl OverviewTab {
    pub fn new(index: usize, owner: WeakEntity<Opsman>, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| Input::new(i18n::MESSAGE, i18n::REGEX_HINT, cx));
        cx.subscribe(&filter, |tab, input, _: &Changed, cx| {
            tab.query = Query::parse(FilterKind::Regex, &input.read(cx).text);
            tab.limit = events::PAGE;
            cx.notify();
        })
        .detach();
        Self {
            index,
            owner,
            filter,
            status: Some(i18n::CONNECTING),
            endpoint: String::new(),
            version: None,
            node_kind: None,
            nodes: None,
            namespaces: None,
            usage: None,
            workloads: Vec::new(),
            storage: None,
            events: None,
            warnings_only: true,
            stale: true,
            query: Query::Any,
            limit: events::PAGE,
            scroll: ScrollHandle::new(),
            updated: None,
            request: None,
        }
    }

    pub(super) fn invalidate(&mut self) {
        if let Some((worker, _)) = self.request.take() {
            worker.abort();
        }
        self.stale = true;
        for workload in &mut self.workloads {
            workload.counts = None;
        }
        self.events = None;
        self.storage = None;
        self.updated = None;
        self.limit = events::PAGE;
        self.scroll.set_offset(Default::default());
    }

    pub fn refresh(
        &mut self,
        page: Overview,
        status: &Status,
        namespace: Option<String>,
        runtime: &Handle,
        cx: &mut Context<Self>,
    ) {
        if self.request.is_some() {
            return;
        }
        cx.notify();
        let session = match status {
            Status::Connected(session) => session.clone(),
            _ => {
                self.status = Some(match status {
                    Status::Failed(error) => *error,
                    _ => i18n::CONNECTING,
                });
                return;
            }
        };
        self.stale = false;
        self.status = None;
        if page == Overview::Storage {
            self.storage = Some(storage::Storage::new(namespace.clone()));
            self.events = None;
        }
        let (send, mut receive) = mpsc::channel(16);
        let worker =
            runtime.spawn(async move { session.overview(page, namespace.as_deref(), send).await });
        let abort = worker.abort_handle();
        let task = cx.spawn(async move |this, cx| {
            while let Some(update) = receive.recv().await {
                if this
                    .update(cx, |tab, cx| {
                        tab.receive(update);
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            let result = worker.await;
            let _ = this.update(cx, |tab, cx| {
                tab.request = None;
                if result.is_ok() {
                    tab.updated = Some(jiff::Timestamp::now());
                } else {
                    tab.status = Some(i18n::LIST_FAILED);
                }
                cx.notify();
            });
        });
        self.request = Some((abort, task));
    }

    fn receive(&mut self, update: Update) {
        match update {
            Update::Cluster {
                endpoint,
                version,
                nodes,
                workloads,
            } => {
                self.endpoint = endpoint;
                self.version = version;
                self.node_kind = Some(nodes);
                if self.workloads.is_empty() {
                    self.workloads = workloads
                        .iter()
                        .map(|&kind| Workload { kind, counts: None })
                        .collect();
                }
            }
            Update::Namespaces(result) => self.namespaces = Some(result),
            Update::Nodes(result) => {
                self.nodes = Some(result);
                self.usage = None;
            }
            Update::Usage(result) => self.usage = Some(result),
            Update::Workload(kind, mut result) => {
                if let Ok(counts) = &mut result {
                    super::workspace::sort_counts(counts);
                }
                if let Some(row) = self.workloads.iter_mut().find(|row| row.kind == kind) {
                    row.counts = Some(result);
                }
            }
            Update::Claims(kind, mut result) => {
                if let Ok(data) = &mut result {
                    super::workspace::sort_counts(&mut data.counts);
                }
                if let Some(storage) = &mut self.storage {
                    storage.set_claims(kind, result);
                }
            }
            Update::Volumes(kind, mut result) => {
                if let Ok(data) = &mut result {
                    super::workspace::sort_counts(&mut data.counts);
                }
                if let Some(storage) = &mut self.storage {
                    storage.volumes = Some((kind, result));
                }
            }
            Update::Classes(kind, result) => {
                if let Some(storage) = &mut self.storage {
                    storage.classes = Some((kind, result));
                }
            }
            Update::Events(result) => self.events = Some(result),
        }
    }

    fn open_list(&self, kind: ResourceKind, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self
            .owner
            .update(cx, |app, cx| app.open_tab(self.index, kind, window, cx));
    }
}

impl Drop for OverviewTab {
    fn drop(&mut self) {
        if let Some((worker, _)) = &self.request {
            worker.abort();
        }
    }
}

impl Render for OverviewTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<Settings>();
        let colors = Palette::new(settings.theme);
        let lang = settings.language;
        let body = div()
            .id(("overview", self.index))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p_3()
            .text_sm()
            .text_color(colors.text);
        if let Some(message) = self.status {
            return body.child(lang.get(message));
        }
        let content = div().flex().flex_col().gap_3();
        let content = if let Some(storage) = &self.storage {
            storage.cards(content, self.updated(lang), &colors, lang, cx)
        } else {
            content
                .child(self.info(&colors, lang))
                .child(self.gauges(&colors, lang, cx))
                .child(self.workloads(&colors, lang, cx))
        };
        body.child(content.child(self.events(&colors, lang, cx)))
    }
}

fn card(colors: &Palette) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .min_w_0()
        .rounded_lg()
        .border_1()
        .border_color(colors.border)
        .bg(colors.panel)
        .p_3()
        .gap_2()
}
