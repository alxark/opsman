use std::collections::BTreeMap;

use k8s_openapi::{api::core::v1::Secret, apimachinery::pkg::apis::meta::v1::Time};
use kube::{Api, api::ListParams};

use super::{
    Cluster, api_error,
    resources::{NAME, NAMESPACE, timestamp, valid_object, value},
    valid_label,
};
use crate::{
    core::{
        Cell, FilterKind, ListOptions, ResourceFolder, ResourceKind, ResourceRow, ResourceTable,
        Result,
    },
    i18n,
};

pub(super) const RELEASES: ResourceKind = ResourceKind {
    id: "helm-releases",
    label: i18n::RELEASES,
    namespaced: true,
};
pub(super) const HELM: ResourceFolder = ResourceFolder {
    id: "helm",
    label: i18n::HELM,
    overview: None,
    kinds: &[RELEASES],
};

struct Revision {
    number: u64,
    status: String,
    created: Option<Time>,
}

async fn releases(
    cluster: &Cluster,
    namespace: Option<&str>,
    probe: bool,
) -> Result<BTreeMap<(String, String), Revision>> {
    let api = match namespace {
        Some(ns) if valid_label(ns) => Api::<Secret>::namespaced(cluster.client.clone(), ns),
        Some(_) => return Err(i18n::API_ERROR),
        None => Api::<Secret>::all(cluster.client.clone()),
    };
    let mut params = ListParams::default()
        .labels("owner=helm,name,version")
        .fields("type=helm.sh/release.v1")
        .limit(if probe { 1 } else { 500 });
    let mut latest = BTreeMap::new();
    loop {
        // Never use the generic table loader: it fetches full objects and exposes YAML.
        let page = cluster
            .requests
            .track("LIST helm-releases", api.list_metadata(&params))
            .await
            .map_err(api_error)?;
        for item in page.items {
            let meta = item.metadata;
            let (Some(ns), Some(mut labels)) = (meta.namespace, meta.labels) else {
                continue;
            };
            let Some(name) = labels.remove("name") else {
                continue;
            };
            let Some(number) = labels.get("version").and_then(|v| v.parse::<u64>().ok()) else {
                continue;
            };
            if number == 0 || !valid_object(&name, Some(&ns), true) {
                continue;
            }
            let key = (ns, name);
            if latest
                .get(&key)
                .is_some_and(|r: &Revision| r.number >= number)
            {
                continue;
            }
            latest.insert(
                key,
                Revision {
                    number,
                    status: labels.remove("status").unwrap_or_default(),
                    created: meta.creation_timestamp,
                },
            );
            if probe {
                return Ok(latest);
            }
        }
        let Some(token) = page.metadata.continue_.filter(|t| !t.is_empty()) else {
            return Ok(latest);
        };
        if params.continue_token.as_ref() == Some(&token) {
            return Err(i18n::API_ERROR);
        }
        params.continue_token = Some(token);
    }
}

pub(super) async fn has_releases(cluster: &Cluster) -> bool {
    releases(cluster, None, true)
        .await
        .is_ok_and(|r| !r.is_empty())
}

pub(super) async fn list(cluster: &Cluster, options: &ListOptions) -> Result<ResourceTable> {
    let latest = releases(cluster, options.namespace.as_deref(), false).await?;
    let mut rows = latest
        .into_iter()
        .map(|((ns, name), revision)| ResourceRow {
            cells: vec![
                Cell::Value(name),
                Cell::Value(ns),
                Cell::Value(revision.number.to_string()),
                value(revision.status),
            ],
            details: vec![(i18n::REVISION_CREATED, timestamp(revision.created))],
            actions: Vec::new(),
            state: None,
        });
    Ok(ResourceTable {
        columns: &[
            NAME,
            NAMESPACE,
            (i18n::REVISION, FilterKind::None),
            (i18n::STATUS, FilterKind::Regex),
        ],
        rows: rows.by_ref().take(options.limit as usize).collect(),
        buffered: rows.collect(),
        next: None,
    })
}
