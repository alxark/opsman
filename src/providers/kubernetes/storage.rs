mod related;
pub(super) use related::related;

use std::collections::BTreeMap;

use k8s_openapi::{
    api::{
        core::v1::{PersistentVolume, PersistentVolumeClaim},
        storage::v1::{
            CSIDriver, StorageClass, VolumeAttachment, VolumeAttributesClass, VolumeError,
        },
    },
    apimachinery::pkg::api::resource::Quantity,
};
use kube::api::ObjectMeta;

use super::{
    Cluster,
    resources::{CREATED, NAME, NAMESPACE, NODES, link, table, timestamp, value},
    workloads::PODS,
};
use crate::core::{
    Cell, FilterKind, Inspection, ListOptions, ResourceAction, ResourceFolder, ResourceKind,
    ResourceRow, ResourceTable, Result,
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
pub(super) const ATTACHMENTS: ResourceKind = ResourceKind {
    id: "volumeattachments",
    label: i18n::ATTACHMENTS,
    namespaced: false,
};
pub(super) const DRIVERS: ResourceKind = ResourceKind {
    id: "csidrivers",
    label: i18n::CSI_DRIVERS,
    namespaced: false,
};
pub(super) const STORAGE: ResourceFolder = ResourceFolder {
    id: "storage",
    overview: Some(crate::core::overview::Overview::Storage),
    label: i18n::STORAGE,
    kinds: &[PVC, PV, CLASSES, ATTACHMENTS, DRIVERS],
};
pub(super) const WITH_ATTRIBUTES: ResourceFolder = ResourceFolder {
    kinds: &[PVC, PV, CLASSES, ATTRIBUTES, ATTACHMENTS, DRIVERS],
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
        ATTACHMENTS => {
            table(
                cluster,
                kind,
                options,
                &[
                    NAME,
                    (i18n::VOLUME, FilterKind::Regex),
                    (i18n::NODE, FilterKind::Regex),
                    (i18n::ATTACHER, FilterKind::Regex),
                    (i18n::ATTACHED, YES_NO),
                    (i18n::ATTACH_ERROR, FilterKind::Regex),
                    (i18n::DETACH_ERROR, FilterKind::Regex),
                    CREATED,
                ],
                attachment,
            )
            .await
        }
        DRIVERS => {
            table(
                cluster,
                kind,
                options,
                &[
                    NAME,
                    (i18n::ATTACH_REQUIRED, YES_NO),
                    (i18n::POD_INFO, YES_NO),
                    (i18n::STORAGE_CAPACITY, YES_NO),
                    (i18n::LIFECYCLE_MODES, FilterKind::Regex),
                    CREATED,
                ],
                driver,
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

pub(super) fn status(meta: &ObjectMeta, name: Option<String>) -> Text {
    if meta.deletion_timestamp.is_some() {
        i18n::TERMINATING
    } else {
        phase(name.as_deref().unwrap_or_default())
    }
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
    kind: ResourceKind,
    meta: ObjectMeta,
    fields: impl IntoIterator<Item = Cell>,
    mut details: Vec<(Text, Cell)>,
) -> ResourceRow {
    let mut actions = Vec::new();
    if let Some(uid) = meta.uid {
        actions.push(ResourceAction::Inspect(Inspection::Events {
            namespace: meta.namespace.clone(),
            uid,
        }));
    }
    let targets: &[ResourceKind] = match kind {
        PVC => &[PODS],
        PV => &[ATTACHMENTS],
        CLASSES | ATTRIBUTES => &[PVC, PV],
        DRIVERS => &[CLASSES, NODES, ATTACHMENTS],
        _ => &[],
    };
    if let Some(name) = &meta.name {
        for &target in targets {
            actions.push(ResourceAction::Inspect(Inspection::Related {
                source: kind,
                namespace: meta.namespace.clone(),
                name: name.clone(),
                target,
            }));
        }
    }
    let mut cells = vec![text(meta.name)];
    if kind.namespaced {
        cells.push(text(meta.namespace));
    }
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
        actions,
        state: None,
    }
}

pub(super) fn claim_class(name: Option<String>) -> String {
    match name {
        Some(s) if s.is_empty() => "\"\"".to_owned(),
        name => name.unwrap_or_else(|| "—".to_owned()),
    }
}

fn claim(item: PersistentVolumeClaim) -> ResourceRow {
    let spec = item.spec.unwrap_or_default();
    let state = item.status.unwrap_or_default();
    let meta = item.metadata;
    let fields = [
        Cell::Label(status(&meta, state.phase)),
        capacity(spec.resources.and_then(|r| r.requests)),
        capacity(state.capacity),
        link(CLASSES, Some(claim_class(spec.storage_class_name))),
        modes(spec.access_modes),
        link(PV, spec.volume_name),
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
            link(ATTRIBUTES, spec.volume_attributes_class_name),
        ),
        (
            i18n::CURRENT_ATTRIBUTES,
            link(ATTRIBUTES, state.current_volume_attributes_class_name),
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
    row(PVC, meta, fields, details)
}

fn volume(item: PersistentVolume) -> ResourceRow {
    let spec = item.spec.unwrap_or_default();
    let state = item.status.unwrap_or_default();
    let fields = [
        Cell::Label(status(&item.metadata, state.phase)),
        capacity(spec.capacity),
        modes(spec.access_modes),
        text(spec.persistent_volume_reclaim_policy),
        link(CLASSES, spec.storage_class_name),
        link(
            PVC,
            spec.claim_ref
                .and_then(|r| Some(format!("{}/{}", r.namespace?, r.name?))),
        ),
    ];
    let mut details = vec![
        (i18n::VOLUME_MODE, text(spec.volume_mode)),
        (
            i18n::ATTRIBUTES_CLASS,
            link(ATTRIBUTES, spec.volume_attributes_class_name),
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
            (i18n::CSI_DRIVER, link(DRIVERS, Some(csi.driver))),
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
    row(PV, item.metadata, fields, details)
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

fn yes_no(flag: bool) -> Cell {
    Cell::Label(if flag { i18n::YES } else { i18n::NO })
}

fn class(item: StorageClass) -> ResourceRow {
    let fields = [
        link(DRIVERS, Some(item.provisioner)),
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
    row(CLASSES, item.metadata, fields, details)
}

fn attributes(item: VolumeAttributesClass) -> ResourceRow {
    row(
        ATTRIBUTES,
        item.metadata,
        [
            link(DRIVERS, Some(item.driver_name)),
            pairs(item.parameters.unwrap_or_default()),
        ],
        Vec::new(),
    )
}

pub(super) fn attachment_state(item: &VolumeAttachment) -> Text {
    match &item.status {
        Some(s) if s.attach_error.is_some() || s.detach_error.is_some() => i18n::FAILED,
        _ if item.metadata.deletion_timestamp.is_some() => i18n::TERMINATING,
        Some(s) if s.attached => i18n::ATTACHED,
        _ => i18n::PENDING,
    }
}

fn attachment(item: VolumeAttachment) -> ResourceRow {
    let status = item.status.unwrap_or_default();
    let mut details = vec![(
        i18n::ATTACH_METADATA,
        pairs(status.attachment_metadata.unwrap_or_default()),
    )];
    let mut error = |e: Option<VolumeError>, label| {
        let Some(e) = e else { return text(None) };
        details.push((label, timestamp(e.time)));
        let message = e.message.unwrap_or_default();
        value(match e.error_code {
            Some(code) => format!("[{code}] {message}"),
            None => message,
        })
    };
    let fields = [
        link(PV, item.spec.source.persistent_volume_name),
        link(NODES, Some(item.spec.node_name)),
        link(DRIVERS, Some(item.spec.attacher)),
        yes_no(status.attached),
        error(status.attach_error, i18n::ATTACH_TIME),
        error(status.detach_error, i18n::DETACH_TIME),
    ];
    row(ATTACHMENTS, item.metadata, fields, details)
}

fn driver(item: CSIDriver) -> ResourceRow {
    let spec = item.spec;
    let modes = spec
        .volume_lifecycle_modes
        .filter(|m| !m.is_empty())
        .map_or_else(|| "Persistent".to_owned(), |m| m.join(", "));
    let tokens = spec
        .token_requests
        .unwrap_or_default()
        .into_iter()
        .map(|r| match r.expiration_seconds {
            Some(seconds) => format!("{} ({seconds}s)", r.audience),
            None => r.audience,
        })
        .collect::<Vec<_>>()
        .join("\n");
    row(
        DRIVERS,
        item.metadata,
        [
            yes_no(spec.attach_required.unwrap_or(true)),
            yes_no(spec.pod_info_on_mount.unwrap_or_default()),
            yes_no(spec.storage_capacity.unwrap_or_default()),
            value(modes),
        ],
        vec![
            (
                i18n::FS_GROUP_POLICY,
                value(
                    spec.fs_group_policy
                        .unwrap_or_else(|| "ReadWriteOnceWithFSType".into()),
                ),
            ),
            (i18n::TOKEN_REQUESTS, value(tokens)),
            (
                i18n::REPUBLISH,
                yes_no(spec.requires_republish.unwrap_or_default()),
            ),
        ],
    )
}
