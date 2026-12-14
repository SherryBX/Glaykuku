//! Real local Windows search providers powered by [`gk_core::search_index::SearchIndex`].
//!
//! Includes:
//! - [`WindowsAppsProvider`]: indexes real Start Menu `.lnk`/`.url`/`.appref-ms`, Desktop shortcuts,
//!   and whitelisted Windows system tools with bilingual Chinese/English aliases & launches via shell.
//! - [`WindowsSettingsProvider`]: indexes 45+ real Windows 11 `ms-settings:` pages & system actions.
//! - [`LocalFilesProvider`]: bounded high-speed background indexer over Desktop, Documents,
//!   Downloads, and Pictures so real local files and folders are searchable instantly.
//! - [`WebQuickProvider`]: direct URL/domain opener and `? <query>` web search trigger.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use gk_core::frecency::{now_epoch_secs, FrecencyCache};
use gk_core::provider::{
    Provider, ProviderError, ProviderTier, ResultSink, SearchContext, Trigger,
};
use gk_core::ranking::{
    compute_composite_score, compute_context_boost, detect_exact_and_prefix, RankingSignals,
    RankingWeights,
};
use gk_core::search_index::{CompiledSearchQuery, IndexedDocument, SearchIndex};
use gk_core::types::{Action, ExecuteOutcome, IconRef, Query, ResultItem, ResultView};
use tokio_util::sync::CancellationToken;

use crate::calculator::SmartCalculatorProvider;
use crate::registry::ProviderRegistry;
use crate::triggers::default_trigger_for;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Copies `text` to the system clipboard without flashing a console window.
pub fn copy_text_to_clipboard(text: &str) {
    #[cfg(windows)]
    {
        use std::io::Write;
        let mut cmd = Command::new("clip");
        cmd.creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(mut child) = cmd.spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = text;
    }
}

/// Launches a file, shortcut, executable, or URI (`ms-settings:`, `https://`) via Windows shell.
pub fn shell_open_target(target: &str) -> Result<(), ProviderError> {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        cmd.creation_flags(CREATE_NO_WINDOW)
            .args(["/C", "start", "", target])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.spawn().map_err(|err| {
            ProviderError::ExecutionFailed(format!("failed to launch '{target}': {err}"))
        })?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = target;
        Ok(())
    }
}

/// Launches `target` elevated (UAC Run as Administrator) on Windows.
fn shell_open_elevated(target: &str) -> Result<(), ProviderError> {
    #[cfg(windows)]
    {
        let escaped = target.replace('\'', "''");
        let script = format!("Start-Process -FilePath '{escaped}' -Verb RunAs");
        let mut cmd = Command::new("powershell");
        cmd.creation_flags(CREATE_NO_WINDOW)
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.spawn().map_err(|err| {
            ProviderError::ExecutionFailed(format!("failed to elevate '{target}': {err}"))
        })?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = target;
        Ok(())
    }
}

/// Opens Windows File Explorer with `path` selected.
fn reveal_in_explorer(path: &str) -> Result<(), ProviderError> {
    #[cfg(windows)]
    {
        let arg = format!("/select,\"{path}\"");
        let mut cmd = Command::new("explorer.exe");
        cmd.raw_arg(arg)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.spawn().map_err(|err| {
            ProviderError::ExecutionFailed(format!("failed to reveal '{path}': {err}"))
        })?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(())
    }
}

// ============================================================================
// 1. Real Installed Windows Applications Provider
// ============================================================================

#[derive(Debug, Clone)]
struct AppEntry {
    key: String,
    title: String,
    subtitle: String,
    launch_target: String,
    reveal_path: Option<String>,
    icon_name: &'static str,
    can_elevate: bool,
}

/// Real installed Windows applications provider backed by [`SearchIndex`].
pub struct WindowsAppsProvider {
    index: RwLock<Option<Arc<SearchIndex<AppEntry>>>>,
    by_key: RwLock<HashMap<String, AppEntry>>,
    frecency: Arc<FrecencyCache>,
    weights: RankingWeights,
}

impl std::fmt::Debug for WindowsAppsProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowsAppsProvider")
            .finish_non_exhaustive()
    }
}

impl WindowsAppsProvider {
    /// Creates a new real Windows applications provider.
    #[must_use]
    pub fn new(frecency: Arc<FrecencyCache>) -> Self {
        Self {
            index: RwLock::new(None),
            by_key: RwLock::new(HashMap::new()),
            frecency,
            weights: RankingWeights::default(),
        }
    }

    fn store_index(&self, built: Arc<SearchIndex<AppEntry>>) -> Arc<SearchIndex<AppEntry>> {
        let mut map = HashMap::with_capacity(built.len());
        for doc in built.docs() {
            map.insert(doc.payload.key.clone(), doc.payload.clone());
        }
        *self
            .by_key
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = map;
        *self
            .index
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::clone(&built));
        tracing::info!(
            apps_indexed = built.len(),
            "WindowsAppsProvider index ready"
        );
        built
    }

    fn ensure_indexed(&self) -> Arc<SearchIndex<AppEntry>> {
        if let Some(existing) = self
            .index
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
        {
            return existing;
        }
        let built = Arc::new(build_windows_apps_index());
        self.store_index(built)
    }
}

#[async_trait]
impl Provider for WindowsAppsProvider {
    fn id(&self) -> &str {
        "apps"
    }

    fn display_name(&self) -> &str {
        "应用"
    }

    fn priority(&self) -> f32 {
        0.96
    }

    fn tier(&self) -> ProviderTier {
        ProviderTier::Local
    }

    async fn warmup(&self) {
        if self
            .index
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
        {
            return;
        }
        if let Ok(built) = tokio::task::spawn_blocking(build_windows_apps_index).await {
            let _ = self.store_index(Arc::new(built));
        }
    }

