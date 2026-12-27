use std::collections::BTreeMap;

use futures_util::join;
use k8s_openapi::{
    api::{
        core::v1::{PersistentVolume, PersistentVolumeClaim},
        storage::v1::StorageClass,
    },
    apimachinery::pkg::api::resource::Quantity,
};
use kube::Resource;
use tokio::sync::mpsc::Sender;

use super::{Cluster, EventScope, events, metrics::quantity, pages, storage};
use crate::{
    core::{
        Result,
        overview::{Claims, Class, Update, Volumes, add_state},
    },
    i18n,
};

pub(super) async fn load(cluster: &Cluster, namespace: Option<&str>, updates: &Sender<Update>) {
    join!(
        async {
            let result = claims(cluster, namespace).await;
            let _ = updates.send(Update::Claims(storage::PVC, result)).await;
        },
        async {
            let result = volumes(cluster).await;
            let _ = updates.send(Update::Volumes(storage::PV, result)).await;
        },
        async {
            let mut classes = BTreeMap::new();
            let result = pages(
                cluster,
                StorageClass::url_path(&(), None),
                "LIST storageclasses",
                |item: StorageClass| {
                    let default = storage::is_default(&item.metadata);
                    if let Some(name) = item.metadata.name {
                        classes.insert(
                            name,
                            Class {
                                provisioner: item.provisioner,
                                default,
                            },
                        );
                    }
                },
            )
            .await;
            let _ = updates
                .send(Update::Classes(storage::CLASSES, result.map(|_| classes)))
                .await;
        },
        async {
            let result = events(cluster, namespace, EventScope::Storage).await;
            let _ = updates.send(Update::Events(result)).await;
        }
    );
}

fn bytes(values: &Option<BTreeMap<String, Quantity>>) -> Option<f64> {
    quantity(&values.as_ref()?.get("storage")?.0)
}

fn add(total: &mut Option<f64>, amount: Option<f64>) {
    *total = total
        .zip(amount)
        .map(|(a, b)| a + b)
        .filter(|n| n.is_finite());
}

fn add_claim(result: &mut Claims, item: PersistentVolumeClaim) {
    let spec = item.spec.unwrap_or_default();
    let status = item.status.unwrap_or_default();
    let state = storage::status(&item.metadata, status.phase);
    add_state(&mut result.counts, state);
    if state == i18n::PENDING
        && item
            .metadata
            .creation_timestamp
            .is_some_and(|t| t.0 < result.pending_before)
    {
        result.pending_over_10m += 1;
    }
    let requested = bytes(&spec.resources.and_then(|r| r.requests));
    // Unbound claims have no allocation. A missing size on a bound claim is unknown, not zero.
    let allocated = if state == i18n::BOUND {
        bytes(&status.capacity)
    } else {
        Some(0.)
    };
    let namespace = item.metadata.namespace.unwrap_or_default();
    let class = storage::claim_class(spec.storage_class_name);
    for totals in [
        &mut result.totals,
        result.namespaces.entry(namespace).or_default(),
        result.classes.entry(class).or_default(),
    ] {
        totals.count += 1;
        add(&mut totals.requested, requested);
        add(&mut totals.allocated, allocated);
    }
}

async fn claims(cluster: &Cluster, namespace: Option<&str>) -> Result<Claims> {
    if namespace.is_some_and(|ns| !super::super::valid_label(ns)) {
        return Err(i18n::API_ERROR);
    }
    let mut result = Claims {
        pending_before: jiff::Timestamp::now() - std::time::Duration::from_secs(600),
        ..Default::default()
    };
    pages(
        cluster,
        PersistentVolumeClaim::url_path(&(), namespace),
        "LIST persistentvolumeclaims",
        |item| add_claim(&mut result, item),
    )
    .await?;
    Ok(result)
}

fn add_volume(result: &mut Volumes, item: PersistentVolume) {
    let spec = item.spec.unwrap_or_default();
    let state = storage::status(&item.metadata, item.status.and_then(|s| s.phase));
    add_state(&mut result.counts, state);
    let size = bytes(&spec.capacity);
    if state == i18n::AVAILABLE {
        add(&mut result.available, size);
    }
    if state == i18n::RELEASED && spec.persistent_volume_reclaim_policy.as_deref() == Some("Retain")
    {
        result.retained += 1;
    }
    if let (Some(name), Some(size)) = (item.metadata.name, size) {
        let top = &mut result.largest;
        let pos = top.partition_point(|(other, n)| *n > size || (*n == size && other < &name));
        if pos < 5 {
            top.insert(pos, (name, size));
            top.truncate(5);
        }
    }
}

async fn volumes(cluster: &Cluster) -> Result<Volumes> {
    let mut result = Volumes {
        counts: Vec::new(),
        available: Some(0.),
        retained: 0,
        largest: Vec::new(),
    };
    pages(
        cluster,
        PersistentVolume::url_path(&(), None),
        "LIST persistentvolumes",
        |item| add_volume(&mut result, item),
    )
    .await?;
    Ok(result)
}

#[test]
fn incomplete_bound_capacity_does_not_hide_other_namespaces_or_requests() {
    use k8s_openapi::serde_json::{from_value, json};
    let mut claims = Claims::default();
    for (ns, capacity) in [("a", "invalid"), ("b", "1Gi")] {
        let item = from_value(json!({
            "metadata": {"namespace": ns},
            "spec": {"resources": {"requests": {"storage": "1Gi"}}},
            "status": {"phase": "Bound", "capacity": {"storage": capacity}}
        }))
        .unwrap();
        add_claim(&mut claims, item);
    }
    assert_eq!(claims.totals.allocated, None);
    assert_eq!(claims.totals.requested, Some(2. * 1024_f64.powi(3)));
    assert_eq!(claims.namespaces["a"].allocated, None);
    assert_eq!(claims.namespaces["b"].allocated, Some(1024_f64.powi(3)));
    assert_eq!(claims.classes["—"].count, 2);
}
