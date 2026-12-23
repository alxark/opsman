mod kubernetes;

use crate::core::Registry;

pub fn discover() -> Registry {
    let mut registry = Registry::default();
    registry.register(kubernetes::Kubernetes::load());
    registry
}