    async fn search(
        &self,
        query: &Query,
        ctx: &SearchContext,
        sink: ResultSink,
        cancel: CancellationToken,
    ) -> Result<(), ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let Some(compiled) = CompiledSearchQuery::compile(&query.text) else {
            return Ok(());
        };
        let index = self.ensure_indexed();
        let hits = index.search(&compiled, ctx.max_results, || cancel.is_cancelled());
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }

        let q_text = compiled.trimmed();
        let q_lower = compiled.lower();
        let now = now_epoch_secs();

        let items: Vec<ResultItem> = hits
            .into_iter()
            .map(|hit| {
                let app = &hit.doc.payload;
                let item_id = ResultItem::make_id(self.id(), &app.key);
                let frecency_score = self.frecency.score_for_query(q_text, &item_id, now);
                let (exact, prefix) = detect_exact_and_prefix(q_text, &app.title);
                let ctx_boost = compute_context_boost(query.active_app.as_deref(), self.id());
                let base_score = compute_composite_score(
                    &RankingSignals {
                        match_score: hit.match_score,
                        frecency_score,
                        provider_priority: hit.doc.base_priority,
                        context_boost: ctx_boost,
                        exact_match: exact,
                        prefix_match: prefix,
                    },
                    &self.weights,
                );
                // Prioritize installed applications ahead of settings/files in global search & completion.
                let score = (base_score + 0.10).min(0.985);
                let completion = if app.title.to_lowercase().starts_with(q_lower)
                    && app.title.chars().count() > q_text.chars().count()
                {
                    Some(app.title.clone())
                } else {
                    hit.doc.aliases.iter().find_map(|alias| {
                        if alias.title.to_lowercase().starts_with(q_lower)
                            && alias.title.chars().count() > q_text.chars().count()
                        {
                            Some(alias.title.clone())
                        } else {
                            None
                        }
                    })
                };

                let mut actions = vec![Action::new("open", "打开应用").with_shortcut("Enter")];
                if app.can_elevate {
                    actions
                        .push(Action::new("runas", "以管理员身份运行").with_shortcut("Ctrl+Enter"));
                }
                if app.reveal_path.is_some() {
                    actions.push(Action::new("reveal", "打开所在位置").with_shortcut("Alt+Enter"));
                }
                actions.push(Action::new("copy_path", "复制路径").with_shortcut("Ctrl+C"));

                ResultItem {
                    id: item_id,
                    provider_id: self.id().to_owned(),
                    title: app.title.clone(),
                    subtitle: Some(app.subtitle.clone()),
                    icon: Some(IconRef::Builtin {
                        name: app.icon_name.to_owned(),
                    }),
                    score,
                    completion,
                    actions,
                    view: ResultView::Inline,
                    dedupe_key: Some(format!("app:{}", app.title.to_lowercase())),
                    match_indices: hit.indices,
                    provider_priority: hit.doc.base_priority,
                }
            })
            .collect();

        if !items.is_empty() {
            let _ = sink.push(items).await;
        }
        Ok(())
    }

    async fn execute(
        &self,
        item_id: &str,
        action_id: &str,
    ) -> Result<ExecuteOutcome, ProviderError> {
        let Some((_, key)) = item_id.split_once(':') else {
            return Err(ProviderError::ItemNotFound(item_id.to_owned()));
        };
        let entry = {
            let guard = self
                .by_key
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard.get(key).cloned()
        }
        .ok_or_else(|| ProviderError::ItemNotFound(item_id.to_owned()))?;

        match action_id {
            "runas" => {
                shell_open_elevated(&entry.launch_target)?;
                Ok(ExecuteOutcome::hide_without_restore())
            }
            "reveal" => {
                let target = entry.reveal_path.as_deref().unwrap_or(&entry.launch_target);
                reveal_in_explorer(target)?;
                Ok(ExecuteOutcome::hide_without_restore())
            }
            "copy_path" => {
                copy_text_to_clipboard(&entry.launch_target);
                Ok(ExecuteOutcome::hide_and_restore())
            }
            _ => {
                shell_open_target(&entry.launch_target)?;
                Ok(ExecuteOutcome::hide_without_restore())
            }
        }
    }
}

fn infer_app_metadata(name: &str) -> (&'static str, Vec<String>, Vec<String>) {
    let l = name.to_lowercase();
    let mut aliases: Vec<String> = Vec::new();
    let mut kw: Vec<String> = Vec::new();

    let icon = if l.contains("visual studio code") || l == "code" {
        aliases.extend([
            "vscode".to_owned(),
            "vsc".to_owned(),
            "代码编辑器".to_owned(),
        ]);
        kw.extend(["editor".to_owned(), "ide".to_owned()]);
        "code"
    } else if l.contains("webstorm")
        || l.contains("intellij")
        || l.contains("pycharm")
        || l.contains("cursor")
        || l.contains("android studio")
        || l.contains("clion")
        || l.contains("goland")
        || l.contains("rustrover")
        || l.contains("visual studio")
    {
        kw.extend(["ide".to_owned(), "code".to_owned(), "dev".to_owned()]);
        "code"
    } else if l.contains("chrome") {
        aliases.extend(["谷歌浏览器".to_owned(), "浏览器".to_owned()]);
        kw.push("browser".to_owned());
        "globe"
    } else if l.contains("edge") {
        aliases.extend(["msedge".to_owned(), "浏览器".to_owned()]);
        kw.push("browser".to_owned());
        "globe"
    } else if l.contains("firefox")
        || l.contains("brave")
        || l.contains("arc")
        || l.contains("浏览器")
    {
        kw.push("browser".to_owned());
        "globe"
    } else if l.contains("wechat") || l.contains("微信") {
        aliases.extend(["微信".to_owned(), "WeChat".to_owned(), "wx".to_owned()]);
        kw.push("chat".to_owned());
        "message"
    } else if l.contains("qq") && !l.contains("音乐") && !l.contains("music") {
        aliases.extend(["腾讯QQ".to_owned(), "聊天".to_owned()]);
        "message"
    } else if l.contains("feishu") || l.contains("飞书") || l.contains("lark") {
        aliases.extend(["飞书".to_owned(), "Feishu".to_owned()]);
        "message"
    } else if l.contains("dingtalk") || l.contains("钉钉") {
        aliases.extend(["钉钉".to_owned(), "DingTalk".to_owned()]);
        "message"
    } else if l.contains("telegram") || l.contains("discord") || l.contains("slack") {
        "message"
    } else if l.contains("music")
        || l.contains("音乐")
        || l.contains("spotify")
        || l.contains("网易云")
    {
        if l.contains("网易云") || l.contains("netease") {
            aliases.extend([
                "网易云音乐".to_owned(),
                "wyy".to_owned(),
                "cloudmusic".to_owned(),
            ]);
        }
        "music"
    } else if l.contains("会议")
        || l.contains("meeting")
        || l.contains("zoom")
        || l.contains("obs")
        || l.contains("potplayer")
        || l.contains("vlc")
        || l.contains("哔哩")
        || l.contains("bilibili")
    {
        "video"
    } else if l.contains("terminal")
        || l.contains("powershell")
        || l.contains("cmd")
        || l.contains("git bash")
        || l.contains("终端")
        || l.contains("wt")
    {
        kw.extend(["shell".to_owned(), "cli".to_owned()]);
        "terminal"
    } else if l.contains("photoshop")
        || l.contains("lightroom")
        || l.contains("illustrator")
        || l.contains("pix")
        || l.contains("画图")
    {
        if l.contains("photoshop") {
            aliases.push("ps".to_owned());
        }
        "image"
    } else if l.contains("figma")
        || l.contains("blender")
        || l.contains("剪映")
        || l.contains("premiere")
    {
        "pen-tool"
    } else if l.contains("obsidian")
        || l.contains("notion")
        || l.contains("typora")
        || l.contains("word")
        || l.contains("wps")
        || l.contains("记事本")
        || l.contains("notepad")
    {
        "book"
    } else if l.contains("docker") || l.contains("steam") || l.contains("epic") || l.contains("vm")
    {
        "box"
    } else if l.contains("计算器") || l.contains("calc") {
        "calculator"
    } else if l.contains("截图") || l.contains("snip") || l.contains("pixpin") {
        "scissors"
    } else if l.contains("设置") || l.contains("settings") || l.contains("控制面板") {
        "settings"
    } else if l.contains("任务管理器") || l.contains("taskmgr") {
        "activity"
    } else if l.contains("资源管理器") || l.contains("explorer") || l.contains("everything") {
        "folder"
    } else {
        "spark"
    };

    (icon, aliases, kw)
}

