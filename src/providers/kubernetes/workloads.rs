use std::fmt::Debug;

use k8s_openapi::api::{
    apps::v1::{Deployment, ReplicaSet, StatefulSet},
    batch::v1::{CronJob, Job, JobStatus},
    core::v1::{Pod, PodSpec},
};
use kube::{
    Api, Resource,
    api::{ListParams, ObjectMeta},
};
use serde::de::DeserializeOwned;

use super::{
    Cluster, api_error,
    resources::{timestamp, value},
};
use crate::core::ListOptions;
use crate::core::{
    Cell, FilterKind, ResourceFolder, ResourceKind, ResourceRow, ResourceTable, Result,
};
use crate::i18n::{self, Text};

const PODS: ResourceKind = ResourceKind {
    id: "pods",
    label: i18n::PODS,
    namespaced: true,
};
const DEPLOYMENTS: ResourceKind = ResourceKind {
    id: "deployments",
    label: i18n::DEPLOYMENTS,
    namespaced: true,
};
const REPLICA_SETS: ResourceKind = ResourceKind {
    id: "replicasets",
    label: i18n::REPLICA_SETS,
    namespaced: true,
};
const STATEFUL_SETS: ResourceKind = ResourceKind {
    id: "statefulsets",
    label: i18n::STATEFUL_SETS,
    namespaced: true,
};
const JOBS: ResourceKind = ResourceKind {
    id: "jobs",
    label: i18n::JOBS,
    namespaced: true,
};
const CRON_JOBS: ResourceKind = ResourceKind {
    id: "cronjobs",
    label: i18n::CRON_JOBS,
    namespaced: true,
};

pub(super) const WORKLOADS: ResourceFolder = ResourceFolder {
    id: "workloads",
    label: i18n::WORKLOADS,
    kinds: &[
        PODS,
        DEPLOYMENTS,
        REPLICA_SETS,
        STATEFUL_SETS,
        JOBS,
        CRON_JOBS,
    ],
};

const NAME: (Text, FilterKind) = (i18n::NAME, FilterKind::Regex);
const NAMESPACE: (Text, FilterKind) = (i18n::NAMESPACE, FilterKind::Regex);
const CREATED: (Text, FilterKind) = (i18n::CREATED, FilterKind::DateRange);
const REPLICA_COLUMNS: &[(Text, FilterKind)] = &[
    NAME,
    NAMESPACE,
    (i18n::REPLICAS_READY, FilterKind::Regex),
    (i18n::AVAILABLE, FilterKind::Regex),
    CREATED,
];
const PHASES: &[Text] = &[
    i18n::PENDING,
    i18n::RUNNING,
    i18n::SUCCEEDED,
    i18n::FAILED,
    i18n::UNKNOWN,
];

pub(super) async fn list(
    cluster: &Cluster,
    kind: ResourceKind,
    options: &ListOptions,
) -> Result<ResourceTable> {
    match kind {
        PODS => {
            table(
                cluster,
                options,
                &[
                    NAME,
                    NAMESPACE,
                    (i18n::PHASE, FilterKind::Multi(PHASES)),
                    (i18n::RESTARTS, FilterKind::Regex),
                    (i18n::IP, FilterKind::Ip),
                    (i18n::NODE, FilterKind::Regex),
                    CREATED,
                ],
                |pod| pod_row(pod, cluster),
            )
            .await
        }
        DEPLOYMENTS => {
            table(cluster, options, REPLICA_COLUMNS, |item: Deployment| {
                let spec = item.spec.unwrap_or_default();
                let status = item.status.unwrap_or_default();
                replicas(
                    item.metadata,
                    spec.replicas,
                    status.ready_replicas,
                    status.available_replicas,
                    spec.template.spec,
                )
            })
            .await
        }
        REPLICA_SETS => {
            table(cluster, options, REPLICA_COLUMNS, |item: ReplicaSet| {
                let spec = item.spec.unwrap_or_default();
                let status = item.status.unwrap_or_default();
                replicas(
                    item.metadata,
                    spec.replicas,
                    status.ready_replicas,
                    status.available_replicas,
                    spec.template.and_then(|t| t.spec),
                )
            })
            .await
        }
        STATEFUL_SETS => {
            table(cluster, options, REPLICA_COLUMNS, |item: StatefulSet| {
                let spec = item.spec.unwrap_or_default();
                let status = item.status.unwrap_or_default();
                replicas(
                    item.metadata,
                    spec.replicas,
                    status.ready_replicas,
                    status.available_replicas,
                    spec.template.spec,
                )
            })
            .await
        }
        JOBS => {
            table(
                cluster,
                options,
                &[
                    NAME,
                    NAMESPACE,
                    (i18n::ACTIVE_COUNT, FilterKind::Regex),
                    (i18n::SUCCEEDED, FilterKind::Regex),
                    (i18n::FAILED, FilterKind::Regex),
                    CREATED,
                ],
                job_row,
            )
            .await
        }
        CRON_JOBS => {
            table(
                cluster,
                options,
                &[
                    NAME,
                    NAMESPACE,
                    (i18n::SCHEDULE, FilterKind::Regex),
                    (i18n::SUSPENDED, FilterKind::Multi(&[i18n::YES, i18n::NO])),
                    (i18n::ACTIVE_COUNT, FilterKind::Regex),
                    (i18n::LAST_SCHEDULE, FilterKind::DateRange),
                    CREATED,
                ],
                cron_job_row,
            )
            .await
        }
        _ => Err(i18n::UNKNOWN_KIND),
    }
}

