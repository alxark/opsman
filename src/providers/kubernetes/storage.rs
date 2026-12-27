use std::collections::BTreeMap;

use k8s_openapi::{
    api::{
        core::v1::{PersistentVolume, PersistentVolumeClaim},
        storage::v1::{StorageClass, VolumeAttributesClass},
    },
    apimachinery::pkg::api::resource::Quantity,
};
use kube::api::ObjectMeta;

use super::{
    Cluster,
    resources::{CREATED, NAME, NAMESPACE, table, timestamp, value},
};
use crate::core::{
    Cell, FilterKind, ListOptions, ResourceFolder, ResourceKind, ResourceRow, ResourceTable, Result,
};
use crate::i18n::{self, Text};

pub(super) const PVC: ResourceKind = ResourceKind {
    id: "persistentvolumeclaims",
    label: i18n::PVC,
    namespaced: true,
};
pub(super) const PV: ResourceKind = ResourceKind {
    id: "persistentvolumes",
    label: i18n::PV,
    namespaced: false,
};
pub(super) const CLASSES: ResourceKind = ResourceKind {
    id: "storageclasses",
    label: i18n::STORAGE_CLASSES,
    namespaced: false,
};
pub(super) const ATTRIBUTES: ResourceKind = ResourceKind {
    id: "volumeattributesclasses",
    label: i18n::ATTRIBUTES_CLASSES,
    namespaced: false,
};
pub(super) const STORAGE: ResourceFolder = ResourceFolder {
    id: "storage",
    label: i18n::STORAGE,
    kinds: &[PVC, PV, CLASSES],
};
pub(super) const WITH_ATTRIBUTES: ResourceFolder = ResourceFolder {
    kinds: &[PVC, PV, CLASSES, ATTRIBUTES],
    ..STORAGE
};

pub(super) async fn has_attributes_classes(cluster: &Cluster) -> bool {
    cluster
        .requests
        .track(
            "GET storage.k8s.io/v1",
            cluster.client.list_api_group_resources("storage.k8s.io/v1"),
        )
        .await
        .is_ok_and(|group| group.resources.iter().any(|r| r.name == ATTRIBUTES.id))
}

const CAPACITY: (Text, FilterKind) = (i18n::CAPACITY, FilterKind::Regex);
const ACCESS: (Text, FilterKind) = (i18n::ACCESS_MODES, FilterKind::Regex);
const CLASS: (Text, FilterKind) = (i18n::STORAGE_CLASS, FilterKind::Regex);
const RECLAIM: (Text, FilterKind) = (i18n::RECLAIM_POLICY, FilterKind::Regex);
const YES_NO: FilterKind = FilterKind::Multi(&[i18n::YES, i18n::NO]);

pub(super) async fn list(
    cluster: &Cluster,
    kind: ResourceKind,
    options: &ListOptions,
) -> Result<ResourceTable> {
    match kind {
        PVC => {
            table(
                cluster,
                kind,
                options,
                &[
                    NAME,
                    NAMESPACE,
                    (
                        i18n::STATUS,
                        FilterKind::Multi(&[
                            i18n::BOUND,
                            i18n::PENDING,
                            i18n::LOST,
                            i18n::TERMINATING,
                            i18n::UNKNOWN,
                        ]),
                    ),
                    (i18n::REQUESTED, FilterKind::Regex),
                    CAPACITY,
                    CLASS,
                    ACCESS,
                    (i18n::VOLUME, FilterKind::Regex),
                    CREATED,
                ],
                claim,
            )
            .await
        }
        PV => {
            table(
                cluster,
                kind,
                options,
                &[
                    NAME,
                    (
                        i18n::STATUS,
                        FilterKind::Multi(&[
                            i18n::BOUND,
                            i18n::AVAILABLE,
                            i18n::PENDING,
                            i18n::RELEASED,
                            i18n::FAILED,
                            i18n::TERMINATING,
                            i18n::UNKNOWN,
                        ]),
                    ),
                    CAPACITY,
                    ACCESS,
                    RECLAIM,
                    CLASS,
                    (i18n::CLAIM, FilterKind::Regex),
                    CREATED,
                ],
                volume,
            )
            .await
        }
        CLASSES => {
            table(
                cluster,
                kind,
                options,
                &[
                    NAME,
                    (i18n::PROVISIONER, FilterKind::Regex),
                    (i18n::DEFAULT_CLASS, YES_NO),
                    RECLAIM,
                    (i18n::BINDING_MODE, FilterKind::Regex),
                    (i18n::EXPANSION, YES_NO),
                    CREATED,
                ],
                class,
            )
            .await
        }
        ATTRIBUTES => {
            table(
                cluster,
                kind,
                options,
                &[
                    NAME,
                    (i18n::CSI_DRIVER, FilterKind::Regex),
                    (i18n::PARAMETERS, FilterKind::Regex),
                    CREATED,
                ],
                attributes,
            )
            .await
        }
        _ => Err(i18n::UNKNOWN_KIND),
    }
}