fn should_skip_shortcut(stem: &str) -> bool {
    let l = stem.to_lowercase();
    l.contains("uninstall")
        || l.contains("卸载")
        || l.contains("readme")
        || l.contains("license")
        || l.contains("documentation")
        || l.contains("website")
        || l.contains("help")
        || l.contains("更新日志")
        || l.starts_with("visit ")
}

fn walk_shortcuts(dir: &Path, depth: usize, out: &mut Vec<(String, PathBuf)>) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            walk_shortcuts(&path, depth + 1, out);
        } else if ft.is_file() {
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .map(str::to_lowercase);
            if matches!(ext.as_deref(), Some("lnk" | "url" | "appref-ms")) {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    let clean = stem.trim();
                    if !clean.is_empty() && !should_skip_shortcut(clean) {
                        out.push((clean.to_owned(), path));
                    }
                }
            }
        }
    }
}

fn build_windows_apps_index() -> SearchIndex<AppEntry> {
    let mut docs: Vec<IndexedDocument<AppEntry>> = Vec::new();
    let mut seen_names: HashSet<String> = HashSet::new();

    // 1. Scan Start Menu (All Users + Current User) and Desktop shortcuts
    let mut roots: Vec<(PathBuf, &str)> = Vec::new();
    if let Ok(program_data) = std::env::var("ProgramData") {
        roots.push((
            PathBuf::from(program_data)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
            "应用 · 开始菜单",
        ));
    }
    if let Ok(app_data) = std::env::var("APPDATA") {
        roots.push((
            PathBuf::from(app_data)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
            "应用 · 开始菜单",
        ));
    }
    if let Ok(user_profile) = std::env::var("USERPROFILE") {
        roots.push((
            PathBuf::from(user_profile).join("Desktop"),
            "应用 · 桌面快捷方式",
        ));
    }
    roots.push((PathBuf::from(r"C:\Users\Public\Desktop"), "应用 · 公共桌面"));

    for (root, source_label) in roots {
        if !root.exists() {
            continue;
        }
        let mut found = Vec::new();
        walk_shortcuts(&root, 0, &mut found);
        for (name, path) in found {
            let dedupe = name.to_lowercase();
            if !seen_names.insert(dedupe) {
                continue;
            }
            let path_str = path.to_string_lossy().into_owned();
            let (icon_name, aliases, keywords) = infer_app_metadata(&name);
            let key = format!("lnk_{}", docs.len());
            let entry = AppEntry {
                key,
                title: name.clone(),
                subtitle: source_label.to_owned(),
                launch_target: path_str.clone(),
                reveal_path: Some(path_str),
                icon_name,
                can_elevate: true,
            };
            docs.push(IndexedDocument::new(
                entry,
                name,
                source_label,
                aliases,
                keywords,
                1.0,
            ));
        }
    }

    type SystemToolSpec<'a> = (
        &'a str,
        &'a str,
        &'a str,
        &'a [&'a str],
        &'a [&'a str],
        &'static str,
    );

    // 2. Always include essential built-in Windows tools with bilingual Chinese + English names
    let system_tools: &[SystemToolSpec<'_>] = &[
        (
            "wt",
            "Windows Terminal",
            "系统终端 · wt.exe",
            &["终端", "命令行"],
            &["wt", "terminal", "shell", "cmd"],
            "terminal",
        ),
        (
            "pwsh",
            "PowerShell",
            "系统命令行 · powershell.exe",
            &["命令行", "终端"],
            &["pwsh", "powershell", "ps"],
            "terminal",
        ),
        (
            "cmd",
            "命令提示符",
            "系统命令行 · cmd.exe",
            &["Command Prompt", "cmd"],
            &["cmd", "terminal", "dos"],
            "terminal",
        ),
        (
            "calc",
            "计算器",
            "Windows 系统工具 · calc.exe",
            &["Calculator", "jsq"],
            &["calc", "math"],
            "calculator",
        ),
        (
            "notepad",
            "记事本",
            "Windows 系统工具 · notepad.exe",
            &["Notepad", "jsb"],
            &["notepad", "text", "txt"],
            "file-text",
        ),
        (
            "taskmgr",
            "任务管理器",
            "Windows 系统工具 · taskmgr.exe",
            &["Task Manager", "rwglq"],
            &["taskmgr", "process", "cpu", "memory"],
            "activity",
        ),
        (
            "snipping",
            "截图工具",
            "Windows 系统工具 · SnippingTool",
            &["Snipping Tool", "jt"],
            &["screenshot", "snip", "capture"],
            "scissors",
        ),
        (
            "explorer",
            "文件资源管理器",
            "Windows 系统工具 · explorer.exe",
            &["File Explorer", "zyglq"],
            &["explorer", "files", "folder"],
            "folder",
        ),
        (
            "mspaint",
            "画图",
            "Windows 系统工具 · mspaint.exe",
            &["Paint", "ht"],
            &["mspaint", "draw", "image"],
            "image",
        ),
        (
            "mstsc",
            "远程桌面连接",
            "Windows 系统工具 · mstsc.exe",
            &["Remote Desktop", "rdp"],
            &["mstsc", "rdp", "remote"],
            "globe",
        ),
        (
            "regedit",
            "注册表编辑器",
            "Windows 系统工具 · regedit.exe",
            &["Registry Editor", "zcb"],
            &["regedit", "registry"],
            "wrench",
        ),
        (
            "control",
            "控制面板",
            "Windows 经典控制面板 · control.exe",
            &["Control Panel", "kzmb"],
            &["control", "panel"],
            "settings",
        ),
    ];

    let tool_targets: HashMap<&str, &str> = HashMap::from([
        ("wt", "wt.exe"),
        ("pwsh", "powershell.exe"),
        ("cmd", "cmd.exe"),
        ("calc", "calc.exe"),
        ("notepad", "notepad.exe"),
        ("taskmgr", "taskmgr.exe"),
        ("snipping", "ms-screenclip:"),
        ("explorer", "explorer.exe"),
        ("mspaint", "mspaint.exe"),
        ("mstsc", "mstsc.exe"),
        ("regedit", "regedit.exe"),
        ("control", "control.exe"),
    ]);

    for &(id, title, sub, aliases, keywords, icon_name) in system_tools {
        let target = tool_targets.get(id).copied().unwrap_or(id);
        let dedupe = title.to_lowercase();
        if !seen_names.insert(dedupe) {
            continue;
        }
        let entry = AppEntry {
            key: format!("sys_{id}"),
            title: title.to_owned(),
            subtitle: sub.to_owned(),
            launch_target: target.to_owned(),
            reveal_path: None,
            icon_name,
            can_elevate: !target.starts_with("ms-"),
        };
        docs.push(IndexedDocument::new(
            entry,
            title,
            sub,
            aliases.iter().map(|s| (*s).to_owned()).collect(),
            keywords.iter().map(|s| (*s).to_owned()).collect(),
            0.89,
        ));
    }

    SearchIndex::from_docs(docs)
}

