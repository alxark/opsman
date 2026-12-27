use std::collections::{BTreeMap, BTreeSet};

use k8s_openapi::{api::core::v1::Node, apimachinery::pkg::api::resource::Quantity};
use kube::{Resource, api::ObjectMeta};
use serde::Deserialize;
use tokio::sync::mpsc::Sender;

use super::{Cluster, pages};
use crate::{
    core::{
        Result,
        overview::{Nodes, Resources, Update},
    },
    i18n,
};

type Quantities = BTreeMap<String, Quantity>;

pub(super) fn quantity(raw: &str) -> Option<f64> {
    let number = raw.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let factor = match &raw[number.len()..] {
        "" => 1.,
        "n" => 1e-9,
        "u" => 1e-6,
        "m" => 1e-3,
        "k" => 1e3,
        "M" => 1e6,
        "G" => 1e9,
        "T" => 1e12,
        "P" => 1e15,
        "E" => 1e18,
        "Ki" => 1024.,
        "Mi" => 1024_f64.powi(2),
        "Gi" => 1024_f64.powi(3),
        "Ti" => 1024_f64.powi(4),
        "Pi" => 1024_f64.powi(5),
        "Ei" => 1024_f64.powi(6),
        _ => return None,
    };
    let value = number.parse::<f64>().ok()? * factor;
    (value.is_finite() && value >= 0.).then_some(value)
}

fn sum(total: &mut Resources, values: &Quantities, first: bool) {
    let add = |key, current: Option<f64>| {
        let value = quantity(&values.get(key)?.0)?;
        Some(if first { value } else { current? + value })
    };
    total.cpu = add("cpu", total.cpu);
    total.memory = add("memory", total.memory);
}

#[derive(Clone, Debug, Deserialize)]
struct NodeMetrics {
    metadata: ObjectMeta,
    usage: Quantities,
}

async fn usage(cluster: &Cluster, mut missing: BTreeSet<String>) -> Result<Resources> {
    let mut total = Resources::default();
    let mut first = true;
    pages(
        cluster,
        "/apis/metrics.k8s.io/v1beta1/nodes".to_owned(),
        "LIST node metrics",
        |item: NodeMetrics| {
            if let Some(name) = item.metadata.name
                && missing.remove(&name)
            {
                sum(&mut total, &item.usage, first);
                first = false;
            }
        },
    )
    .await
    .map_err(|error| match error {
        i18n::API_ERROR => i18n::METRICS_UNAVAILABLE,
        other => other,
    })?;
    if !missing.is_empty() {
        return Err(i18n::METRICS_PARTIAL);
    }
    Ok(total)
}

pub(super) async fn load(cluster: &Cluster, updates: &Sender<Update>) {
    let mut nodes = Nodes::default();
    let mut names = BTreeSet::new();
    let result = pages(
        cluster,
        Node::url_path(&(), None),
        "LIST nodes",
        |node: Node| {
            let status = node.status.unwrap_or_default();
            if let Some(name) = node.metadata.name {
                names.insert(name);
            }
            if status
                .conditions
                .iter()
                .flatten()
                .any(|c| c.type_ == "Ready" && c.status == "True")
            {
                nodes.ready += 1;
            }
            if let Some(info) = status.node_info {
                nodes.architectures.insert(info.architecture);
                nodes.runtimes.insert(info.container_runtime_version);
                nodes.kubelets.insert(info.kubelet_version);
            }
            sum(
                &mut nodes.capacity,
                &status.capacity.unwrap_or_default(),
                nodes.total == 0,
            );
            sum(
                &mut nodes.allocatable,
                &status.allocatable.unwrap_or_default(),
                nodes.total == 0,
            );
            nodes.total += 1;
        },
    )
    .await;
    let complete = !names.is_empty() && names.len() == nodes.total;
    let _ = updates.send(Update::Nodes(result.map(|_| nodes))).await;
    let usage = match result {
        Ok(()) if complete => usage(cluster, names).await,
        Ok(()) => Err(i18n::METRICS_UNAVAILABLE),
        Err(error) => Err(error),
    };
    let _ = updates.send(Update::Usage(usage)).await;
}

#[test]
fn missing_memory_does_not_hide_cpu_or_report_a_partial_sum() {
    let mut total = Resources::default();
    let full = BTreeMap::from([
        ("cpu".into(), Quantity("250m".into())),
        ("memory".into(), Quantity("128Mi".into())),
    ]);
    sum(&mut total, &full, true);
    sum(&mut total, &full, false);
    assert_eq!(total.memory, Some(268435456.));
    let cpu_only = BTreeMap::from([("cpu".into(), Quantity("500m".into()))]);
    sum(&mut total, &cpu_only, false);
    sum(&mut total, &full, false);
    assert_eq!(total.cpu, Some(1.25));
    assert_eq!(total.memory, None);
}

#[test]
fn quantities_are_in_cores_or_bytes() {
    for (raw, expected) in [
        ("250m", 0.25),
        ("1000000000n", 1.),
        ("2", 2.),
        ("3Ki", 3072.),
        ("1.5Gi", 1610612736.),
        ("2G", 2e9),
        ("1e3", 1000.),
    ] {
        assert_eq!(quantity(raw), Some(expected));
    }
    for invalid in ["", "-1", "3GB", "NaN", "1e999"] {
        assert_eq!(quantity(invalid), None);
    }
}
