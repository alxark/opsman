use std::{collections::VecDeque, sync::Arc};

use async_trait::async_trait;

use super::{ConnectionRequests, LogChoice};
use crate::i18n::{Language, Text};

// Only user-facing messages cross this boundary, never raw SDK errors or credentials.
pub type Result<T> = std::result::Result<T, Text>;
pub type SummaryRequest = futures_util::future::BoxFuture<'static, Result<Vec<(Text, usize)>>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ResourceKind {
    pub id: &'static str,
    pub label: Text,
    pub namespaced: bool,
}

pub struct ResourceFolder {
    pub id: &'static str,
    pub label: Text,
    pub overview: Option<super::overview::Overview>,
    pub kinds: &'static [ResourceKind],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FilterKind {
    None,
    Regex,
    Ip,
    Multi(&'static [Text]),
    DateRange,
}

pub struct ResourceTable {
    pub columns: &'static [(Text, FilterKind)],
    pub rows: Vec<ResourceRow>,
    pub next: Option<ListOptions>,
    pub buffered: VecDeque<ResourceRow>,
}

impl ResourceTable {
    pub fn has_more(&self) -> bool {
        self.next.is_some() || !self.buffered.is_empty()
    }

    pub fn reveal_buffered(&mut self, limit: u32) {
        let count = self.buffered.len().min(limit as usize);
        self.rows.extend(self.buffered.drain(..count));
    }

    pub fn append(&mut self, page: Self) {
        self.rows.extend(page.rows);
        self.buffered = page.buffered;
        self.next = page.next;
    }
}

pub struct ResourceRow {
    pub cells: Vec<Cell>,
    pub details: Vec<(Text, Cell)>,
    pub actions: Vec<ResourceAction>,
    pub state: Option<Text>,
}

impl ResourceRow {
    pub fn has_details(&self) -> bool {
        !self.details.is_empty() || !self.actions.is_empty()
    }
}

#[async_trait]
pub trait YamlSource: Send + Sync {
    async fn load(&self) -> Result<String>;
}

#[derive(Clone)]
pub enum Inspection {
    Events {
        namespace: Option<String>,
        uid: String,
    },
    Related {
        source: ResourceKind,
        namespace: Option<String>,
        name: String,
        target: ResourceKind,
    },
}

pub enum Report {
    Events(Vec<super::overview::Event>),
    Links(ResourceKind, Vec<String>),
}

pub enum ResourceAction {
    Inspect(Inspection),
    Yaml {
        title: String,
        source: Arc<dyn YamlSource>,
    },
    Logs {
        title: String,
        all_label: Text,
        choices: Vec<LogChoice>,
    },
}

pub const WORKLOAD_PAGE: u32 = 100;

#[derive(Clone)]
pub struct ListOptions {
    pub namespace: Option<String>,
    pub object: Option<String>,
    pub token: Option<String>,
    pub limit: u32,
}

impl Default for ListOptions {
    fn default() -> Self {
        Self {
            namespace: None,
            object: None,
            token: None,
            limit: WORKLOAD_PAGE,
        }
    }
}

pub enum Cell {
    Value(String),
    Link(ResourceKind, String),
    DateTime {
        text: String,
        utc: jiff::civil::DateTime,
    },
    Label(Text),
}

impl Cell {
    pub fn display(&self, language: Language) -> &str {
        match self {
            Self::Value(value) | Self::Link(_, value) | Self::DateTime { text: value, .. } => value,
            Self::Label(label) => language.get(*label),
        }
    }
}

#[async_trait]
pub trait Provider: Send + Sync {
    fn is_cluster(&self) -> bool {
        false
    }
    fn id(&self) -> &'static str;
    fn icon(&self) -> &'static [u8];
    fn connections(&self) -> Vec<String>;
    fn profile_name<'a>(&'a self, connection: &'a str) -> &'a str {
        connection
    }
    async fn connect(&self, requests: ConnectionRequests) -> Result<Arc<dyn Session>>;
}

#[async_trait]
pub trait Session: Send + Sync {
    async fn overview(
        &self,
        page: super::overview::Overview,
        namespace: Option<&str>,
        updates: tokio::sync::mpsc::Sender<super::overview::Update>,
    );
    fn summary(
        self: Arc<Self>,
        kind: ResourceKind,
        namespace: Option<&str>,
    ) -> Option<SummaryRequest>;
    fn resources(&self) -> &'static [ResourceKind];
    fn folders(&self) -> &'static [ResourceFolder];
    async fn optional_folders(&self) -> &'static [ResourceFolder];
    async fn namespaces(&self) -> Result<Vec<String>>;
    async fn list(&self, kind: ResourceKind, options: &ListOptions) -> Result<ResourceTable>;
    async fn inspect(&self, query: &Inspection) -> Result<Report>;
}
