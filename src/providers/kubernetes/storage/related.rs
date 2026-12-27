use k8s_openapi::api::{
    core::v1::{PersistentVolume, PersistentVolumeClaim, Pod},
    storage::v1::{CSINode, StorageClass, VolumeAttachment},
};
use kube::Resource;

use super::{ATTACHMENTS, ATTRIBUTES, CLASSES, Cluster, DRIVERS, NODES, PODS, PV, PVC};
use crate::core::{ResourceKind, Result};
use crate::i18n;
use crate::providers::kubernetes::{overview::pages, resources::valid_object};

async fn matching<K>(
    cluster: &Cluster,
    namespace: Option<&str>,
    matches: impl Fn(&K) -> bool,
) -> Result<Vec<String>>
where
    K: Resource<DynamicType = ()> + Clone + std::fmt::Debug + serde::de::DeserializeOwned,
{
    let mut paths = Vec::new();
    pages(
        cluster,
        K::url_path(&(), namespace),
        &format!("LIST {}", K::plural(&())),
        |item: K| {
            let meta = item.meta();
            if matches(&item)
                && let Some(name) = &meta.name
                && (namespace.is_none() || namespace == meta.namespace.as_deref())
            {
                paths.push(match &meta.namespace {
                    Some(ns) => format!("{ns}/{name}"),
                    None => name.clone(),
                });
            }
        },
    )
    .await?;
    paths.sort_unstable();
    Ok(paths)
}

pub(in crate::providers::kubernetes) async fn related(
    cluster: &Cluster,
    source: ResourceKind,
    namespace: Option<&str>,
    name: &str,
    target: ResourceKind,
) -> Result<Vec<String>> {
    if !valid_object(name, namespace, source.namespaced) {
        return Err(i18n::API_ERROR);
    }
    match (source, target) {
        (PVC, PODS) => {
            matching(cluster, namespace, |pod: &Pod| {
                pod.spec
                    .as_ref()
                    .and_then(|s| s.volumes.as_ref())
                    .is_some_and(|volumes| {
                        volumes.iter().any(|v| {
                            v.persistent_volume_claim
                                .as_ref()
                                .is_some_and(|p| p.claim_name == name)
                        })
                    })
            })
            .await
        }
        (PV, ATTACHMENTS) => {
            matching(cluster, None, |a: &VolumeAttachment| {
                a.spec.source.persistent_volume_name.as_deref() == Some(name)
            })
            .await
        }
        (DRIVERS, ATTACHMENTS) => {
            matching(cluster, None, |a: &VolumeAttachment| {
                a.spec.attacher == name
            })
            .await
        }
        (DRIVERS, CLASSES) => {
            matching(cluster, None, |class: &StorageClass| {
                class.provisioner == name
            })
            .await
        }
        (DRIVERS, NODES) => {
            matching(cluster, None, |node: &CSINode| {
                node.spec.drivers.iter().any(|d| d.name == name)
            })
            .await
        }
        (CLASSES | ATTRIBUTES, PVC) => {
            matching(cluster, None, |claim: &PersistentVolumeClaim| {
                let spec = claim.spec.as_ref();
                if source == CLASSES {
                    spec.and_then(|s| s.storage_class_name.as_deref()) == Some(name)
                } else {
                    spec.and_then(|s| s.volume_attributes_class_name.as_deref()) == Some(name)
                        || claim
                            .status
                            .as_ref()
                            .and_then(|s| s.current_volume_attributes_class_name.as_deref())
                            == Some(name)
                }
            })
            .await
        }
        (CLASSES | ATTRIBUTES, PV) => {
            matching(cluster, None, |volume: &PersistentVolume| {
                volume.spec.as_ref().and_then(|s| {
                    if source == CLASSES {
                        s.storage_class_name.as_deref()
                    } else {
                        s.volume_attributes_class_name.as_deref()
                    }
                }) == Some(name)
            })
            .await
        }
        _ => Err(i18n::UNKNOWN_KIND),
    }
}