// ============================================================================
// 2. Real Windows 11 Settings & System Commands Provider
// ============================================================================

#[derive(Debug, Clone)]
struct SettingEntry {
    key: String,
    title: String,
    subtitle: String,
    target: String,
    icon_name: &'static str,
    dangerous: bool,
}

/// Built-in real Windows 11 `ms-settings:` pages and system actions provider.
pub struct WindowsSettingsProvider {
    index: SearchIndex<SettingEntry>,
    by_key: HashMap<String, SettingEntry>,
    triggers: Vec<Trigger>,
    frecency: Arc<FrecencyCache>,
    weights: RankingWeights,
}

impl std::fmt::Debug for WindowsSettingsProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowsSettingsProvider")
            .field("entries", &self.index.len())
            .finish()
    }
}

impl WindowsSettingsProvider {
    /// Builds the curated Windows 11 settings and system command index.
    #[must_use]
    pub fn new(frecency: Arc<FrecencyCache>) -> Self {
        type SettingsItemSpec<'a> = (
            &'a str,
            &'a str,
            &'a str,
            &'a str,
            &'a [&'a str],
            &'a [&'a str],
            &'static str,
            bool,
        );

        let specs: &[SettingsItemSpec<'_>] = &[
            (
                "settings_home",
                "系统设置",
                "Windows 设置主页",
                "ms-settings:",
                &["Windows Settings", "设置"],
                &["settings", "config"],
                "settings",
                false,
            ),
            (
                "bluetooth",
                "蓝牙和设备",
                "Windows 设置 · Bluetooth",
                "ms-settings:bluetooth",
                &["Bluetooth", "蓝牙"],
                &["bluetooth", "devices", "wireless", "headphone"],
                "settings",
                false,
            ),
            (
                "wifi",
                "Wi-Fi 无线网络",
                "Windows 设置 · 网络",
                "ms-settings:network-wifi",
                &["Wi-Fi", "无线网"],
                &["wifi", "network", "wlan", "internet"],
                "globe",
                false,
            ),
            (
                "network",
                "网络和 Internet",
                "Windows 设置 · 网络状态",
                "ms-settings:network-status",
                &["Network & internet", "网络设置"],
                &["network", "ip", "ethernet"],
                "globe",
                false,
            ),
            (
                "proxy",
                "代理设置",
                "Windows 设置 · Proxy",
                "ms-settings:network-proxy",
                &["Proxy", "网络代理"],
                &["proxy", "vpn", "http"],
                "globe",
                false,
            ),
            (
                "vpn",
                "VPN 设置",
                "Windows 设置 · VPN",
                "ms-settings:network-vpn",
                &["VPN"],
                &["vpn", "network"],
                "globe",
                false,
            ),
            (
                "display",
                "显示与分辨率设置",
                "Windows 设置 · 屏幕缩放 / 刷新率",
                "ms-settings:display",
                &["Display", "显示器", "分辨率", "缩放"],
                &["display", "monitor", "dpi", "hdr", "hz"],
                "settings",
                false,
            ),
            (
                "sound",
                "声音与音频设备",
                "Windows 设置 · 音量 / 麦克风",
                "ms-settings:sound",
                &["Sound", "音频", "音量"],
                &["sound", "audio", "volume", "mic", "speaker"],
                "music",
                false,
            ),
            (
                "notifications",
                "通知与专注助手",
                "Windows 设置 · Notifications",
                "ms-settings:notifications",
                &["Notifications", "通知"],
                &["notifications", "dnd", "focus"],
                "settings",
                false,
            ),
            (
                "power",
                "电源和电池",
                "Windows 设置 · 睡眠 / 性能模式",
                "ms-settings:powersleep",
                &["Power & battery", "电源", "电池"],
                &["power", "battery", "sleep", "energy"],
                "zap",
                false,
            ),
            (
                "storage",
                "存储空间与清理",
                "Windows 设置 · Storage",
                "ms-settings:storagesense",
                &["Storage", "存储", "磁盘清理"],
                &["storage", "disk", "clean"],
                "folder",
                false,
            ),
            (
                "personalization",
                "个性化与壁纸",
                "Windows 设置 · 壁纸 / 主题",
                "ms-settings:personalization",
                &["Personalization", "壁纸", "主题"],
                &["wallpaper", "theme", "background"],
                "image",
                false,
            ),
            (
                "colors",
                "颜色与深浅色主题",
                "Windows 设置 · 透明效果 / 强调色",
                "ms-settings:colors",
                &["Colors", "深色模式", "浅色模式", "透明效果"],
                &["dark", "light", "accent", "transparency"],
                "pen-tool",
                false,
            ),
            (
                "taskbar",
                "任务栏设置",
                "Windows 设置 · Taskbar",
                "ms-settings:taskbar",
                &["Taskbar", "任务栏"],
                &["taskbar", "tray"],
                "settings",
                false,
            ),
            (
                "fonts",
                "字体管理",
                "Windows 设置 · Fonts",
                "ms-settings:fonts",
                &["Fonts", "字体"],
                &["fonts", "typeface"],
                "book",
                false,
            ),
            (
                "apps",
                "已安装的应用",
                "Windows 设置 · 卸载与管理",
                "ms-settings:appsfeatures",
                &["Installed apps", "应用和功能", "卸载应用"],
                &["apps", "uninstall", "programs"],
                "box",
                false,
            ),
            (
                "default_apps",
                "默认应用",
                "Windows 设置 · 文件关联",
                "ms-settings:defaultapps",
                &["Default apps", "默认浏览器"],
                &["default", "browser", "association"],
                "settings",
                false,
            ),
            (
                "startup",
                "启动应用管理",
                "Windows 设置 · 开机自启",
                "ms-settings:startupapps",
                &["Startup apps", "开机启动"],
                &["startup", "autostart", "boot"],
                "zap",
                false,
            ),
            (
                "update",
                "Windows 更新",
                "Windows Update",
                "ms-settings:windowsupdate",
                &["Windows Update", "系统更新"],
                &["update", "patch"],
                "settings",
                false,
            ),
            (
                "datetime",
                "日期和时间",
                "Windows 设置 · 时区",
                "ms-settings:dateandtime",
                &["Date & time", "时间"],
                &["time", "clock", "timezone"],
                "settings",
                false,
            ),
            (
                "language",
                "语言和区域",
                "Windows 设置 · 输入法",
                "ms-settings:regionlanguage",
                &["Language & region", "语言", "输入法"],
                &["language", "ime", "chinese", "english"],
                "translate",
                false,
            ),
            (
                "clipboard_settings",
                "剪贴板设置",
                "Windows 设置 · 剪贴板历史",
                "ms-settings:clipboard",
                &["Clipboard settings", "剪贴板"],
                &["clipboard", "paste"],
                "clipboard",
                false,
            ),
            (
                "privacy",
                "隐私和安全性",
                "Windows 设置 · Privacy",
                "ms-settings:privacy",
                &["Privacy & security", "隐私"],
                &["privacy", "security", "permission"],
                "settings",
                false,
            ),
            (
                "defender",
                "Windows 安全中心",
                "病毒与威胁防护",
                "windowsdefender:",
                &["Windows Security", "安全中心", "杀毒"],
                &["defender", "antivirus", "firewall"],
                "settings",
                false,
            ),
            (
                "developers",
                "开发者选项",
                "Windows 设置 · 开发者模式",
                "ms-settings:developers",
                &["For developers", "开发者模式"],
                &["developer", "dev", "sudo"],
                "code",
                false,
            ),
            (
                "about",
                "关于此电脑",
                "Windows 设置 · 系统配置与版本",
                "ms-settings:about",
                &["About PC", "系统信息", "关于"],
                &["about", "specs", "version", "cpu", "ram"],
                "activity",
                false,
            ),
            (
                "printers",
                "打印机和扫描仪",
                "Windows 设置 · Printers",
                "ms-settings:printers",
                &["Printers & scanners", "打印机"],
                &["printer", "scanner"],
                "settings",
                false,
            ),
            (
                "env_vars",
                "编辑系统环境变量",
                "系统属性 · PATH / 环境变量",
                "rundll32.exe sysdm.cpl,EditEnvironmentVariables",
                &["Environment Variables", "环境变量", "path"],
                &["env", "path", "sysdm"],
                "wrench",
                false,
            ),
            (
                "devmgmt",
                "设备管理器",
                "硬件驱动与设备 · devmgmt.msc",
                "devmgmt.msc",
                &["Device Manager", "设备管理器"],
                &["device", "driver", "usb", "gpu"],
                "wrench",
                false,
            ),
            (
                "services",
                "Windows 服务",
                "后台服务管理 · services.msc",
                "services.msc",
                &["Services", "服务"],
                &["services", "daemon"],
                "wrench",
                false,
            ),
            (
                "lock",
                "锁定电脑",
                "系统命令 · Lock Workstation",
                "__cmd:lock",
                &["Lock Screen", "锁屏"],
                &["lock", "screen"],
                "power",
                false,
            ),
            (
                "restart_explorer",
                "重启资源管理器",
                "系统命令 · 重启任务栏与桌面（需确认）",
                "__cmd:restart_explorer",
                &["Restart Explorer", "重启桌面"],
                &["explorer", "restart", "taskbar"],
                "power",
                true,
            ),
        ];

        let mut docs = Vec::with_capacity(specs.len());
        let mut by_key = HashMap::with_capacity(specs.len());
        for &(key, title, sub, target, aliases, keywords, icon_name, dangerous) in specs {
            let entry = SettingEntry {
                key: key.to_owned(),
                title: title.to_owned(),
                subtitle: sub.to_owned(),
                target: target.to_owned(),
                icon_name,
                dangerous,
            };
            by_key.insert(key.to_owned(), entry.clone());
            docs.push(IndexedDocument::new(
                entry,
                title,
                sub,
                aliases.iter().map(|s| (*s).to_owned()).collect(),
                keywords.iter().map(|s| (*s).to_owned()).collect(),
                0.62,
            ));
        }

        Self {
            index: SearchIndex::from_docs(docs),
            by_key,
            triggers: default_trigger_for("commands").into_iter().collect(),
            frecency,
            weights: RankingWeights::default(),
        }
    }
}

