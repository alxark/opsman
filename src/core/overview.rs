use std::collections::{BTreeMap, BTreeSet};

use super::{ResourceAction, ResourceKind, Result};
use crate::i18n::Text;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Overview {
    Cluster,
    Storage,
}

pub struct ClaimTotals {
    pub count: usize,
    pub requested: Option<f64>,
    pub allocated: Option<f64>,
}

impl Default for ClaimTotals {
    fn default() -> Self {
        Self {
            count: 0,
            requested: Some(0.),
            allocated: Some(0.),
        }
    }
}

#[derive(Default)]
pub struct Claims {
    pub counts: Vec<(Text, usize)>,
    pub totals: ClaimTotals,
    pub namespaces: BTreeMap<String, ClaimTotals>,
    pub classes: BTreeMap<String, ClaimTotals>,
    pub pending_before: jiff::Timestamp,
    pub pending_over_10m: usize,
}

pub struct Volumes {
    pub counts: Vec<(Text, usize)>,
    pub available: Option<f64>,
    pub retained: usize,
    pub largest: Vec<(String, f64)>,
}

pub struct Class {
    pub provisioner: String,
    pub default: bool,
}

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
    Claims(ResourceKind, Result<Claims>),
    Volumes(ResourceKind, Result<Volumes>),
    Classes(ResourceKind, Result<BTreeMap<String, Class>>),
    Events(Result<Vec<Event>>),
}