async fn table<K>(
    cluster: &Cluster,
    options: &ListOptions,
    columns: &'static [(Text, FilterKind)],
    row: impl Fn(K) -> ResourceRow,
) -> Result<ResourceTable>
where
    K: Resource<DynamicType = (), Scope = kube::core::NamespaceResourceScope>
        + Clone
        + Debug
        + DeserializeOwned,
{
    let mut rows = Vec::new();
    let mut has_more = false;
    let scopes = options.namespaces.len().max(1);
    for i in 0..scopes {
        let remaining = options.limit as usize - rows.len();
        if remaining == 0 {
            has_more = true;
            break;
        }
        // Share the budget so a busy namespace cannot crowd out later selections.
        let limit = remaining.div_ceil(scopes - i);
        let api = match options.namespaces.get(i) {
            Some(ns) if super::valid_label(ns) => Api::<K>::namespaced(cluster.client.clone(), ns),
            Some(_) => return Err(i18n::API_ERROR),
            None => Api::<K>::all(cluster.client.clone()),
        };
        let params = ListParams::default().limit(limit as u32);
        let page = cluster
            .requests
            .track(format!("LIST {}", K::plural(&())), api.list(&params))
            .await
            .map_err(api_error)?;
        has_more |=
            page.items.len() > limit || page.metadata.continue_.is_some_and(|s| !s.is_empty());
        rows.extend(
            page.items
                .into_iter()
                .take(limit)
                .map(|item| super::yaml::row(cluster, item, true, &row)),
        );
    }
    fn key(row: &ResourceRow) -> (&str, &str) {
        let [Cell::Value(name), Cell::Value(namespace), ..] = &row.cells[..] else {
            unreachable!("workload rows start with name and namespace");
        };
        (namespace, name)
    }
    rows.sort_unstable_by(|a, b| key(a).cmp(&key(b)));
    Ok(ResourceTable {
        columns,
        rows,
        has_more,
    })
}

fn workload(
    meta: ObjectMeta,
    state: Text,
    fields: impl IntoIterator<Item = Cell>,
    mut details: Vec<(Text, Cell)>,
) -> ResourceRow {
    let mut cells = vec![
        value(meta.name.unwrap_or_default()),
        value(meta.namespace.unwrap_or_default()),
    ];
    cells.extend(fields);
    cells.push(timestamp(meta.creation_timestamp));
    if let Some(owner) = meta
        .owner_references
        .unwrap_or_default()
        .into_iter()
        .find(|r| r.controller == Some(true))
    {
        details.push((
            i18n::OWNER,
            Cell::Value(format!("{}/{}", owner.kind, owner.name)),
        ));
    }
    ResourceRow {
        cells,
        details,
        actions: Vec::new(),
        state: Some(state),
    }
}

fn images(spec: &PodSpec) -> Cell {
    value(
        spec.containers
            .iter()
            .filter_map(|c| c.image.as_deref())
            .collect::<Vec<_>>()
            .join(", "),
    )
}

fn count(n: Option<i32>) -> Cell {
    Cell::Value(n.unwrap_or_default().to_string())
}