#[async_trait]
impl Provider for WindowsSettingsProvider {
    fn id(&self) -> &str {
        "commands"
    }

    fn display_name(&self) -> &str {
        "系统设置"
    }

    fn triggers(&self) -> &[Trigger] {
        &self.triggers
    }

    fn priority(&self) -> f32 {
        0.86
    }

    fn tier(&self) -> ProviderTier {
        ProviderTier::Local
    }

    async fn search(
        &self,
        query: &Query,
        ctx: &SearchContext,
        sink: ResultSink,
        cancel: CancellationToken,
    ) -> Result<(), ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let Some(compiled) = CompiledSearchQuery::compile(&query.text) else {
            return Ok(());
        };
        let hits = self
            .index
            .search(&compiled, ctx.max_results, || cancel.is_cancelled());
        let q_text = compiled.trimmed();
        let now = now_epoch_secs();

        let items: Vec<ResultItem> = hits
            .into_iter()
            .map(|hit| {
                let s = &hit.doc.payload;
                let item_id = ResultItem::make_id(self.id(), &s.key);
                let frecency_score = self.frecency.score_for_query(q_text, &item_id, now);
                let (exact, prefix) = detect_exact_and_prefix(q_text, &s.title);
                let raw_score = compute_composite_score(
                    &RankingSignals {
                        match_score: hit.match_score,
                        frecency_score,
                        provider_priority: hit.doc.base_priority,
                        context_boost: 0.0,
                        exact_match: exact,
                        prefix_match: prefix,
                    },
                    &self.weights,
                );
                // Keep installed apps cleanly ahead in global search; explicit `>` keeps full score.
                let score = if query.trigger.is_some() {
                    raw_score
                } else {
                    raw_score * 0.82
                };
                let primary = if s.dangerous {
                    Action::new("open", "执行系统命令")
                        .with_shortcut("Enter")
                        .dangerous()
                } else {
                    Action::new("open", "打开设置").with_shortcut("Enter")
                };
                ResultItem {
                    id: item_id,
                    provider_id: self.id().to_owned(),
                    title: s.title.clone(),
                    subtitle: Some(s.subtitle.clone()),
                    icon: Some(IconRef::Builtin {
                        name: s.icon_name.to_owned(),
                    }),
                    score,
                    completion: None,
                    actions: vec![primary],
                    view: ResultView::Inline,
                    dedupe_key: Some(format!("setting:{}", s.key)),
                    match_indices: hit.indices,
                    provider_priority: hit.doc.base_priority,
                }
            })
            .collect();

