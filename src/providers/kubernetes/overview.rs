mod metrics;
mod phases;
mod volumes;

use std::cmp::Reverse;

use futures_util::{StreamExt, join, stream::FuturesUnordered};
use k8s_openapi::api::{
    apps::v1::{Deployment, ReplicaSet, StatefulSet},
    batch::v1::{CronJob, Job, JobStatus},
    core::v1::{Event as KubeEvent, Node, PersistentVolume, PersistentVolumeClaim, Pod},
    storage::v1::{CSIDriver, StorageClass, VolumeAttachment, VolumeAttributesClass},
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
    storage,
    workloads::{WORKLOADS, job_state, replica_state},
    yaml,
};
use crate::core::{
    ResourceKind, Result, Session,
    overview::{Event, Overview, Update, add_state},
};
use crate::i18n::{self, Text};

pub(super) async fn load(
    cluster: &Cluster,
    page: Overview,
    namespace: Option<&str>,
    updates: Sender<Update>,
) {
    if page == Overview::Storage {
        return volumes::load(cluster, namespace, &updates).await;
    }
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
                pending.push(async move {
                    Update::Workload(kind, counts(cluster, kind, namespace).await)
                });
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
            let result = events(cluster, namespace, EventScope::All).await;
            let _ = updates.send(Update::Events(result)).await;
        },
    );
}

pub(super) async fn pages<T: DeserializeOwned + Clone + std::fmt::Debug>(
    cluster: &Cluster,
    path: String,
    operation: &str,
    add: impl FnMut(T),
) -> Result<()> {
    list_pages(cluster, path, operation, ListParams::default(), add).await
}

async fn list_pages<T: DeserializeOwned + Clone + std::fmt::Debug>(
    cluster: &Cluster,
    path: String,
    operation: &str,
    params: ListParams,
    mut add: impl FnMut(T),
) -> Result<()> {
    let request = Request::new(path);
    let mut params = params.limit(500);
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

pub(super) async fn counts(
    cluster: &Cluster,
    kind: ResourceKind,
    namespace: Option<&str>,
) -> Result<Vec<(Text, usize)>> {
    if namespace.is_some_and(|ns| !super::valid_label(ns)) {
        return Err(i18n::API_ERROR);
    }
    let mut totals = Vec::new();
    let mut add = |state| add_state(&mut totals, state);
    let operation = format!("LIST {}", kind.id);
    let path = match kind.id {
        "pods" | "persistentvolumeclaims" | "persistentvolumes" => {
            phases::load(cluster, kind, namespace, add).await?;
            return Ok(totals);
        }
        "storageclasses" => {
            pages(
                cluster,
                StorageClass::url_path(&(), None),
                &operation,
                |class: StorageClass| {
                    add(if storage::is_default(&class.metadata) {
                        i18n::DEFAULT_CLASS
                    } else {
                        i18n::OTHER_CLASSES
                    });
                },
            )
            .await?;
            return Ok(totals);
        }
        "volumeattachments" => {
            pages(
                cluster,
                VolumeAttachment::url_path(&(), None),
                &operation,
                |item: VolumeAttachment| add(storage::attachment_state(&item)),
            )
            .await?;
            return Ok(totals);
        }
        "volumeattributesclasses" | "csidrivers" => {
            let path = if kind == storage::DRIVERS {
                CSIDriver::url_path(&(), None)
            } else {
                VolumeAttributesClass::url_path(&(), None)
            };
            pages(cluster, path, &operation, |_: serde::de::IgnoredAny| {
                add(i18n::TOTAL)
            })
            .await?;
            return Ok(totals);
        }
        "deployments" => Deployment::url_path(&(), namespace),
        "replicasets" => ReplicaSet::url_path(&(), namespace),
        "statefulsets" => StatefulSet::url_path(&(), namespace),
        "cronjobs" => CronJob::url_path(&(), namespace),
        "jobs" => {
            #[derive(Clone, Debug, Deserialize)]
            struct JobSummary {
                #[serde(default)]
                status: JobStatus,
            }
            pages(
                cluster,
                Job::url_path(&(), namespace),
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
        (Some("v1"), "PersistentVolumeClaim") => {
            yaml::action::<PersistentVolumeClaim>(cluster, name, ns, true)
        }
        (Some("v1"), "PersistentVolume") => {
            yaml::action::<PersistentVolume>(cluster, name, ns, false)
        }
        (Some("storage.k8s.io/v1"), "StorageClass") => {
            yaml::action::<StorageClass>(cluster, name, ns, false)
        }
        (Some("storage.k8s.io/v1"), "VolumeAttributesClass") => {
            yaml::action::<VolumeAttributesClass>(cluster, name, ns, false)
        }
        (Some("storage.k8s.io/v1"), "VolumeAttachment") => {
            yaml::action::<VolumeAttachment>(cluster, name, ns, false)
        }
        (Some("storage.k8s.io/v1"), "CSIDriver") => {
            yaml::action::<CSIDriver>(cluster, name, ns, false)
        }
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

pub(super) enum EventScope<'a> {
    All,
    Object(&'a str),
    Storage,
}

pub(super) async fn events(
    cluster: &Cluster,
    namespace: Option<&str>,
    scope: EventScope<'_>,
) -> Result<Vec<Event>> {
    if namespace.is_some_and(|ns| !super::valid_label(ns)) {
        return Err(i18n::API_ERROR);
    }
    let mut params = ListParams::default();
    if let EventScope::Object(uid) = scope {
        if uid.is_empty() || uid.contains([',', '=', '\\']) {
            return Err(i18n::API_ERROR);
        }
        params = params.fields(&format!("involvedObject.uid={uid}"));
    }
    let mut items = Vec::new();
    list_pages(
        cluster,
        KubeEvent::url_path(&(), namespace),
        "LIST events",
        params,
        |item: KubeEvent| {
            let object = &item.involved_object;
            let include = match scope {
                EventScope::All => true,
                EventScope::Object(uid) => object.uid.as_deref() == Some(uid),
                EventScope::Storage => {
                    matches!(
                        object.kind.as_deref(),
                        Some(
                            "PersistentVolumeClaim"
                                | "PersistentVolume"
                                | "StorageClass"
                                | "VolumeAttributesClass"
                                | "VolumeAttachment"
                                | "CSIDriver"
                                | "CSINode"
                        )
                    ) || (object.kind.as_deref() == Some("Pod")
                        && matches!(
                            item.reason.as_deref(),
                            Some(
                                "FailedMount"
                                    | "FailedAttachVolume"
                                    | "FailedMapVolume"
                                    | "FailedUnmount"
                                    | "FailedUnmapVolume"
                                    | "SuccessfulAttachVolume"
                            )
                        ))
                }
            };
            if include {
                items.push(event(cluster, item));
            }
        },
    )
    .await?;
    items.sort_unstable_by_key(|e| Reverse(e.last_seen));
    Ok(items)
}
