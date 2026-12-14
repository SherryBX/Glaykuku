pub mod telemetry_none;

use anyhow::Context;
use tauri::Manager;

/// Returns a summary string proving all workspace crates are linked cleanly.
#[must_use]
pub fn workspace_banner() -> String {
    format!(
        "{} v{} (schema v{}, ns={}, ext=.{}, telemetry={})",
        gk_core::PRODUCT_NAME,
        gk_providers::linked_core_version(),
        gk_storage::config_schema_version(),
        gk_providers::provider_namespace(),
        gk_plugin_host::plugin_extension(),
        telemetry_none::TELEMETRY_ENABLED,
    )
}

/// Runs the Glaykuku desktop shell.
///
/// # Errors
/// Returns an error if the Tauri runtime fails to initialize or exit cleanly.
pub fn try_run() -> anyhow::Result<()> {
    let banner = workspace_banner();
    tracing::info!(%banner, "starting Glaykuku desktop shell");

    tauri::Builder::default()
        .setup(|app| {
            // DEV-ONLY: show the bar window automatically during M00 bootstrap; removed in M01.
            if let Some(window) = app.get_webview_window("bar") {
                let _ = window.show();
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .context("error while running tauri application")
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if let Err(err) = try_run() {
        eprintln!("fatal: {err:#}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_contains_product_and_zero_telemetry() {
        let banner = workspace_banner();
        assert!(banner.contains("Glaykuku"));
        assert!(banner.contains("telemetry=false"));
    }
}
