use std::sync::Arc;

use async_trait::async_trait;
use k8s_openapi::api::core::v1::{Namespace, Node};
use k8s_openapi::apimachinery::pkg::apis::meta::v1::Time;
use kube::{
    Api, Resource, ResourceExt,
    api::ListParams,
    core::{ObjectList, Request},
};

use super::{Cluster, api_error, helm, storage, valid_component, valid_label, workloads};
use crate::core::{
    Cell, FilterKind, Inspection, ListOptions, Report, ResourceFolder, ResourceKind, ResourceRow,
    ResourceTable, Result, Session, SummaryRequest,
};
use crate::i18n::{self, Text};

pub(super) const NAME: (Text, FilterKind) = (i18n::NAME, FilterKind::Regex);
pub(super) const NAMESPACE: (Text, FilterKind) = (i18n::NAMESPACE, FilterKind::Regex);
pub(super) const CREATED: (Text, FilterKind) = (i18n::CREATED, FilterKind::DateRange);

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

pub(super) fn valid_object(name: &str, namespace: Option<&str>, namespaced: bool) -> bool {
    name.len() <= 253
        && name.split('.').all(valid_component)
        && namespace.is_some() == namespaced
        && namespace.is_none_or(valid_label)
}

fn object_path(kind: ResourceKind, path: &str) -> Option<(Option<&str>, &str)> {
    let (namespace, name) = match path.split_once('/') {
        Some((ns, name)) => (Some(ns), name),
        None => (None, path),
    };
    valid_object(name, namespace, kind.namespaced).then_some((namespace, name))
}

pub(super) fn link(kind: ResourceKind, path: Option<String>) -> Cell {
    let path = path.unwrap_or_default();
    if object_path(kind, &path).is_some() {
        Cell::Link(kind, path)
    } else {
        value(path)
    }
}

pub(super) fn timestamp(time: Option<Time>) -> Cell {
    time.map(|time| Cell::DateTime {
        text: time.0.strftime("%Y-%m-%d %H:%M:%S").to_string(),
        utc: jiff::tz::Offset::UTC.to_datetime(time.0),
    })
    .unwrap_or_else(|| Cell::Value("—".to_owned()))
}

