use super::{InstanceInfo, sdk::Ec2};
use crate::{
    core::{
        overview::{Overview, Update},
        *,
    },
    i18n::{self, Text},
};
use async_trait::async_trait;
use std::sync::Arc;

const INSTANCES: ResourceKind = ResourceKind {
    id: "aws.ec2.instances",
    label: i18n::INSTANCES,
    namespaced: false,
};
pub(super) const FOLDERS: &[ResourceFolder] = &[ResourceFolder {
    id: "aws.ec2",
    label: i18n::EC2,
    overview: None,
    kinds: &[INSTANCES],
}];

const STATES: &[Text] = &[
    i18n::PENDING,
    i18n::RUNNING,
    i18n::STOPPING,
    i18n::STOPPED,
    i18n::SHUTTING_DOWN,
    i18n::TERMINATED,
    i18n::UNKNOWN,
];

fn value(text: Option<String>) -> Cell {
    Cell::Value(text.filter(|s| !s.is_empty()).unwrap_or_else(|| "—".into()))
}

pub(super) fn table(mut instances: Vec<InstanceInfo>) -> ResourceTable {
    fn key(s: &InstanceInfo) -> (&str, Option<&str>) {
        (
            s.name.as_deref().filter(|s| !s.is_empty()).unwrap_or("—"),
            s.id.as_deref(),
        )
    }
    instances.sort_by(|a, b| key(a).cmp(&key(b)));
    let rows = instances
        .into_iter()
        .map(|instance| {
            let status = match instance.state.as_deref() {
                Some("pending") => i18n::PENDING,
                Some("running") => i18n::RUNNING,
                Some("stopping") => i18n::STOPPING,
                Some("stopped") => i18n::STOPPED,
                Some("shutting-down") => i18n::SHUTTING_DOWN,
                Some("terminated") => i18n::TERMINATED,
                _ => i18n::UNKNOWN,
            };
            ResourceRow {
                cells: vec![
                    value(instance.name),
                    value(instance.id),
                    Cell::Label(status),
                    value(instance.instance_type),
                    value(instance.private_ip),
                    value(instance.public_ip),
                ],
                details: vec![],
                actions: vec![],
                state: None,
            }
        })
        .collect();
    ResourceTable {
        columns: &[
            (i18n::NAME, FilterKind::Regex),
            (i18n::INSTANCE_ID, FilterKind::Regex),
            (i18n::STATUS, FilterKind::Multi(STATES)),
            (i18n::INSTANCE_TYPE, FilterKind::Regex),
            (i18n::PRIVATE_IP, FilterKind::Ip),
            (i18n::PUBLIC_IP, FilterKind::Ip),
        ],
        rows,
        next: None,
        buffered: Default::default(),
    }
}

#[async_trait]
impl Session for Ec2 {
    fn folders(&self) -> &'static [ResourceFolder] {
        FOLDERS
    }
    fn resources(&self) -> &'static [ResourceKind] {
        &[]
    }
    async fn optional_folders(&self) -> &'static [ResourceFolder] {
        &[]
    }
    async fn namespaces(&self) -> Result<Vec<String>> {
        Ok(vec![])
    }
    async fn overview(&self, _: Overview, _: Option<&str>, _: tokio::sync::mpsc::Sender<Update>) {}
    fn summary(self: Arc<Self>, _: ResourceKind, _: Option<&str>) -> Option<SummaryRequest> {
        None
    }
    async fn inspect(&self, _: &Inspection) -> Result<Report> {
        Err(i18n::UNKNOWN_KIND)
    }
    async fn list(&self, kind: ResourceKind, _: &ListOptions) -> Result<ResourceTable> {
        if kind != INSTANCES {
            return Err(i18n::UNKNOWN_KIND);
        }
        Ok(table(self.instances().await?))
    }
}
