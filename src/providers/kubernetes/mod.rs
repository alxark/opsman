mod helm;
mod logs;
mod overview;
mod resources;
mod storage;
#[cfg(test)]
mod tests;
mod workloads;
mod yaml;

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use http_body::Body as _;
use http_body_util::BodyExt;
use kube::{
    Client, Config,
    client::{Body, ClientBuilder, DynBody},
    config::{KubeConfigOptions, Kubeconfig},
};

use crate::core::{ConnectionRequests, Provider, Result, Session};
use crate::debug;
use crate::i18n::{self, Text};

pub struct Kubernetes(Kubeconfig);
struct Cluster {
    version: Option<String>,
    volume_attributes_classes: bool,
    client: Client,
    requests: ConnectionRequests,
    log_config: Arc<Config>,
}

impl Cluster {
    fn new(mut config: Config, requests: ConnectionRequests) -> Result<Self> {
        config.connect_timeout = Some(Duration::from_secs(10));
        config.read_timeout = Some(Duration::from_secs(30));
        let client = metered_client(config.clone(), &requests)?;
        // A healthy follow stream can stay silent indefinitely.
        config.read_timeout = None;
        config.disable_compression = true;
        Ok(Self {
            version: None,
            volume_attributes_classes: false,
            client,
            requests,
            log_config: Arc::new(config),
        })
    }
}

fn metered_client(config: Config, requests: &ConnectionRequests) -> Result<Client> {
    let outgoing = requests.clone();
    let incoming = requests.clone();
    let meter = tower::ServiceBuilder::new()
        .map_request(move |request: http::Request<Body>| {
            // kube builds outgoing bodies from a single byte buffer with an exact size.
            if let Some(size) = request.body().size_hint().exact() {
                outgoing.sent(size);
            }
            request
        })
        .map_response(move |response: http::Response<Box<DynBody>>| {
            let incoming = incoming.clone();
            response.map(|body| {
                body.map_frame(move |frame| {
                    if let Some(data) = frame.data_ref() {
                        incoming.received(data.len() as u64);
                    }
                    frame
                })
            })
        });
    let compress = !config.disable_compression;
    let builder = ClientBuilder::try_from(config)
        .map_err(client_error)?
        .with_layer(&meter);
    // Decode outside the meter so it sees compressed DATA frames, not expanded JSON.
    if compress {
        let gzip = tower_http::decompression::DecompressionLayer::new()
            .no_br()
            .no_deflate()
            .no_zstd();
        Ok(builder.with_layer(&gzip).build())
    } else {
        Ok(builder.build())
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

    fn is_cluster(&self) -> bool {
        true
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
        let mut cluster = Cluster::new(config, requests)?;
        // A restricted account can list resources without access to /version.
        match cluster
            .requests
            .track("GET version", cluster.client.apiserver_version())
            .await
        {
            Ok(info) => cluster.version = Some(info.git_version),
            Err(kube::Error::Api(status)) if status.code == 403 => {}
            Err(error) => return Err(api_error(error)),
        }
        cluster.volume_attributes_classes = storage::has_attributes_classes(&cluster).await;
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
