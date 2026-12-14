//! Command-line argument and `glaykuku://` deep-link intent parsing.

/// Scheme prefix reserved for Glaykuku deep links.
pub const DEEP_LINK_SCHEME: &str = "glaykuku://";

/// Parsed `glaykuku://` deep link components.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeepLink {
    pub host: String,
    pub path: String,
    pub query: Option<String>,
}

/// Resolved launch action for either initial startup or a forwarded secondary instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchIntent {
    /// Summon the floating bar window (`--show` or no flags on secondary invocation).
    ShowBar,
    /// Open the Settings window (`--settings`).
    OpenSettings,
    /// Silent background startup without showing any UI (`--autostart`).
    SilentAutostart,
    /// Forward a parsed `glaykuku://` deep link.
    DeepLink(DeepLink),
}

/// Parses a `glaykuku://host/path?query` URI into a [`DeepLink`].
#[must_use]
pub fn parse_deep_link(raw: &str) -> Option<DeepLink> {
    let trimmed = raw.trim();
    if trimmed.len() < DEEP_LINK_SCHEME.len() {
        return None;
    }
    let (prefix, rest) = trimmed.split_at(DEEP_LINK_SCHEME.len());
    if !prefix.eq_ignore_ascii_case(DEEP_LINK_SCHEME) {
        return None;
    }

    let (before_query, query) = match rest.split_once('?') {
        Some((head, q)) if !q.is_empty() => (head, Some(q.to_owned())),
        Some((head, _)) => (head, None),
        None => (rest, None),
    };

    let (host, path) = match before_query.split_once('/') {
        Some((h, p)) => (h.trim().to_ascii_lowercase(), format!("/{p}")),
        None => (before_query.trim().to_ascii_lowercase(), String::new()),
    };

    if host.is_empty() {
        return None;
    }

    Some(DeepLink { host, path, query })
}

/// Resolves launch intent from process `argv` (including `argv[0]` executable path).
#[must_use]
pub fn parse_launch_intent(args: &[String]) -> LaunchIntent {
    for arg in args.iter().skip(1) {
        let trimmed = arg.trim();
        if let Some(link) = parse_deep_link(trimmed) {
            return LaunchIntent::DeepLink(link);
        }
        if trimmed.eq_ignore_ascii_case("--settings") {
            return LaunchIntent::OpenSettings;
        }
        if trimmed.eq_ignore_ascii_case("--autostart") {
            return LaunchIntent::SilentAutostart;
        }
        if trimmed.eq_ignore_ascii_case("--show") {
            return LaunchIntent::ShowBar;
        }
    }
    LaunchIntent::ShowBar
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|v| (*v).to_owned()).collect()
    }

    #[test]
    fn parses_cli_flags_for_show_settings_and_autostart() {
        assert_eq!(
            parse_launch_intent(&s(&["glaykuku.exe"])),
            LaunchIntent::ShowBar
        );
        assert_eq!(
            parse_launch_intent(&s(&["glaykuku.exe", "--show"])),
            LaunchIntent::ShowBar
        );
        assert_eq!(
            parse_launch_intent(&s(&["glaykuku.exe", "--settings"])),
            LaunchIntent::OpenSettings
        );
        assert_eq!(
            parse_launch_intent(&s(&["glaykuku.exe", "--autostart"])),
            LaunchIntent::SilentAutostart
        );
    }

    #[test]
    fn parses_glaykuku_deep_links_and_rejects_other_schemes() {
        assert_eq!(
            parse_launch_intent(&s(&["glaykuku.exe", "glaykuku://search/files?q=readme"])),
            LaunchIntent::DeepLink(DeepLink {
                host: "search".to_owned(),
                path: "/files".to_owned(),
                query: Some("q=readme".to_owned()),
            })
        );
        assert_eq!(
            parse_deep_link("GLAYKUKU://Settings"),
            Some(DeepLink {
                host: "settings".to_owned(),
                path: String::new(),
                query: None,
            })
        );
        assert_eq!(parse_deep_link("https://example.com"), None);
        assert_eq!(parse_deep_link("glaykuku://"), None);
    }
}
