//! Explicit zero-telemetry sentinel module.
//!
//! Glaykuku collects zero telemetry; all data stays local on the user's machine.

/// Always `false`: telemetry is disabled by design and never compiled in.
pub const TELEMETRY_ENABLED: bool = false;
