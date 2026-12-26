use async_trait::async_trait;
use k8s_openapi::api::core::v1::{Namespace, Node};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::Time;
use kube::{Api, ResourceExt, api::ListParams};

use super::{Cluster, api_error, workloads};
use crate::core::ListOptions;
use crate::core::{
    Cell, FilterKind, ResourceFolder, ResourceKind, ResourceRow, ResourceTable, Result, Session,
};
use crate::i18n;

pub(super) const NODES: ResourceKind = ResourceKind {
    id: "nodes",
    label: i18n::NODES,
    namespaced: false,
};
const NAMESPACES: ResourceKind = ResourceKind {
    id: "namespaces",
    label: i18n::NAMESPACES,
    namespaced: false,
};

pub(super) fn value(s: String) -> Cell {
    Cell::Value(if s.is_empty() { "—".to_owned() } else { s })
}

pub(super) fn timestamp(time: Option<Time>) -> Cell {
    time.map(|time| Cell::DateTime {
        text: time.0.strftime("%Y-%m-%d %H:%M:%S").to_string(),
        utc: jiff::tz::Offset::UTC.to_datetime(time.0).date(),
    })
    .unwrap_or_else(|| Cell::Value("—".to_owned()))
}

fn node_row(node: Node) -> ResourceRow {
    let name = node.name_any();
    let status = node.status.unwrap_or_default();
    let addresses = status.addresses.unwrap_or_default();
    let ip = ["InternalIP", "ExternalIP"]
        .into_iter()
        .find_map(|kind| {
            addresses
                .iter()
                .find(|a| a.type_ == kind && !a.address.is_empty())
        })
        .map_or("—", |a| a.address.as_str());
    let ready = status
        .conditions
        .as_deref()
        .unwrap_or_default()
        .iter()
        .find(|c| c.type_ == "Ready")
        .map(|c| c.status.as_str());
    let state = match ready {
        Some("True") => i18n::READY,
        Some("False") => i18n::NOT_READY,
        _ => i18n::UNKNOWN,
    };
    let created = timestamp(node.metadata.creation_timestamp);
    let info = status.node_info.unwrap_or_default();
    let spec = node.spec.unwrap_or_default();
    let capacity = status.capacity.unwrap_or_default();
    let quantity = |key: &str| capacity.get(key).map(|q| q.0.clone()).unwrap_or_default();
    let scheduling = if spec.unschedulable == Some(true) {
        i18n::YES
    } else {
        i18n::NO
    };
    ResourceRow {
        actions: Vec::new(),
        state: None,
        cells: vec![
            Cell::Value(name),
            Cell::Value(ip.to_owned()),
            Cell::Label(state),
            created,
        ],
        details: vec![
            (i18n::CORDON, Cell::Label(scheduling)),
            (i18n::KUBELET, value(info.kubelet_version)),
            (i18n::RUNTIME, value(info.container_runtime_version)),
            (i18n::OS_IMAGE, value(info.os_image)),
            (i18n::KERNEL, value(info.kernel_version)),
            (i18n::ARCH, value(info.architecture)),
            (i18n::CPU_CAPACITY, value(quantity("cpu"))),
            (i18n::MEMORY_CAPACITY, value(quantity("memory"))),
            (i18n::POD_CAPACITY, value(quantity("pods"))),
            (i18n::POD_CIDR, value(spec.pod_cidr.unwrap_or_default())),
        ],
    }
}

#[async_trait]
impl Session for Cluster {
    async fn overview(&self, updates: tokio::sync::mpsc::Sender<crate::core::overview::Update>) {
        super::overview::load(self, updates).await;
    }

    fn resources(&self) -> &'static [ResourceKind] {
        &[NODES, NAMESPACES]
    }

    fn folders(&self) -> &'static [ResourceFolder] {
        &[workloads::WORKLOADS]
    }

    async fn namespaces(&self) -> Result<Vec<String>> {
        let api = Api::<Namespace>::all(self.client.clone());
        let mut names = self
            .requests
            .track("LIST namespaces", api.list_metadata(&ListParams::default()))
            .await
            .map_err(api_error)?
            .items
            .into_iter()
            .filter_map(|ns| ns.metadata.name)
            .collect::<Vec<_>>();
        names.sort_unstable();
        Ok(names)
    }

    async fn list(&self, kind: ResourceKind, options: &ListOptions) -> Result<ResourceTable> {
        let params = ListParams::default();
        match kind {
            NODES => {
                let api = Api::<Node>::all(self.client.clone());
                let mut nodes = self
                    .requests
                    .track("LIST nodes", api.list(&params))
                    .await
                    .map_err(api_error)?
                    .items;
                nodes.sort_unstable_by(|a, b| a.metadata.name.cmp(&b.metadata.name));
                Ok(ResourceTable {
                    has_more: false,
                    columns: &[
                        (i18n::NAME, FilterKind::Regex),
                        (i18n::IP, FilterKind::Ip),
                        (
                            i18n::STATUS,
                            FilterKind::Multi(&[i18n::READY, i18n::NOT_READY, i18n::UNKNOWN]),
                        ),
                        (i18n::CREATED, FilterKind::DateRange),
                    ],
                    rows: nodes
                        .into_iter()
                        .map(|node| super::yaml::row(self, node, false, node_row))
                        .collect(),
                })
            }
            NAMESPACES => Ok(ResourceTable {
                has_more: false,
                columns: &[(i18n::NAME, FilterKind::None)],
                rows: self
                    .namespaces()
                    .await?
                    .into_iter()
                    .map(|ns| ResourceRow {
                        actions: Vec::new(),
                        cells: vec![Cell::Value(ns)],
                        details: Vec::new(),
                        state: None,
                    })
                    .collect(),
            }),
            _ => workloads::list(self, kind, options).await,
        }
    }
}
