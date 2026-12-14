//! Core search, result, action, and execution domain types shared across crates and IPC.
//!
//! Aligned with `docs/02-architecture.md` §6 and ADR-0003.
//! All structs derive [`specta::Type`] so `tauri-specta` generates the single-source-of-truth
//! TypeScript bindings under `packages/ipc-types/src/bindings.ts`.

use serde::{Deserialize, Serialize};

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_false(v: &bool) -> bool {
    !*v
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}

/// Icon descriptor for a search result item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum IconRef {
    /// Local filesystem image or extracted executable/shortcut icon path.
    File { path: String },
    /// Built-in monochrome/accent SVG glyph name rendered by the frontend.
    Builtin { name: String },
    /// Remote or custom-scheme icon URL.
    Url { url: String },
}

/// Display surface hint for a result item (ADR-0003).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ResultView {
    /// Rendered inline inside the single-row command bar chip (default).
    #[default]
    Inline,
    /// Expands smoothly into a detached `680×(56+420)` panel view on execution (clipboard, AI, plugins).
    Detached,
}

impl ResultView {
    #[must_use]
    #[allow(clippy::trivially_copy_pass_by_ref)]
    pub const fn is_inline(&self) -> bool {
        matches!(self, Self::Inline)
    }
}

/// User-configured result presentation mode (ADR-0003; defaults to [`ResultDisplayMode::Inline`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ResultDisplayMode {
    #[default]
    Inline,
    Panel,
}

/// Executable action attached to a [`ResultItem`].
///
/// `ResultItem::actions[0]` is always the primary action invoked by `Enter`;
/// `actions[1]` (if present) is the secondary action invoked by `Ctrl+Enter`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub dangerous: bool,
}

impl Action {
    /// Constructs a standard non-dangerous action.
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            shortcut: None,
            dangerous: false,
        }
    }

    /// Attaches a display shortcut hint (e.g., `"Enter"`, `"Ctrl+Enter"`).
    #[must_use]
    pub fn with_shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    /// Marks the action as destructive, requiring two-step confirmation before execution.
    #[must_use]
    pub const fn dangerous(mut self) -> Self {
        self.dangerous = true;
        self
    }
}

/// Unified search candidate returned by a provider and rendered by the bar UI.
///
/// Frontend incremental updates MUST preserve user selection by tracking [`ResultItem::id`]
/// rather than positional index so late slow-provider merges never cause cursor jumps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ResultItem {
    /// Globally unique stable identifier formatted as `"{provider_id}:{stable_key}"`.
    pub id: String,
    pub provider_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<IconRef>,
    pub score: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion: Option<String>,
    pub actions: Vec<Action>,
    #[serde(default, skip_serializing_if = "ResultView::is_inline")]
    pub view: ResultView,
    /// Optional deduplication key shared across providers (e.g., canonical executable path).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dedupe_key: Option<String>,
    /// Matched Unicode character indices in `title` for UI highlight rendering.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub match_indices: Vec<u32>,
    /// Normalized provider priority `[0.0, 1.0]` used as deterministic tie-breaker.
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub provider_priority: f32,
}

impl ResultItem {
    /// Formats a canonical item identifier `"{provider_id}:{stable_key}"`.
    #[must_use]
    pub fn make_id(provider_id: &str, stable_key: &str) -> String {
        format!("{provider_id}:{stable_key}")
    }
}

/// Parsed user search query routed through `QueryEngine`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    /// Raw unmodified text from the search input.
    pub raw: String,
    /// Effective search text after stripping any matched trigger prefix.
    pub text: String,
    /// Monotonically increasing sequence number assigned by the frontend per non-IME edit.
    pub seq: u32,
    /// Matched trigger prefix if the query targeted a specific provider (e.g. `"="`, `"f "`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<String>,
    /// Optional foreground application identifier captured on bar invocation for context boost.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_app: Option<String>,
}

impl Query {
    /// Constructs a plain global query with no trigger prefix.
    #[must_use]
    pub fn new(raw: impl Into<String>, seq: u32) -> Self {
        let raw_str = raw.into();
        let text = raw_str.trim().to_owned();
        Self {
            raw: raw_str,
            text,
            seq,
            trigger: None,
            active_app: None,
        }
    }
}

/// Payload emitted whenever the query engine publishes a first-frame or incremental batch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct QueryBatch {
    pub seq: u32,
    pub items: Vec<ResultItem>,
    pub done: bool,
    /// Optional guidance copy shown when the user typed an exact trigger prefix with empty body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// Specification for opening a detached `680×(56+420)` view on execution (M03-17).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DetachedViewSpec {
    pub provider_id: String,
    pub item_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<String>,
}

