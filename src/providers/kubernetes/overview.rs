mod metrics;
mod pods;

use std::cmp::Reverse;

use futures_util::{StreamExt, join, stream::FuturesUnordered};
use k8s_openapi::api::{
    apps::v1::{Deployment, ReplicaSet, StatefulSet},
    batch::v1::{CronJob, Job, JobStatus},
    core::v1::{Event as KubeEvent, Node, Pod},
};
use kube::{
    Resource,
    api::ListParams,
    core::{ObjectList, Request},
};
use serde::{Deserialize, de::DeserializeOwned};
use tokio::sync::mpsc::Sender;

use super::{
    Cluster, api_error,
    resources::NODES,
    workloads::{WORKLOADS, job_state, replica_state},
    yaml,
};
use crate::core::{
    ResourceKind, Result, Session,
    overview::{Event, Update},
};
use crate::i18n::{self, Text};

pub(super) async fn load(cluster: &Cluster, updates: Sender<Update>) {
    let url = &cluster.log_config.cluster_url;
    let endpoint = url
        .authority()
        .map(|a| a.as_str().rsplit('@').next().unwrap_or_default())
        .unwrap_or_default();
    let _ = updates
        .send(Update::Cluster {
            endpoint: endpoint.to_owned(),
            version: cluster.version.clone(),
            nodes: NODES,
            workloads: WORKLOADS.kinds,
        })
        .await;
    let updates = &updates;
    join!(
        async {
            let result = cluster.namespaces().await.map(|items| items.len());
            let _ = updates.send(Update::Namespaces(result)).await;
        },
        metrics::load(cluster, updates),
        async {
            let mut pending = FuturesUnordered::new();
            for &kind in WORKLOADS.kinds {
                pending.push(async move { Update::Workload(kind, counts(cluster, kind).await) });
                if pending.len() == 3
                    && let Some(result) = pending.next().await
                {
                    let _ = updates.send(result).await;
                }
            }
            while let Some(result) = pending.next().await {
                let _ = updates.send(result).await;
            }
        },
        async {
            let result = events(cluster).await;
            let _ = updates.send(Update::Events(result)).await;
        },
    );
}

async fn pages<T: DeserializeOwned + Clone + std::fmt::Debug>(
    cluster: &Cluster,
    path: String,
    operation: &str,
    mut add: impl FnMut(T),
) -> Result<()> {
    let request = Request::new(path);
    let mut params = ListParams::default().limit(500);
    loop {
        let list = request.list(&params).map_err(|_| i18n::API_ERROR)?;
        let page: ObjectList<T> = cluster
            .requests
            .track(operation, cluster.client.request(list))
            .await
            .map_err(api_error)?;
        page.items.into_iter().for_each(&mut add);
        if !advance(&mut params, page.metadata.continue_)? {
            return Ok(());
        }
    }
}

fn advance(params: &mut ListParams, token: Option<String>) -> Result<bool> {
    let Some(token) = token.filter(|t| !t.is_empty()) else {
        return Ok(false);
    };
    if params.continue_token.as_ref() == Some(&token) {
        return Err(i18n::API_ERROR);
    }
    params.continue_token = Some(token);
    Ok(true)
}

// Skip templates, managed fields and container specs when counting large lists.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Workload {
    spec: Spec,
    status: Status,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Spec {
    replicas: Option<i32>,
    suspend: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Status {
    ready_replicas: i32,
}

async fn counts(cluster: &Cluster, kind: ResourceKind) -> Result<Vec<(Text, usize)>> {
    let mut totals = Vec::new();
    let mut add = |state: Text| {
        if let Some((_, n)) = totals.iter_mut().find(|(s, _)| *s == state) {
            *n += 1;
        } else {
            totals.push((state, 1));
        }
    };
    let operation = format!("LIST {}", kind.id);
    let path = match kind.id {
        "pods" => {
            pods::load(cluster, add).await?;
            return Ok(totals);
        }
        "deployments" => Deployment::url_path(&(), None),
        "replicasets" => ReplicaSet::url_path(&(), None),
        "statefulsets" => StatefulSet::url_path(&(), None),
        "cronjobs" => CronJob::url_path(&(), None),
        "jobs" => {
            #[derive(Clone, Debug, Deserialize)]
            struct JobSummary {
                #[serde(default)]
                status: JobStatus,
            }
            pages(
                cluster,
                Job::url_path(&(), None),
                &operation,
                |job: JobSummary| add(job_state(&job.status)),
            )
            .await?;
            return Ok(totals);
        }
        _ => return Err(i18n::UNKNOWN_KIND),
    };
    pages(cluster, path, &operation, |item: Workload| {
        add(match kind.id {
            "cronjobs" if item.spec.suspend => i18n::SUSPENDED,
            "cronjobs" => i18n::ENABLED,
            _ => replica_state(item.status.ready_replicas, item.spec.replicas.unwrap_or(1)),
        })
    })
    .await?;
    Ok(totals)
}

fn event(cluster: &Cluster, item: KubeEvent) -> Event {
    let object = item.involved_object;
    let name = object.name.as_deref().unwrap_or_default();
    let ns = object.namespace.as_deref().filter(|s| !s.is_empty());
    let kind = object.kind.as_deref().unwrap_or_default();
    let action = match (object.api_version.as_deref(), kind) {
        (Some("v1"), "Node") => yaml::action::<Node>(cluster, name, ns, false),
        (Some("v1"), "Pod") => yaml::action::<Pod>(cluster, name, ns, true),
        (Some("apps/v1"), "Deployment") => yaml::action::<Deployment>(cluster, name, ns, true),
        (Some("apps/v1"), "ReplicaSet") => yaml::action::<ReplicaSet>(cluster, name, ns, true),
        (Some("apps/v1"), "StatefulSet") => yaml::action::<StatefulSet>(cluster, name, ns, true),
        (Some("batch/v1"), "Job") => yaml::action::<Job>(cluster, name, ns, true),
        (Some("batch/v1"), "CronJob") => yaml::action::<CronJob>(cluster, name, ns, true),
        _ => None,
    };
    Event {
        last_seen: item
            .series
            .as_ref()
            .and_then(|s| s.last_observed_time.as_ref())
            .map(|t| t.0)
            .or_else(|| item.last_timestamp.map(|t| t.0))
            .or_else(|| item.event_time.map(|t| t.0))
            .or_else(|| item.metadata.creation_timestamp.map(|t| t.0)),
        category: item.type_.unwrap_or_default(),
        namespace: ns.unwrap_or("—").to_owned(),
        object: format!("{kind}/{name}"),
        reason: item.reason.unwrap_or_default(),
        message: item.message.unwrap_or_default(),
        count: item
            .series
            .and_then(|s| s.count)
            .or(item.count)
            .unwrap_or(1),
        action,
    }
}

async fn events(cluster: &Cluster) -> Result<Vec<Event>> {
    let mut items = Vec::new();
    pages(
        cluster,
        KubeEvent::url_path(&(), None),
        "LIST events",
        |item| {
            items.push(event(cluster, item));
        },
    )
    .await?;
    items.sort_unstable_by_key(|e| Reverse(e.last_seen));
    Ok(items)
}
