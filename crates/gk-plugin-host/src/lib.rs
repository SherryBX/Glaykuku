//! Plugin manifest schema, permissions, and host lifecycle.

/// File extension used for packaged Glaykuku plugins.
pub const PLUGIN_PACKAGE_EXTENSION: &str = "gkplugin";

/// Returns the plugin package extension.
#[must_use]
pub fn plugin_extension() -> &'static str {
    PLUGIN_PACKAGE_EXTENSION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_plugin_extension() {
        assert_eq!(plugin_extension(), "gkplugin");
    }
}
