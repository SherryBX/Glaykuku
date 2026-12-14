//! Search provider traits, registry, trigger routing, and built-in/mock providers.

pub mod calculator;
pub mod local_windows;
pub mod mock;
pub mod registry;
pub mod triggers;

/// Returns the default provider namespace prefix.
#[must_use]
pub fn provider_namespace() -> &'static str {
    "gk"
}

/// Returns the core crate version linked into providers.
#[must_use]
pub fn linked_core_version() -> &'static str {
    tracing::trace!(target: "gk_providers", "resolving linked core version");
    gk_core::core_version()
}

/// Async readiness probe verifying the provider runtime can execute on Tokio.
pub async fn provider_runtime_ready() -> bool {
    tokio::task::yield_now().await;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn links_gk_core_and_async_runtime() {
        assert_eq!(provider_namespace(), "gk");
        assert_eq!(linked_core_version(), gk_core::core_version());
        assert!(provider_runtime_ready().await);
    }
}