/// Result returned by executing an item action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExecuteOutcome {
    /// Whether the floating bar should hide immediately after execution.
    pub hide: bool,
    /// Whether the previously focused external window should regain focus after hiding.
    pub restore_focus: bool,
    /// Optional short status feedback (or error/toast text) surfaced to the UI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// When set, instructs the bar to expand into a detached view instead of hiding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detached_view: Option<DetachedViewSpec>,
}

impl ExecuteOutcome {
    /// Standard outcome for launching an external app/file: hide bar and do not fight new window focus.
    #[must_use]
    pub const fn hide_without_restore() -> Self {
        Self {
            hide: true,
            restore_focus: false,
            message: None,
            detached_view: None,
        }
    }

    /// Standard outcome for quick utility actions (copy to clipboard, quick toggle): hide and restore focus.
    #[must_use]
    pub const fn hide_and_restore() -> Self {
        Self {
            hide: true,
            restore_focus: true,
            message: None,
            detached_view: None,
        }
    }

    /// Keeps the bar open and transitions into a detached view.
    #[must_use]
    pub const fn open_detached(spec: DetachedViewSpec) -> Self {
        Self {
            hide: false,
            restore_focus: false,
            message: None,
            detached_view: Some(spec),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_round_trip_preserves_all_fields() {
        let item = ResultItem {
            id: ResultItem::make_id("apps", "vscode"),
            provider_id: "apps".to_owned(),
            title: "Visual Studio Code".to_owned(),
            subtitle: Some("Application".to_owned()),
            icon: Some(IconRef::Builtin {
                name: "code".to_owned(),
            }),
            score: 0.94,
            completion: Some("Visual Studio Code".to_owned()),
            actions: vec![
                Action::new("open", "Open").with_shortcut("Enter"),
                Action::new("reveal", "Open file location").with_shortcut("Ctrl+Enter"),
                Action::new("uninstall", "Uninstall").dangerous(),
            ],
            view: ResultView::Inline,
            dedupe_key: Some("c:/vscode/code.exe".to_owned()),
            match_indices: vec![0, 7, 14],
            provider_priority: 0.9,
        };

        let json = serde_json::to_string(&item).expect("serialize item");
        assert!(json.contains("\"id\":\"apps:vscode\""));
        assert!(json.contains("\"kind\":\"builtin\""));
        // Default `view: Inline` omitted to keep IPC payload compact
        assert!(!json.contains("\"view\""));
        // Non-dangerous actions omit `"dangerous":false`
        assert!(json.contains("\"dangerous\":true"));

        let decoded: ResultItem = serde_json::from_str(&json).expect("deserialize item");
        assert_eq!(decoded, item);
    }

    #[test]
    fn compact_serialization_skips_absent_optional_fields() {
        let minimal = ResultItem {
            id: ResultItem::make_id("calc", "1+1"),
            provider_id: "calc".to_owned(),
            title: "2".to_owned(),
            subtitle: None,
            icon: None,
            score: 1.0,
            completion: None,
            actions: vec![Action::new("copy", "Copy")],
            view: ResultView::Inline,
            dedupe_key: None,
            match_indices: Vec::new(),
            provider_priority: 0.0,
        };
        let json = serde_json::to_string(&minimal).expect("serialize minimal");
        for omitted in [
            "subtitle",
            "icon",
            "completion",
            "view",
            "dedupeKey",
            "matchIndices",
            "providerPriority",
            "shortcut",
            "dangerous",
        ] {
            assert!(!json.contains(omitted), "expected {omitted} to be omitted");
        }
        let round_trip: ResultItem = serde_json::from_str(&json).expect("deserialize minimal");
        assert_eq!(round_trip, minimal);
    }

    #[test]
    fn query_and_execute_outcome_round_trip() {
        let query = Query::new("  vscode  ", 42);
        assert_eq!(query.text, "vscode");
        assert_eq!(query.seq, 42);
        let q_json = serde_json::to_string(&query).expect("serialize query");
        assert!(!q_json.contains("trigger"));
        assert_eq!(
            serde_json::from_str::<Query>(&q_json).expect("decode"),
            query
        );

        let detached = ExecuteOutcome::open_detached(DetachedViewSpec {
            provider_id: "clipboard".to_owned(),
            item_id: "clipboard:root".to_owned(),
            title: "Clipboard History".to_owned(),
            payload: None,
        });
        let o_json = serde_json::to_string(&detached).expect("serialize outcome");
        assert_eq!(
            serde_json::from_str::<ExecuteOutcome>(&o_json).expect("decode"),
            detached
        );
    }
}