pub(super) async fn table<K>(
    cluster: &Cluster,
    kind: ResourceKind,
    options: &ListOptions,
    columns: &'static [(Text, FilterKind)],
    row: impl Fn(K) -> ResourceRow,
) -> Result<ResourceTable>
where
    K: Resource<DynamicType = ()> + Clone + std::fmt::Debug + serde::de::DeserializeOwned,
{
    if let Some(path) = &options.object {
        let (namespace, name) = object_path(kind, path).ok_or(i18n::API_ERROR)?;
        let get = Request::new(K::url_path(&(), namespace))
            .get(name, &Default::default())
            .map_err(|_| i18n::API_ERROR)?;
        let item: K = cluster
            .requests
            .track(format!("GET {}", kind.id), cluster.client.request(get))
            .await
            .map_err(|error| match error {
                kube::Error::Api(status) if status.code == 404 => i18n::RESOURCE_GONE,
                other => api_error(other),
            })?;
        return Ok(ResourceTable {
            columns,
            rows: vec![super::yaml::row(cluster, item, kind.namespaced, row)],
            next: None,
            buffered: Default::default(),
        });
    }
    let namespace = options.namespace.as_deref().filter(|_| kind.namespaced);
    if namespace.is_some_and(|ns| !super::valid_label(ns)) {
        return Err(i18n::API_ERROR);
    }
    let mut params = ListParams::default().limit(options.limit);
    params.continue_token = options.token.clone();
    let list = Request::new(K::url_path(&(), namespace))
        .list(&params)
        .map_err(|_| i18n::API_ERROR)?;
    let mut page: ObjectList<K> = cluster
        .requests
        .track(format!("LIST {}", kind.id), cluster.client.request(list))
        .await
        .map_err(|error| match error {
            kube::Error::Api(status) if status.code == 410 => i18n::PAGE_EXPIRED,
            other => api_error(other),
        })?;
    let token = page.metadata.continue_.filter(|t| !t.is_empty());
    if token.is_some() && token == options.token {
        return Err(i18n::API_ERROR);
    }
    let next = token.map(|token| ListOptions {
        token: Some(token),
        ..options.clone()
    });
    let count = page.items.len().min(options.limit as usize);
    page.items[..count].sort_unstable_by(|a, b| {
        let (a, b) = (a.meta(), b.meta());
        (&a.namespace, &a.name).cmp(&(&b.namespace, &b.name))
    });
    let mut items = page
        .items
        .into_iter()
        .map(|item| super::yaml::row(cluster, item, kind.namespaced, &row));
    Ok(ResourceTable {
        columns,
        rows: items.by_ref().take(count).collect(),
        next,
        // Some API servers ignore limit. Keep the extra rows instead of listing them again.
        buffered: items.collect(),
    })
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
    fn summary(
        self: Arc<Self>,
        kind: ResourceKind,
        namespace: Option<&str>,
    ) -> Option<SummaryRequest> {
        if kind != workloads::PODS && !storage::WITH_ATTRIBUTES.kinds.contains(&kind) {
            return None;
        }
        let namespace = namespace.filter(|_| kind.namespaced).map(str::to_owned);
        Some(Box::pin(async move {
            super::overview::counts(&self, kind, namespace.as_deref()).await
        }))
    }

    async fn overview(
        &self,
        page: crate::core::overview::Overview,
        namespace: Option<&str>,
        updates: tokio::sync::mpsc::Sender<crate::core::overview::Update>,
    ) {
        super::overview::load(self, page, namespace, updates).await;
    }

    fn resources(&self) -> &'static [ResourceKind] {
        &[NODES, NAMESPACES]
    }

    fn folders(&self) -> &'static [ResourceFolder] {
        if self.volume_attributes_classes {
            &[workloads::WORKLOADS, storage::WITH_ATTRIBUTES]
        } else {
            &[workloads::WORKLOADS, storage::STORAGE]
        }
    }

    async fn optional_folders(&self) -> &'static [ResourceFolder] {
        if helm::has_releases(self).await {
            &[helm::HELM]
        } else {
            &[]
        }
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

    async fn inspect(&self, query: &Inspection) -> Result<Report> {
        match query {
            Inspection::Events { namespace, uid } => super::overview::events(
                self,
                namespace.as_deref(),
                super::overview::EventScope::Object(uid),
            )
            .await
            .map(Report::Events),
            Inspection::Related {
                source,
                namespace,
                name,
                target,
            } => storage::related(self, *source, namespace.as_deref(), name, *target)
                .await
                .map(|links| Report::Links(*target, links)),
        }
    }

    async fn list(&self, kind: ResourceKind, options: &ListOptions) -> Result<ResourceTable> {
        let params = ListParams::default();
        match kind {
            NODES => {
                const COLUMNS: &[(Text, FilterKind)] = &[
                    NAME,
                    (i18n::IP, FilterKind::Ip),
                    (
                        i18n::STATUS,
                        FilterKind::Multi(&[i18n::READY, i18n::NOT_READY, i18n::UNKNOWN]),
                    ),
                    CREATED,
                ];
                if options.object.is_some() {
                    return table(self, kind, options, COLUMNS, node_row).await;
                }
                let api = Api::<Node>::all(self.client.clone());
                let mut nodes = self
                    .requests
                    .track("LIST nodes", api.list(&params))
                    .await
                    .map_err(api_error)?
                    .items;
                nodes.sort_unstable_by(|a, b| a.metadata.name.cmp(&b.metadata.name));
                Ok(ResourceTable {
                    next: None,
                    buffered: Default::default(),
                    columns: COLUMNS,
                    rows: nodes
                        .into_iter()
                        .map(|node| super::yaml::row(self, node, false, node_row))
                        .collect(),
                })
            }
            NAMESPACES => Ok(ResourceTable {
                next: None,
                buffered: Default::default(),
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
            helm::RELEASES => helm::list(self, options).await,
            _ if storage::WITH_ATTRIBUTES.kinds.contains(&kind) => {
                storage::list(self, kind, options).await
            }
            _ => workloads::list(self, kind, options).await,
        }
    }
}