pub(super) fn phase(name: &str) -> Text {
    match name {
        "Bound" => i18n::BOUND,
        "Pending" => i18n::PENDING,
        "Available" => i18n::AVAILABLE,
        "Released" => i18n::RELEASED,
        "Failed" => i18n::FAILED,
        "Lost" => i18n::LOST,
        "Terminating" => i18n::TERMINATING,
        _ => i18n::UNKNOWN,
    }
}

fn status(meta: &ObjectMeta, name: Option<String>) -> Cell {
    Cell::Label(if meta.deletion_timestamp.is_some() {
        i18n::TERMINATING
    } else {
        phase(name.as_deref().unwrap_or_default())
    })
}

fn text(s: Option<String>) -> Cell {
    value(s.unwrap_or_default())
}

fn capacity(map: Option<BTreeMap<String, Quantity>>) -> Cell {
    text(map.and_then(|mut m| m.remove("storage")).map(|q| q.0))
}

fn modes(modes: Option<Vec<String>>) -> Cell {
    let modes = modes.unwrap_or_default();
    value(
        modes
            .iter()
            .map(|mode| match mode.as_str() {
                "ReadWriteOnce" => "RWO",
                "ReadWriteMany" => "RWX",
                "ReadOnlyMany" => "ROX",
                "ReadWriteOncePod" => "RWOP",
                other => other,
            })
            .collect::<Vec<_>>()
            .join(", "),
    )
}

