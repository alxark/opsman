mod resources;
#[cfg(test)]
mod tests;

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use kube::{
    Client, Config,
    config::{KubeConfigOptions, Kubeconfig},
};

use crate::core::{Provider, Result, Session};
use crate::i18n::{self, Text};

pub struct Kubernetes(Kubeconfig);
struct Cluster(Client);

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

    async fn connect(&self, name: &str) -> Result<Arc<dyn Session>> {
        let options = KubeConfigOptions {
            context: Some(name.to_owned()),
            ..Default::default()
        };
        let mut config = Config::from_custom_kubeconfig(self.0.clone(), &options)
            .await
            .map_err(|_| i18n::CONTEXT)?;
        config.connect_timeout = Some(Duration::from_secs(10));
        config.read_timeout = Some(Duration::from_secs(30));
        let client = Client::try_from(config).map_err(|_| i18n::CLIENT)?;
        // A restricted account can list resources without access to /version.
        match client.apiserver_version().await {
            Ok(_) => {}
            Err(kube::Error::Api(status)) if status.code == 403 => {}
            Err(error) => return Err(api_error(error)),
        }
        Ok(Arc::new(Cluster(client)))
    }
}

fn api_error(error: kube::Error) -> Text {
    match error {
        kube::Error::Api(status) if status.code == 401 => i18n::UNAUTHORIZED,
        kube::Error::Api(status) if status.code == 403 => i18n::FORBIDDEN,
        kube::Error::Api(_) => i18n::API_ERROR,
        _ => i18n::UNREACHABLE,
    }
}