        if !items.is_empty() {
            let _ = sink.push(items).await;
        }
        Ok(())
    }

    async fn execute(
        &self,
        item_id: &str,
        _action_id: &str,
    ) -> Result<ExecuteOutcome, ProviderError> {
        let Some((_, key)) = item_id.split_once(':') else {
            return Err(ProviderError::ItemNotFound(item_id.to_owned()));
        };
        let entry = self
            .by_key
            .get(key)
            .ok_or_else(|| ProviderError::ItemNotFound(item_id.to_owned()))?;

        match entry.target.as_str() {
            "__cmd:lock" => {
                #[cfg(windows)]
                {
                    let mut cmd = Command::new("rundll32.exe");
                    cmd.creation_flags(CREATE_NO_WINDOW)
                        .args(["user32.dll,LockWorkStation"]);
                    let _ = cmd.spawn();
                }
                Ok(ExecuteOutcome::hide_without_restore())
            }
            "__cmd:restart_explorer" => {
                #[cfg(windows)]
                {
                    let mut cmd = Command::new("cmd");
                    cmd.creation_flags(CREATE_NO_WINDOW)
                        .args(["/C", "taskkill /f /im explorer.exe && start explorer.exe"]);
                    let _ = cmd.spawn();
                }
                Ok(ExecuteOutcome::hide_without_restore())
            }
            target if target.starts_with("rundll32.exe ") => {
                #[cfg(windows)]
                {
                    let arg = target.trim_start_matches("rundll32.exe ");
                    let mut cmd = Command::new("rundll32.exe");
                    cmd.creation_flags(CREATE_NO_WINDOW).arg(arg);
                    let _ = cmd.spawn();
                }
                Ok(ExecuteOutcome::hide_without_restore())
            }
            target => {
                shell_open_target(target)?;
                Ok(ExecuteOutcome::hide_without_restore())
            }
        }
    }
}

// ============================================================================
// 3. Fast Local User Files & Folders Provider
// ============================================================================

#[derive(Debug, Clone)]
struct FileEntry {
    key: String,
    name: String,
    path: String,
    parent_display: String,
    is_dir: bool,
    icon_name: &'static str,
}

/// Fast bounded indexer over user's Desktop, Documents, Downloads, and Pictures folders.
pub struct LocalFilesProvider {
    index: RwLock<Option<Arc<SearchIndex<FileEntry>>>>,
    by_key: RwLock<HashMap<String, FileEntry>>,
    indexing: AtomicBool,
    triggers: Vec<Trigger>,
    frecency: Arc<FrecencyCache>,
    weights: RankingWeights,
}

impl std::fmt::Debug for LocalFilesProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalFilesProvider").finish_non_exhaustive()
    }
}

impl LocalFilesProvider {
    /// Creates a new local user files & folders provider (supports both global search & `f ` trigger).
    #[must_use]
    pub fn new(frecency: Arc<FrecencyCache>) -> Self {
        Self {
            index: RwLock::new(None),
            by_key: RwLock::new(HashMap::new()),
            indexing: AtomicBool::new(false),
            triggers: default_trigger_for("files").into_iter().collect(),
            frecency,
            weights: RankingWeights::default(),
        }
    }

    fn store_index(&self, built: Arc<SearchIndex<FileEntry>>) -> Arc<SearchIndex<FileEntry>> {
        let mut map = HashMap::with_capacity(built.len());
        for doc in built.docs() {
            map.insert(doc.payload.key.clone(), doc.payload.clone());
        }
        *self
            .by_key
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = map;
        *self
            .index
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::clone(&built));
        tracing::info!(
            files_indexed = built.len(),
            "LocalFilesProvider index ready"
        );
        built
    }

    fn get_ready_index(&self) -> Option<Arc<SearchIndex<FileEntry>>> {
        self.index
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl Provider for LocalFilesProvider {
    fn id(&self) -> &str {
        "files"
    }

    fn display_name(&self) -> &str {
        "文件"
    }

    fn triggers(&self) -> &[Trigger] {
        &self.triggers
    }

    fn priority(&self) -> f32 {
        0.74
    }

    fn tier(&self) -> ProviderTier {
        ProviderTier::Files
    }

    async fn warmup(&self) {
        if self.get_ready_index().is_some() || self.indexing.swap(true, Ordering::AcqRel) {
            return;
        }
        let built = tokio::task::spawn_blocking(build_local_files_index).await;
        if let Ok(idx) = built {
            let _ = self.store_index(Arc::new(idx));
        }
        self.indexing.store(false, Ordering::Release);
    }

    async fn search(
        &self,
        query: &Query,
        ctx: &SearchContext,
        sink: ResultSink,
        cancel: CancellationToken,
    ) -> Result<(), ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        // In global mode (no `f ` trigger), require >= 2 chars so single-letter searches prioritize apps.
        if query.trigger.is_none() && query.text.trim().chars().count() < 2 {
            return Ok(());
        }
        let Some(compiled) = CompiledSearchQuery::compile(&query.text) else {
            return Ok(());
        };
        let Some(index) = self.get_ready_index() else {
            // Background warmup is still scanning; skip without blocking the keystroke.
            return Ok(());
        };
        let hits = index.search(&compiled, ctx.max_results, || cancel.is_cancelled());
        let q_text = compiled.trimmed();
        let now = now_epoch_secs();

        let items: Vec<ResultItem> = hits
            .into_iter()
            .map(|hit| {
                let f = &hit.doc.payload;
                let item_id = ResultItem::make_id(self.id(), &f.key);
                let frecency_score = self.frecency.score_for_query(q_text, &item_id, now);
                let (exact, prefix) = detect_exact_and_prefix(q_text, &f.name);
                let raw_score = compute_composite_score(
                    &RankingSignals {
                        match_score: hit.match_score,
                        frecency_score,
                        provider_priority: hit.doc.base_priority,
                        context_boost: 0.0,
                        exact_match: exact,
                        prefix_match: prefix,
                    },
                    &self.weights,
                );
                // Keep installed apps ahead of local files during global search; explicit `f ` uses full score.
                let score = if query.trigger.is_some() {
                    raw_score
                } else {
                    raw_score * 0.76
                };
                let subtitle = if f.is_dir {
                    format!("文件夹 · {}", f.parent_display)
                } else {
                    format!("文件 · {}", f.parent_display)
                };
                ResultItem {
                    id: item_id,
                    provider_id: self.id().to_owned(),
                    title: f.name.clone(),
                    subtitle: Some(subtitle),
                    icon: Some(IconRef::Builtin {
                        name: f.icon_name.to_owned(),
                    }),
                    score,
                    completion: None,
                    actions: vec![
                        Action::new(
                            "open",
                            if f.is_dir {
                                "打开文件夹"
                            } else {
                                "打开文件"
                            },
                        )
                        .with_shortcut("Enter"),
                        Action::new("reveal", "在资源管理器中显示").with_shortcut("Ctrl+Enter"),
                        Action::new("copy_path", "复制完整路径").with_shortcut("Ctrl+C"),
                    ],
                    view: ResultView::Inline,
                    dedupe_key: Some(format!("path:{}", f.path.to_lowercase())),
                    match_indices: hit.indices,
                    provider_priority: hit.doc.base_priority,
                }
            })
            .collect();

        if !items.is_empty() {
            let _ = sink.push(items).await;
        }
        Ok(())
    }

    async fn execute(
        &self,
        item_id: &str,
        action_id: &str,
    ) -> Result<ExecuteOutcome, ProviderError> {
        let Some((_, key)) = item_id.split_once(':') else {
            return Err(ProviderError::ItemNotFound(item_id.to_owned()));
        };
        let entry = {
            let guard = self
                .by_key
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard.get(key).cloned()
        }
        .ok_or_else(|| ProviderError::ItemNotFound(item_id.to_owned()))?;

        match action_id {
            "reveal" => {
                reveal_in_explorer(&entry.path)?;
                Ok(ExecuteOutcome::hide_without_restore())
            }
            "copy_path" => {
                copy_text_to_clipboard(&entry.path);
                Ok(ExecuteOutcome::hide_and_restore())
            }
            _ => {
                shell_open_target(&entry.path)?;
                Ok(ExecuteOutcome::hide_without_restore())
            }
        }
    }
}

