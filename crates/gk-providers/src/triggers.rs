//! Canonical trigger prefix definitions, user override application, and conflict validation.

use std::collections::HashMap;

use gk_core::provider::Trigger;

use crate::registry::{ProviderRegistry, TriggerConflict};

/// Default trigger specification pairing a provider ID with its default [`Trigger`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultTriggerSpec {
    pub provider_id: &'static str,
    pub prefix: &'static str,
    /// i18n key resolved by the frontend when the input equals `prefix` alone.
    pub hint_key: &'static str,
    pub prefix_only: bool,
}

/// Built-in Glaykuku trigger prefix table (`docs/02-architecture.md` §5 & M03-09).
pub const DEFAULT_TRIGGERS: &[DefaultTriggerSpec] = &[
    DefaultTriggerSpec {
        provider_id: "calc",
        prefix: "=",
        hint_key: "bar.hint.calc",
        prefix_only: false,
    },
    DefaultTriggerSpec {
        provider_id: "commands",
        prefix: ">",
        hint_key: "bar.hint.commands",
        prefix_only: false,
    },
    DefaultTriggerSpec {
        provider_id: "files",
        prefix: "f ",
        hint_key: "bar.hint.files",
        prefix_only: true,
    },
    DefaultTriggerSpec {
        provider_id: "clipboard",
        prefix: "cb ",
        hint_key: "bar.hint.clipboard",
        prefix_only: true,
    },
    DefaultTriggerSpec {
        provider_id: "ai",
        prefix: "? ",
        hint_key: "bar.hint.ai",
        prefix_only: true,
    },
    DefaultTriggerSpec {
        provider_id: "translate",
        prefix: "t ",
        hint_key: "bar.hint.translate",
        prefix_only: true,
    },
];

/// Looks up the default [`Trigger`] for `provider_id`.
#[must_use]
pub fn default_trigger_for(provider_id: &str) -> Option<Trigger> {
    DEFAULT_TRIGGERS
        .iter()
        .find(|spec| spec.provider_id == provider_id)
        .map(|spec| Trigger::new(spec.prefix, spec.hint_key, spec.prefix_only))
}

/// Applies user-configured trigger overrides (`provider_id -> new_prefix`) to `registry` and
/// returns an error listing any resulting trigger collisions.
///
/// # Errors
/// Returns the list of [`TriggerConflict`]s if any two enabled providers collide after applying
/// `overrides`.
pub fn apply_trigger_overrides(
    registry: &ProviderRegistry,
    overrides: &HashMap<String, String>,
) -> Result<(), Vec<TriggerConflict>> {
    for (provider_id, custom_prefix) in overrides {
        let trimmed_check = custom_prefix.trim();
        if trimmed_check.is_empty() {
            continue;
        }
        let base = default_trigger_for(provider_id);
        let hint = base
            .as_ref()
            .map_or_else(|| format!("bar.hint.{provider_id}"), |t| t.hint.clone());
        let prefix_only = base.as_ref().is_some_and(|t| t.prefix_only);
        let _ = registry.set_custom_triggers(
            provider_id,
            vec![Trigger::new(custom_prefix.clone(), hint, prefix_only)],
        );
    }

    let conflicts = registry.detect_trigger_conflicts();
    if conflicts.is_empty() {
        Ok(())
    } else {
        Err(conflicts)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::mock::{register_default_mock_providers, MockLatencyController};
    use gk_core::frecency::FrecencyCache;

    #[test]
    fn default_triggers_route_all_six_prefixes_and_exclude_prefix_only_from_global() {
        let registry = ProviderRegistry::new();
        let frecency = Arc::new(FrecencyCache::new());
        let latencies = Arc::new(MockLatencyController::new());
        register_default_mock_providers(&registry, frecency, latencies, 64);

        assert!(registry.detect_trigger_conflicts().is_empty());

        for spec in DEFAULT_TRIGGERS {
            let exact = registry.route_query(spec.prefix, 1, None);
            assert_eq!(exact.providers.len(), 1, "prefix '{}' failed", spec.prefix);
            assert_eq!(exact.providers[0].id(), spec.provider_id);
            assert_eq!(exact.trigger_hint.as_deref(), Some(spec.hint_key));

            let with_body = registry.route_query(&format!("{}hello", spec.prefix), 2, None);
            assert_eq!(with_body.providers[0].id(), spec.provider_id);
            assert_eq!(with_body.query.text, "hello");
            assert!(with_body.trigger_hint.is_none());
        }

        // Global query excludes prefix-only providers (files, clipboard, ai, translate)
        let global = registry.route_query("vscode", 3, None);
        let global_ids: Vec<&str> = global.providers.iter().map(|p| p.id()).collect();
        assert!(global_ids.contains(&"mock"));
        assert!(!global_ids.contains(&"files"));
        assert!(!global_ids.contains(&"clipboard"));
        assert!(!global_ids.contains(&"ai"));
        assert!(!global_ids.contains(&"translate"));
    }

    #[test]
    fn custom_trigger_overrides_apply_and_detect_conflicts() {
        let registry = ProviderRegistry::new();
        let frecency = Arc::new(FrecencyCache::new());
        let latencies = Arc::new(MockLatencyController::new());
        register_default_mock_providers(&registry, frecency, latencies, 32);

        let mut custom = HashMap::new();
        custom.insert("translate".to_owned(), "tr ".to_owned());
        assert!(apply_trigger_overrides(&registry, &custom).is_ok());

        let routed = registry.route_query("tr hello", 1, None);
        assert_eq!(routed.providers[0].id(), "translate");
        assert_eq!(routed.query.text, "hello");

        // Conflicting override (`translate` hijacking `=`) must be detected
        let mut conflicting = HashMap::new();
        conflicting.insert("translate".to_owned(), "=".to_owned());
        let conflicts = apply_trigger_overrides(&registry, &conflicting)
            .expect_err("expected trigger conflict");
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].prefix, "=");
    }
}
