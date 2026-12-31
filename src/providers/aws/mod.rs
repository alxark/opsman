mod log;
mod resources;
mod sdk;
#[cfg(test)]
mod tests;

use crate::{
    core::{ConnectionRequests, Provider, Result, Session},
    i18n,
};
use async_trait::async_trait;
use std::{collections::HashMap, sync::Arc};

pub struct Aws(HashMap<String, (String, String)>);

impl Aws {
    pub async fn load() -> Result<Self> {
        Ok(Self(
            sdk::profiles()
                .await?
                .into_iter()
                .map(|(name, region)| (format!("{name} ({region})"), (name, region)))
                .collect(),
        ))
    }
}

#[async_trait]
impl Provider for Aws {
    fn id(&self) -> &'static str {
        "aws"
    }
    fn icon(&self) -> &'static [u8] {
        include_bytes!("../../../assets/icons/aws.svg")
    }
    fn connections(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }
    fn profile_name<'a>(&'a self, connection: &'a str) -> &'a str {
        self.0.get(connection).map_or(connection, |(name, _)| name)
    }
    async fn connect(&self, requests: ConnectionRequests) -> Result<Arc<dyn Session>> {
        let (name, region) = self.0.get(requests.name.as_ref()).ok_or(i18n::AWS_CONFIG)?;
        Ok(Arc::new(sdk::Ec2::connect(name, region, requests).await))
    }
}

#[derive(Default)]
struct InstanceInfo {
    name: Option<String>,
    id: Option<String>,
    state: Option<String>,
    instance_type: Option<String>,
    private_ip: Option<String>,
    public_ip: Option<String>,
}
