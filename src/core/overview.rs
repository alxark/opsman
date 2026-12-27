use std::collections::BTreeSet;

use super::{ResourceAction, ResourceKind, Result};
use crate::i18n::Text;

pub fn add_state(counts: &mut Vec<(Text, usize)>, state: Text) {
    if let Some((_, count)) = counts.iter_mut().find(|(label, _)| *label == state) {
        *count += 1;
    } else {
        counts.push((state, 1));
    }
}

#[derive(Default)]
pub struct Resources {
    pub cpu: Option<f64>,
    pub memory: Option<f64>,
}

#[derive(Default)]
pub struct Nodes {
    pub ready: usize,
    pub total: usize,
    pub capacity: Resources,
    pub allocatable: Resources,
    pub architectures: BTreeSet<String>,
    pub runtimes: BTreeSet<String>,
    pub kubelets: BTreeSet<String>,
}

pub struct Event {
    pub last_seen: Option<jiff::Timestamp>,
    pub category: String,
    pub namespace: String,
    pub object: String,
    pub reason: String,
    pub message: String,
    pub count: i32,
    pub action: Option<ResourceAction>,
}

pub enum Update {
    Cluster {
        endpoint: String,
        version: Option<String>,
        nodes: ResourceKind,
        workloads: &'static [ResourceKind],
    },
    Namespaces(Result<usize>),
    Nodes(Result<Nodes>),
    Usage(Result<Resources>),
    Workload(ResourceKind, Result<Vec<(Text, usize)>>),
    Events(Result<Vec<Event>>),
}
