use std::sync::Arc;

use super::{Provider, Result};
use crate::i18n::Text;

pub struct Connection {
    pub provider: Arc<dyn Provider>,
    pub name: String,
}

#[derive(Default)]
pub struct Registry {
    pub connections: Vec<Connection>,
    pub errors: Vec<Text>,
}

impl Registry {
    pub fn register(&mut self, provider: Result<impl Provider + 'static>) {
        let provider = match provider {
            Ok(provider) => Arc::new(provider),
            Err(error) => {
                self.errors.push(error);
                return;
            }
        };
        let mut names = provider.connections();
        names.sort();
        names.dedup();
        self.connections
            .extend(names.into_iter().map(|name| Connection {
                provider: provider.clone(),
                name,
            }));
    }
}