fn infer_file_icon(path: &Path, is_dir: bool) -> &'static str {
    if is_dir {
        return "folder";
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase);
    match ext.as_deref() {
        Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" | "ico") => "image",
        Some("mp3" | "wav" | "flac" | "ogg" | "m4a") => "music",
        Some("mp4" | "mkv" | "mov" | "avi" | "webm") => "video",
        Some(
            "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "c" | "cpp" | "json" | "toml"
            | "yaml" | "yml" | "html" | "css",
        ) => "code",
        Some("md" | "pdf" | "doc" | "docx" | "epub") => "book",
        Some("zip" | "7z" | "rar" | "tar" | "gz") => "box",
        _ => "file-text",
    }
}

fn walk_user_files(
    dir: &Path,
    root_label: &str,
    depth: usize,
    max_items: usize,
    out: &mut Vec<IndexedDocument<FileEntry>>,
) {
    if depth > 3 || out.len() >= max_items {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= max_items {
            break;
        }
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if name.starts_with('.')
            || name.starts_with('$')
            || name.eq_ignore_ascii_case("desktop.ini")
        {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let is_dir = ft.is_dir();
        if is_dir
            && matches!(
                name,
                "node_modules" | "target" | ".git" | "dist" | "build" | "__pycache__" | ".venv"
            )
        {
            continue;
        }
        // Skip .lnk shortcuts here because WindowsAppsProvider already indexes them at higher priority.
        if !is_dir
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk") || e.eq_ignore_ascii_case("url"))
        {
            continue;
        }

        let icon_name = infer_file_icon(&path, is_dir);
        let key = format!("f_{}", out.len());
        let path_str = path.to_string_lossy().into_owned();
        let ext_kw: Vec<String> = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| vec![e.to_lowercase()])
            .unwrap_or_default();

        let item = FileEntry {
            key,
            name: name.to_owned(),
            path: path_str,
            parent_display: root_label.to_owned(),
            is_dir,
            icon_name,
        };
        out.push(IndexedDocument::new(
            item,
            name,
            root_label,
            Vec::new(),
            ext_kw,
            if is_dir { 0.48 } else { 0.42 },
        ));

        if is_dir {
            walk_user_files(&path, root_label, depth + 1, max_items, out);
        }
    }
}

fn build_local_files_index() -> SearchIndex<FileEntry> {
    let mut docs = Vec::new();
    let max_items = 5_000;
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let base = PathBuf::from(profile);
        for (folder, label) in [
            ("Desktop", "桌面"),
            ("Downloads", "下载"),
            ("Documents", "文档"),
            ("Pictures", "图片"),
        ] {
            let dir = base.join(folder);
            if dir.exists() {
                walk_user_files(&dir, label, 0, max_items, &mut docs);
            }
        }
    }
    SearchIndex::from_docs(docs)
}

// ============================================================================
// 4. Direct URL & Web Search Provider
// ============================================================================

/// Opens direct URLs/domains (`github.com`, `https://...`, `localhost:3000`) and handles `? ` web search.
#[derive(Debug)]
pub struct WebQuickProvider {
    triggers: Vec<Trigger>,
    urls: RwLock<HashMap<String, String>>,
}

impl Default for WebQuickProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl WebQuickProvider {
    /// Creates a new web URL & `?` / `？` quick search provider.
    #[must_use]
    pub fn new() -> Self {
        Self {
            triggers: vec![
                Trigger::new("?", "bar.hint.web", false),
                Trigger::new("？", "bar.hint.web", false),
            ],
            urls: RwLock::new(HashMap::new()),
        }
    }
}

fn normalize_direct_url(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.contains(char::is_whitespace) {
        return None;
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        return Some(trimmed.to_owned());
    }
    if trimmed.starts_with("localhost:") || trimmed.starts_with("127.0.0.1:") {
        return Some(format!("http://{trimmed}"));
    }
    let lower = trimmed.to_lowercase();
    let common_tlds = [
        ".com", ".cn", ".org", ".net", ".io", ".dev", ".app", ".so", ".design", ".ai", ".gg",
        ".edu", ".gov", ".tv", ".me", ".co",
    ];
    if common_tlds.iter().any(|tld| {
        lower.ends_with(tld)
            || lower.contains(&format!("{tld}/"))
            || lower.contains(&format!("{tld}?"))
    }) {
        return Some(format!("https://{trimmed}"));
    }
    None
}

