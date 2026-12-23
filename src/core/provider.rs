use std::sync::Arc;

use async_trait::async_trait;

use crate::i18n::{Language, Text};

// Only user-facing messages cross this boundary, never raw SDK errors or credentials.
pub type Result<T> = std::result::Result<T, Text>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ResourceKind {
    pub id: &'static str,
    pub label: Text,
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
}

pub struct ResourceRow {
    pub cells: Vec<Cell>,
    pub details: Vec<(Text, Cell)>,
}

pub enum Cell {
    Value(String),
    DateTime {
        text: String,
        utc: jiff::civil::Date,
    },
    Label(Text),
}

impl Cell {
    pub fn display(&self, language: Language) -> &str {
        match self {
            Self::Value(value) | Self::DateTime { text: value, .. } => value,
            Self::Label(label) => language.get(*label),
        }
    }
}

#[async_trait]
pub trait Provider: Send + Sync {
    fn id(&self) -> &'static str;
    fn icon(&self) -> &'static [u8];
    fn connections(&self) -> Vec<String>;
    async fn connect(&self, name: &str) -> Result<Arc<dyn Session>>;
}

#[async_trait]
pub trait Session: Send + Sync {
    fn resources(&self) -> &'static [ResourceKind];
    async fn list(&self, kind: ResourceKind) -> Result<ResourceTable>;
}