fn pod_row(pod: Pod, cluster: &Cluster) -> ResourceRow {
    let spec = pod.spec.unwrap_or_default();
    let status = pod.status.unwrap_or_default();
    let phase = match status.phase.as_deref() {
        Some("Pending") => i18n::PENDING,
        Some("Running") => i18n::RUNNING,
        Some("Succeeded") => i18n::SUCCEEDED,
        Some("Failed") => i18n::FAILED,
        _ => i18n::UNKNOWN,
    };
    let restarts: i64 = status
        .container_statuses
        .iter()
        .chain(&status.init_container_statuses)
        .flatten()
        .map(|c| i64::from(c.restart_count))
        .sum();
    let images = images(&spec);
    let actions = super::logs::actions(cluster, &pod.metadata, &spec);
    let mut row = workload(
        pod.metadata,
        phase,
        [
            Cell::Label(phase),
            Cell::Value(restarts.to_string()),
            value(status.pod_ip.unwrap_or_default()),
            value(spec.node_name.unwrap_or_default()),
        ],
        vec![
            (i18n::IMAGES, images),
            (i18n::STARTED, timestamp(status.start_time)),
        ],
    );
    row.actions = actions;
    row
}

pub(super) fn replica_state(ready: i32, desired: i32) -> Text {
    match (ready, desired) {
        (0, 0) => i18n::INACTIVE,
        (0, _) => i18n::UNAVAILABLE,
        (r, d) if r < d || d == 0 => i18n::PARTIAL,
        _ => i18n::HEALTHY,
    }
}

fn replicas(
    meta: ObjectMeta,
    desired: Option<i32>,
    ready: Option<i32>,
    available: Option<i32>,
    spec: Option<PodSpec>,
) -> ResourceRow {
    let ready = ready.unwrap_or_default();
    let desired = desired.unwrap_or(1);
    workload(
        meta,
        replica_state(ready, desired),
        [Cell::Value(format!("{ready}/{desired}")), count(available)],
        vec![(i18n::IMAGES, images(&spec.unwrap_or_default()))],
    )
}

pub(super) fn job_state(status: &JobStatus) -> Text {
    status
        .conditions
        .iter()
        .flatten()
        .filter(|condition| condition.status == "True")
        .find_map(|condition| match condition.type_.as_str() {
            "Complete" => Some(i18n::SUCCEEDED),
            "Failed" => Some(i18n::FAILED),
            "Suspended" => Some(i18n::SUSPENDED),
            _ => None,
        })
        .unwrap_or(if status.active.unwrap_or_default() > 0 {
            i18n::RUNNING
        } else {
            i18n::PENDING
        })
}

fn job_row(job: Job) -> ResourceRow {
    let status = job.status.unwrap_or_default();
    workload(
        job.metadata,
        job_state(&status),
        [
            count(status.active),
            count(status.succeeded),
            count(status.failed),
        ],
        vec![
            (i18n::STARTED, timestamp(status.start_time)),
            (i18n::COMPLETED, timestamp(status.completion_time)),
        ],
    )
}

fn cron_job_row(job: CronJob) -> ResourceRow {
    let spec = job.spec.unwrap_or_default();
    let status = job.status.unwrap_or_default();
    let suspended = spec.suspend.unwrap_or_default();
    let active = status.active.unwrap_or_default().len();
    workload(
        job.metadata,
        if suspended {
            i18n::SUSPENDED
        } else if active > 0 {
            i18n::RUNNING
        } else {
            i18n::IDLE
        },
        [
            value(spec.schedule),
            Cell::Label(if suspended { i18n::YES } else { i18n::NO }),
            Cell::Value(active.to_string()),
            timestamp(status.last_schedule_time),
        ],
        vec![
            (i18n::TIME_ZONE, value(spec.time_zone.unwrap_or_default())),
            (i18n::LAST_SUCCESS, timestamp(status.last_successful_time)),
        ],
    )
}

#[test]
fn controller_state_distinguishes_scaled_down_from_unavailable() {
    for (ready, desired, expected) in [
        (0, 0, i18n::INACTIVE),
        (0, 2, i18n::UNAVAILABLE),
        (1, 2, i18n::PARTIAL),
        (2, 2, i18n::HEALTHY),
    ] {
        let row = replicas(
            ObjectMeta::default(),
            Some(desired),
            Some(ready),
            None,
            None,
        );
        assert_eq!(row.state, Some(expected));
    }
}