fn percent_encode_query(q: &str) -> String {
    let mut out = String::with_capacity(q.len() * 2);
    for b in q.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push('+'),
            _ => {
                use std::fmt::Write as _;
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

#[async_trait]
impl Provider for WebQuickProvider {
    fn id(&self) -> &str {
        "web"
    }

    fn display_name(&self) -> &str {
        "网页"
    }

    fn triggers(&self) -> &[Trigger] {
        &self.triggers
    }

    fn priority(&self) -> f32 {
        0.55
    }

    fn tier(&self) -> ProviderTier {
        ProviderTier::Local
    }

    async fn search(
        &self,
        query: &Query,
        _ctx: &SearchContext,
        sink: ResultSink,
        cancel: CancellationToken,
    ) -> Result<(), ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let text = query.text.trim();
        if text.is_empty() {
            return Ok(());
        }

        let (title, subtitle, url, score, provider_priority) = if query.trigger.is_some() {
            let encoded = percent_encode_query(text);
            (
                format!("搜索 “{text}”"),
                "网页搜索 · 回车使用默认浏览器打开".to_owned(),
                format!("https://www.bing.com/search?q={encoded}"),
                0.96,
                0.95,
            )
        } else if let Some(direct) = normalize_direct_url(text) {
            (
                format!("打开 {text}"),
                format!("在默认浏览器中访问 · {direct}"),
                direct,
                0.97,
                0.55,
            )
        } else {
            return Ok(());
        };

        let item_id = ResultItem::make_id(self.id(), &url);
        {
            let mut guard = self
                .urls
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if guard.len() > 32 {
                guard.clear();
            }
            guard.insert(item_id.clone(), url.clone());
        }

        let item = ResultItem {
            id: item_id,
            provider_id: self.id().to_owned(),
            title,
            subtitle: Some(subtitle),
            icon: Some(IconRef::Builtin {
                name: "globe".to_owned(),
            }),
            score,
            completion: None,
            actions: vec![
                Action::new("open", "浏览器打开").with_shortcut("Enter"),
                Action::new("copy_url", "复制链接").with_shortcut("Ctrl+C"),
            ],
            view: ResultView::Inline,
            dedupe_key: None,
            match_indices: Vec::new(),
            provider_priority,
        };
        let _ = sink.push(vec![item]).await;
        Ok(())
    }

    async fn execute(
        &self,
        item_id: &str,
        action_id: &str,
    ) -> Result<ExecuteOutcome, ProviderError> {
        let url = {
            let guard = self
                .urls
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard
                .get(item_id)
                .cloned()
                .or_else(|| item_id.split_once(':').map(|(_, u)| u.to_owned()))
        }
        .ok_or_else(|| ProviderError::ItemNotFound(item_id.to_owned()))?;

        if action_id == "copy_url" {
            copy_text_to_clipboard(&url);
            return Ok(ExecuteOutcome::hide_and_restore());
        }
        shell_open_target(&url)?;
        Ok(ExecuteOutcome::hide_without_restore())
    }
}

/// Registers Glaykuku's real local search engine providers (installed Windows apps, system settings,
/// smart calculator, local files, and direct URL/web search) into `registry`.
pub fn register_real_windows_providers(registry: &ProviderRegistry, frecency: Arc<FrecencyCache>) {
    registry.register(Arc::new(WindowsAppsProvider::new(Arc::clone(&frecency))));
    registry.register(Arc::new(WindowsSettingsProvider::new(Arc::clone(
        &frecency,
    ))));
    registry.register(Arc::new(SmartCalculatorProvider::new()));
    registry.register(Arc::new(LocalFilesProvider::new(frecency)));
    registry.register(Arc::new(WebQuickProvider::new()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn real_windows_apps_and_settings_providers_return_results_fast() {
        let frecency = Arc::new(FrecencyCache::new());
        let apps = WindowsAppsProvider::new(Arc::clone(&frecency));
        apps.warmup().await;

        let (tx, mut rx) = mpsc::channel(8);
        let cancel = CancellationToken::new();
        let sink = ResultSink::new("apps", tx, cancel.clone());
        apps.search(
            &Query::new("jsq", 1),
            &SearchContext::default(),
            sink,
            cancel,
        )
        .await
        .expect("apps search succeeds");
        let batch = rx.recv().await.expect("apps batch received");
        assert!(batch.items.iter().any(|i| i.title == "计算器"));

        let settings = WindowsSettingsProvider::new(frecency);
        let (tx2, mut rx2) = mpsc::channel(8);
        let cancel2 = CancellationToken::new();
        let sink2 = ResultSink::new("commands", tx2, cancel2.clone());
        settings
            .search(
                &Query::new("ly", 2),
                &SearchContext::default(),
                sink2,
                cancel2,
            )
            .await
            .expect("settings search succeeds");
        let batch2 = rx2.recv().await.expect("settings batch received");
        assert!(batch2.items.iter().any(|i| i.title.contains("蓝牙")));
    }

    #[test]
    fn normalizes_direct_urls_and_ignores_plain_words() {
        assert_eq!(
            normalize_direct_url("github.com"),
            Some("https://github.com".to_owned())
        );
        assert_eq!(
            normalize_direct_url("60fps.design"),
            Some("https://60fps.design".to_owned())
        );
        assert_eq!(
            normalize_direct_url("localhost:3000"),
            Some("http://localhost:3000".to_owned())
        );
        assert!(normalize_direct_url("wechat").is_none());
    }

    #[tokio::test]
    async fn real_windows_query_engine_pipeline_handles_pinyin_calc_typo_url_and_web() {
        use gk_core::engine::{QueryEngine, QueryEngineConfig};

        let frecency = Arc::new(FrecencyCache::new());
        let registry = ProviderRegistry::new();
        register_real_windows_providers(&registry, frecency);
        registry.warmup_all().await;

        let engine = QueryEngine::new(QueryEngineConfig {
            local_budget_override: Some(std::time::Duration::from_millis(80)),
            files_budget_override: Some(std::time::Duration::from_millis(120)),
            ..QueryEngineConfig::default()
        });

        let cases: &[(&str, &str)] = &[
            ("jsq", "计算器"),
            ("ly", "蓝牙"),
            ("2+3*4", "14"),
            ("notpead", "记事本"),
            ("github.com", "打开 github.com"),
            ("?今天天气", "搜索 “今天天气”"),
            ("? rust tokio", "搜索 “rust tokio”"),
            ("？上海美食", "搜索 “上海美食”"),
        ];

        for (idx, (raw, expected_substr)) in cases.iter().enumerate() {
            let routed = registry.route_query(raw, u32::try_from(idx + 1).unwrap_or(1), None);
            let (tx, mut rx) = mpsc::unbounded_channel();
            let handle = engine.dispatch(
                routed.query,
                routed.providers,
                routed.trigger_hint,
                SearchContext::default(),
                move |batch| {
                    let _ = tx.send(batch);
                },
            );
            let _ = handle.await;
            let mut final_items = Vec::new();
            while let Ok(frame) = rx.try_recv() {
                final_items = frame.items;
            }
            assert!(
                final_items
                    .iter()
                    .any(|it| it.title.contains(expected_substr)),
                "query '{raw}' expected hit containing '{expected_substr}', got: {:?}",
                final_items
                    .iter()
                    .map(|it| (&it.provider_id, &it.title, it.score))
                    .collect::<Vec<_>>()
            );
        }

        // Verify plain text without `?` does NOT emit a web search result, and `?` alone shows hint.
        let plain_routed = registry.route_query("随机无匹配词xyz", 99, None);
        let (ptx, mut prx) = mpsc::unbounded_channel();
        let _ = engine
            .dispatch(
                plain_routed.query,
                plain_routed.providers,
                plain_routed.trigger_hint,
                SearchContext::default(),
                move |batch| {
                    let _ = ptx.send(batch);
                },
            )
            .await;
        let mut plain_items = Vec::new();
        while let Ok(frame) = prx.try_recv() {
            plain_items = frame.items;
        }
        assert!(
            !plain_items.iter().any(|it| it.provider_id == "web"),
            "non-? query must not emit web search results"
        );

        let hint_routed = registry.route_query("?", 100, None);
        assert_eq!(hint_routed.trigger_hint.as_deref(), Some("bar.hint.web"));

        // Verify installed apps rank ahead of system settings on shared keywords (e.g. "calc").
        let app_first = registry.route_query("calc", 101, None);
        let (atx, mut arx) = mpsc::unbounded_channel();
        let _ = engine
            .dispatch(
                app_first.query,
                app_first.providers,
                app_first.trigger_hint,
                SearchContext::default(),
                move |batch| {
                    let _ = atx.send(batch);
                },
            )
            .await;
        let mut app_items = Vec::new();
        while let Ok(frame) = arx.try_recv() {
            app_items = frame.items;
        }
        assert_eq!(
            app_items.first().map(|i| i.provider_id.as_str()),
            Some("apps"),
            "app candidate should rank #1 before settings/files"
        );
    }
}
