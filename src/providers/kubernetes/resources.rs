use async_trait::async_trait;
use k8s_openapi::api::core::v1::{Namespace, Node};
use kube::{Api, ResourceExt, api::ListParams};

use super::{Cluster, api_error};
use crate::core::{Cell, FilterKind, ResourceKind, ResourceRow, ResourceTable, Result, Session};
use crate::i18n;

const NODES: ResourceKind = ResourceKind {
    id: "nodes",
    label: i18n::NODES,
};
const NAMESPACES: ResourceKind = ResourceKind {
    id: "namespaces",
    label: i18n::NAMESPACES,
};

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
    let created = node
        .metadata
        .creation_timestamp
        .map(|time| Cell::DateTime {
            text: time.0.strftime("%Y-%m-%d %H:%M:%S").to_string(),
            utc: jiff::tz::Offset::UTC.to_datetime(time.0).date(),
        })
        .unwrap_or_else(|| Cell::Value("—".to_owned()));
    let info = status.node_info.unwrap_or_default();
    let spec = node.spec.unwrap_or_default();
    let capacity = status.capacity.unwrap_or_default();
    let quantity = |key: &str| capacity.get(key).map(|q| q.0.clone()).unwrap_or_default();
    let value = |s: String| Cell::Value(if s.is_empty() { "—".to_owned() } else { s });
    let scheduling = if spec.unschedulable == Some(true) {
        i18n::CORDONED
    } else {
        i18n::NOT_CORDONED
    };
    ResourceRow {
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
    fn resources(&self) -> &'static [ResourceKind] {
        &[NODES, NAMESPACES]
    }

    async fn list(&self, kind: ResourceKind) -> Result<ResourceTable> {
        let params = ListParams::default();
        match kind {
            NODES => {
                let mut nodes = Api::<Node>::all(self.0.clone())
                    .list(&params)
                    .await
                    .map_err(api_error)?
                    .items;
                nodes.sort_unstable_by(|a, b| a.metadata.name.cmp(&b.metadata.name));
                Ok(ResourceTable {
                    columns: &[
                        (i18n::NAME, FilterKind::Regex),
                        (i18n::IP, FilterKind::Ip),
                        (
                            i18n::STATUS,
                            FilterKind::Multi(&[i18n::READY, i18n::NOT_READY, i18n::UNKNOWN]),
                        ),
                        (i18n::CREATED, FilterKind::DateRange),
                    ],
                    rows: nodes.into_iter().map(node_row).collect(),
                })
            }
            NAMESPACES => {
                let mut namespaces = Api::<Namespace>::all(self.0.clone())
                    .list_metadata(&params)
                    .await
                    .map_err(api_error)?
                    .items;
                namespaces.sort_unstable_by(|a, b| a.metadata.name.cmp(&b.metadata.name));
                Ok(ResourceTable {
                    columns: &[(i18n::NAME, FilterKind::None)],
                    rows: namespaces
                        .into_iter()
                        .map(|ns| ResourceRow {
                            cells: vec![Cell::Value(ns.name_any())],
                            details: Vec::new(),
                        })
                        .collect(),
                })
            }
            _ => Err(i18n::UNKNOWN_KIND),
        }
    }
}