fn pairs(map: BTreeMap<String, String>) -> Cell {
    value(
        map.into_iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}

fn row(
    meta: ObjectMeta,
    fields: impl IntoIterator<Item = Cell>,
    mut details: Vec<(Text, Cell)>,
) -> ResourceRow {
    let mut cells = vec![text(meta.name)];
    cells.extend(fields);
    cells.push(timestamp(meta.creation_timestamp));
    if let Some(labels) = meta.labels {
        details.push((i18n::LABELS, pairs(labels)));
    }
    if let Some(mut annotations) = meta.annotations {
        annotations.remove("kubectl.kubernetes.io/last-applied-configuration");
        if !annotations.is_empty() {
            details.push((i18n::ANNOTATIONS, pairs(annotations)));
        }
    }
    if let Some(finalizers) = meta.finalizers {
        details.push((i18n::FINALIZERS, value(finalizers.join(", "))));
    }
    ResourceRow {
        cells,
        details,
        actions: Vec::new(),
        state: None,
    }
}

fn claim(item: PersistentVolumeClaim) -> ResourceRow {
    let spec = item.spec.unwrap_or_default();
    let state = item.status.unwrap_or_default();
    let mut meta = item.metadata;
    let fields = [
        text(meta.namespace.take()),
        status(&meta, state.phase),
        capacity(spec.resources.and_then(|r| r.requests)),
        capacity(state.capacity),
        match spec.storage_class_name {
            Some(name) if name.is_empty() => value("\"\"".into()),
            name => text(name),
        },
        modes(spec.access_modes),
        text(spec.volume_name),
    ];
    let mut details = vec![
        (i18n::VOLUME_MODE, text(spec.volume_mode)),
        (i18n::ALLOCATED, capacity(state.allocated_resources)),
        (
            i18n::RESIZE_STATUS,
            text(
                state
                    .allocated_resource_statuses
                    .and_then(|mut m| m.remove("storage")),
            ),
        ),
        (
            i18n::ATTRIBUTES_CLASS,
            text(spec.volume_attributes_class_name),
        ),
        (
            i18n::CURRENT_ATTRIBUTES,
            text(state.current_volume_attributes_class_name),
        ),
    ];
    if let Some(change) = state.modify_volume_status {
        details.push((i18n::MODIFY_STATUS, value(change.status)));
    }
    if let Some(source) = spec.data_source_ref {
        let ns = source
            .namespace
            .map(|ns| format!("{ns}/"))
            .unwrap_or_default();
        details.push((
            i18n::DATA_SOURCE,
            value(format!("{}/{ns}{}", source.kind, source.name)),
        ));
    } else if let Some(source) = spec.data_source {
        details.push((
            i18n::DATA_SOURCE,
            value(format!("{}/{}", source.kind, source.name)),
        ));
    }
    for condition in state.conditions.unwrap_or_default() {
        details.push((
            i18n::CONDITION,
            value(format!(
                "{}: {} {} {}",
                condition.type_,
                condition.status,
                condition.reason.unwrap_or_default(),
                condition.message.unwrap_or_default()
            )),
        ));
    }
    row(meta, fields, details)
}

fn volume(item: PersistentVolume) -> ResourceRow {
    let spec = item.spec.unwrap_or_default();
    let state = item.status.unwrap_or_default();
    let fields = [
        status(&item.metadata, state.phase),
        capacity(spec.capacity),
        modes(spec.access_modes),
        text(spec.persistent_volume_reclaim_policy),
        text(spec.storage_class_name),
        text(
            spec.claim_ref
                .and_then(|r| Some(format!("{}/{}", r.namespace?, r.name?))),
        ),
    ];
    let mut details = vec![
        (i18n::VOLUME_MODE, text(spec.volume_mode)),
        (
            i18n::ATTRIBUTES_CLASS,
            text(spec.volume_attributes_class_name),
        ),
        (
            i18n::MOUNT_OPTIONS,
            value(spec.mount_options.unwrap_or_default().join(", ")),
        ),
        (i18n::REASON, text(state.reason)),
        (i18n::MESSAGE, text(state.message)),
    ];
    if let Some(csi) = spec.csi {
        details.extend([
            (i18n::CSI_DRIVER, value(csi.driver)),
            (i18n::VOLUME_HANDLE, value(csi.volume_handle)),
            (i18n::FS_TYPE, text(csi.fs_type)),
        ]);
    } else if let Some(nfs) = spec.nfs {
        details.push((
            i18n::DATA_SOURCE,
            value(format!("{}:{}", nfs.server, nfs.path)),
        ));
    } else if let Some(local) = spec.local {
        details.push((i18n::DATA_SOURCE, value(local.path)));
    } else if let Some(host) = spec.host_path {
        details.push((i18n::DATA_SOURCE, value(host.path)));
    }
    if let Some(affinity) = spec.node_affinity.and_then(|a| a.required) {
        for term in affinity.node_selector_terms {
            let rules = term
                .match_expressions
                .into_iter()
                .flatten()
                .chain(term.match_fields.into_iter().flatten());
            details.push((
                i18n::NODE_AFFINITY,
                value(
                    rules
                        .map(|r| {
                            format!(
                                "{} {} {}",
                                r.key,
                                r.operator,
                                r.values.unwrap_or_default().join(", ")
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                ),
            ));
        }
    }
    row(item.metadata, fields, details)
}

pub(super) fn is_default(meta: &ObjectMeta) -> bool {
    meta.annotations.as_ref().is_some_and(|annotations| {
        [
            "storageclass.kubernetes.io/is-default-class",
            "storageclass.beta.kubernetes.io/is-default-class",
        ]
        .iter()
        .any(|key| annotations.get(*key).is_some_and(|s| s == "true"))
    })
}

fn class(item: StorageClass) -> ResourceRow {
    let yes_no = |flag| Cell::Label(if flag { i18n::YES } else { i18n::NO });
    let fields = [
        value(item.provisioner),
        yes_no(is_default(&item.metadata)),
        value(item.reclaim_policy.unwrap_or_else(|| "Delete".into())),
        value(
            item.volume_binding_mode
                .unwrap_or_else(|| "Immediate".into()),
        ),
        yes_no(item.allow_volume_expansion.unwrap_or_default()),
    ];
    let mut details = vec![
        (i18n::PARAMETERS, pairs(item.parameters.unwrap_or_default())),
        (
            i18n::MOUNT_OPTIONS,
            value(item.mount_options.unwrap_or_default().join(", ")),
        ),
    ];
    for term in item.allowed_topologies.unwrap_or_default() {
        let rules = term.match_label_expressions.unwrap_or_default();
        details.push((
            i18n::ALLOWED_TOPOLOGIES,
            value(
                rules
                    .into_iter()
                    .map(|r| format!("{}: {}", r.key, r.values.join(", ")))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
        ));
    }
    row(item.metadata, fields, details)
}

fn attributes(item: VolumeAttributesClass) -> ResourceRow {
    row(
        item.metadata,
        [
            value(item.driver_name),
            pairs(item.parameters.unwrap_or_default()),
        ],
        Vec::new(),
    )
}
