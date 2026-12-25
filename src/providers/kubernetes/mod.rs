mod logs;
mod resources;
#[cfg(test)]
mod tests;
mod workloads;
mod yaml;

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use kube::{
    Client, Config,
    config::{KubeConfigOptions, Kubeconfig},
};

use crate::core::{ConnectionRequests, Provider, Result, Session};
use crate::debug;
use crate::i18n::{self, Text};

pub struct Kubernetes(Kubeconfig);
struct Cluster {
    client: Client,
    requests: ConnectionRequests,
    log_config: Arc<Config>,
}

impl Cluster {
    fn new(mut config: Config, requests: ConnectionRequests) -> Result<Self> {
        config.connect_timeout = Some(Duration::from_secs(10));
        config.read_timeout = Some(Duration::from_secs(30));
        let client = Client::try_from(config.clone()).map_err(client_error)?;
        // A healthy follow stream can stay silent indefinitely.
        config.read_timeout = None;
        Ok(Self {
            client,
            requests,
            log_config: Arc::new(config),
        })
    }
}

impl Kubernetes {
    pub fn load() -> Result<Self> {
        Kubeconfig::read().map(Self).map_err(|_| i18n::KUBECONFIG)
    }
}

#[async_trait]
impl Provider for Kubernetes {
    fn id(&self) -> &'static str {
        "kubernetes"
    }

    fn icon(&self) -> &'static [u8] {
        include_bytes!("../../../assets/icons/kubernetes.svg")
    }

    fn connections(&self) -> Vec<String> {
        self.0.contexts.iter().map(|c| c.name.clone()).collect()
    }

    async fn connect(&self, requests: ConnectionRequests) -> Result<Arc<dyn Session>> {
        let options = KubeConfigOptions {
            context: Some(requests.name.to_string()),
            ..Default::default()
        };
        let config = Config::from_custom_kubeconfig(self.0.clone(), &options)
            .await
            .map_err(|_| i18n::CONTEXT)?;
        let cluster = Cluster::new(config, requests)?;
        // A restricted account can list resources without access to /version.
        match cluster
            .requests
            .track("GET version", cluster.client.apiserver_version())
            .await
        {
            Ok(_) => {}
            Err(kube::Error::Api(status)) if status.code == 403 => {}
            Err(error) => return Err(api_error(error)),
        }
        Ok(Arc::new(cluster))
    }
}

fn valid_label(name: &str) -> bool {
    name.len() <= 63 && valid_component(name)
}

fn valid_component(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
}

fn client_error(error: kube::Error) -> Text {
    debug::log(format_args!(
        "kubernetes client setup failed cause={}",
        debug::Cause(&error)
    ));
    i18n::CLIENT
}

fn api_error(error: kube::Error) -> Text {
    match error {
        kube::Error::Api(status) if status.code == 401 => i18n::UNAUTHORIZED,
        kube::Error::Api(status) if status.code == 403 => i18n::FORBIDDEN,
        kube::Error::Api(_) => i18n::API_ERROR,
        _ => i18n::UNREACHABLE,
    }
}
