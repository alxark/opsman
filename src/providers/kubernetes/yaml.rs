use std::sync::Arc;

use async_trait::async_trait;
use k8s_openapi::serde_json::Value;
use kube::{Client, Resource, core::Request};

use super::{Cluster, api_error, valid_component, valid_label};
use crate::core::{ConnectionRequests, ResourceAction, ResourceRow, Result, YamlSource};
use crate::i18n;

struct Manifest {
    client: Client,
    requests: ConnectionRequests,
    request: Request,
    name: String,
    operation: String,
}

#[async_trait]
impl YamlSource for Manifest {
    async fn load(&self) -> Result<String> {
        let get = self
            .request
            .get(&self.name, &Default::default())
            .map_err(|_| i18n::API_ERROR)?;
        // Keep fields added by newer API servers, including unknown metadata.
        let object: Value = self
            .requests
            .track(&self.operation, self.client.request(get))
            .await
            .map_err(|error| match error {
                kube::Error::Api(status) if status.code == 404 => i18n::RESOURCE_GONE,
                other => api_error(other),
            })?;
        serde_saphyr::to_string(&object).map_err(|_| i18n::YAML_FAILED)
    }
}

pub(super) fn row<K: Resource<DynamicType = ()>>(
    cluster: &Cluster,
    item: K,
    namespaced: bool,
    build: impl FnOnce(K) -> ResourceRow,
) -> ResourceRow {
    let meta = item.meta();
    let name = meta.name.as_deref().unwrap_or_default();
    let namespace = meta.namespace.as_deref();
    let action = action::<K>(cluster, name, namespace, namespaced);
    let mut row = build(item);
    row.actions.extend(action);
    row
}

pub(super) fn action<K: Resource<DynamicType = ()>>(
    cluster: &Cluster,
    name: &str,
    namespace: Option<&str>,
    namespaced: bool,
) -> Option<ResourceAction> {
    if name.len() > 253
        || !name.split('.').all(valid_component)
        || namespace.is_some() != namespaced
        || !namespace.is_none_or(valid_label)
    {
        return None;
    }
    let kind = K::kind(&());
    let title = match namespace {
        Some(ns) => format!("{kind}/{ns}/{name}"),
        None => format!("{kind}/{name}"),
    };
    let source = Arc::new(Manifest {
        client: cluster.client.clone(),
        requests: cluster.requests.clone(),
        request: Request::new(K::url_path(&(), namespace)),
        name: name.to_owned(),
        operation: format!("GET {}", K::plural(&())),
    });
    Some(ResourceAction::Yaml { title, source })
}
