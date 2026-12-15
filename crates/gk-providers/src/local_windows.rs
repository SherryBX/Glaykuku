//! Real local Windows search providers powered by [`gk_core::search_index::SearchIndex`].
//!
//! Includes:
//! - [`WindowsAppsProvider`]: indexes real Start Menu `.lnk`/`.url`/`.appref-ms`, Desktop shortcuts,
//!   and whitelisted Windows system tools with bilingual Chinese/English aliases & launches via shell.
//! - [`WindowsSettingsProvider`]: indexes 45+ real Windows 11 `ms-settings:` pages & system actions.
//! - [`LocalFilesProvider`]: bounded high-speed background indexer over Desktop, Documents,
//!   Downloads, and Pictures so real local files and folders are searchable instantly.
//! - [`WebQuickProvider`]: direct URL/domain opener and `? <query>` web search trigger.

use std::collections::HashMap;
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

/// Launches a file, shortcut, executable, `shell:AppsFolder\` AUMID, or URI via Windows shell.
pub fn shell_open_target(target: &str) -> Result<(), ProviderError> {
    #[cfg(windows)]
    {
        if target.starts_with("shell:") {
            let mut cmd = Command::new("explorer.exe");
            cmd.arg(target)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            cmd.spawn().map_err(|err| {
                ProviderError::ExecutionFailed(format!("failed to launch '{target}': {err}"))
            })?;
            return Ok(());
        }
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

/// Platform-discovered application record injected from OS-native catalog scanners
/// (e.g. Win32 `FOLDERID_AppsFolder`, Registry `App Paths`, and `Uninstall` entries).
#[derive(Debug, Clone)]
pub struct DiscoveredApp {
    pub title: String,
    pub subtitle: String,
    pub launch_target: String,
    pub reveal_path: Option<String>,
    pub icon_path: Option<String>,
    pub aliases: Vec<String>,
    pub keywords: Vec<String>,
    pub priority: f32,
    pub can_elevate: bool,
}

/// Platform-agnostic hook supplying OS-specific application catalogs to [`WindowsAppsProvider`].
pub trait AppCatalogScanner: Send + Sync {
    /// Enumerates additional installed applications (UWP/MSIX, Registry App Paths, Uninstall, etc.).
    fn scan_extra_apps(&self) -> Vec<DiscoveredApp>;

    /// Optionally resolves the underlying executable target path of a `.lnk` shortcut for better
    /// keyword matching (e.g. `cloudmusic.exe` -> `网易云音乐`) and icon extraction.
    fn resolve_shortcut_target(&self, _lnk_path: &Path) -> Option<String> {
        None
    }

    /// Resolves a `.lnk` shortcut's target path together with whether it carries custom CLI
    /// arguments (shortcuts with arguments stay distinct from the bare target executable).
    fn resolve_shortcut_info(&self, lnk_path: &Path) -> Option<(String, bool)> {
        self.resolve_shortcut_target(lnk_path).map(|t| (t, false))
    }
}

#[derive(Debug, Clone)]
struct AppEntry {
    key: String,
    title: String,
    subtitle: String,
    launch_target: String,
    reveal_path: Option<String>,
    icon_path: Option<String>,
    icon_name: &'static str,
    can_elevate: bool,
}

/// Real installed Windows applications provider backed by [`SearchIndex`].
pub struct WindowsAppsProvider {
    index: RwLock<Arc<SearchIndex<AppEntry>>>,
    by_key: RwLock<HashMap<String, AppEntry>>,
    full_indexed: AtomicBool,
    indexing: AtomicBool,
    scanner: Option<Arc<dyn AppCatalogScanner>>,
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
    /// Creates a new real Windows applications provider with fast initial built-in seed.
    #[must_use]
    pub fn new(frecency: Arc<FrecencyCache>) -> Self {
        Self::new_with_scanner(frecency, None)
    }

    /// Creates a new real Windows applications provider wired to a platform [`AppCatalogScanner`].
    #[must_use]
    pub fn new_with_scanner(
        frecency: Arc<FrecencyCache>,
        scanner: Option<Arc<dyn AppCatalogScanner>>,
    ) -> Self {
        // Seed synchronously with instant built-in tools + Taskbar Pinned (<3ms) so the very first
        // keystroke after startup never blocks or times out while full warmup runs in background.
        let seed = Arc::new(build_seed_apps_index());
        let mut map = HashMap::with_capacity(seed.len());
        for doc in seed.docs() {
            map.insert(doc.payload.key.clone(), doc.payload.clone());
        }
        Self {
            index: RwLock::new(seed),
            by_key: RwLock::new(map),
            full_indexed: AtomicBool::new(false),
            indexing: AtomicBool::new(false),
            scanner,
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
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Arc::clone(&built);
        self.full_indexed.store(true, Ordering::Release);
        tracing::info!(
            apps_indexed = built.len(),
            "WindowsAppsProvider full index ready"
        );
        built
    }

    /// Forces a fresh background re-scan of all installed Windows application sources.
    pub async fn refresh_index(&self) {
        if self.indexing.swap(true, Ordering::AcqRel) {
            return;
        }
        let scanner = self.scanner.clone();
        let built =
            tokio::task::spawn_blocking(move || build_windows_apps_index(scanner.as_deref())).await;
        if let Ok(idx) = built {
            let _ = self.store_index(Arc::new(idx));
        }
        self.indexing.store(false, Ordering::Release);
    }

    fn current_index(&self) -> Arc<SearchIndex<AppEntry>> {
        Arc::clone(
            &self
                .index
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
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
        if self.full_indexed.load(Ordering::Acquire) {
            return;
        }
        self.refresh_index().await;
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
        let index = self.current_index();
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
                let (mut exact, mut prefix) = detect_exact_and_prefix(q_text, &app.title);
                for alias in &hit.doc.aliases {
                    let (a_exact, a_prefix) = detect_exact_and_prefix(q_text, &alias.title);
                    exact |= a_exact;
                    prefix |= a_prefix;
                }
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

                let icon = match &app.icon_path {
                    Some(path) => Some(IconRef::File { path: path.clone() }),
                    None => Some(IconRef::Builtin {
                        name: app.icon_name.to_owned(),
                    }),
                };

                ResultItem {
                    id: item_id,
                    provider_id: self.id().to_owned(),
                    title: app.title.clone(),
                    subtitle: Some(app.subtitle.clone()),
                    icon,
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

fn infer_app_metadata(
    name: &str,
    extra_keywords: &[String],
) -> (&'static str, Vec<String>, Vec<String>, Option<&'static str>) {
    let l = name.to_lowercase();
    let has_kw = |needle: &str| {
        extra_keywords
            .iter()
            .any(|k| k.eq_ignore_ascii_case(needle) || k.to_lowercase().contains(needle))
    };
    let mut aliases: Vec<String> = Vec::new();
    let mut kw: Vec<String> = Vec::new();
    let mut localized_label: Option<&'static str> = None;

    let icon = if l.contains("visual studio code") || l == "code" {
        aliases.extend([
            "vscode".to_owned(),
            "vsc".to_owned(),
            "代码编辑器".to_owned(),
        ]);
        kw.extend(["editor".to_owned(), "ide".to_owned()]);
        "code"
    } else if l.contains("微信开发者工具")
        || l.contains("wechat devtools")
        || l.contains("wechatwebdevtools")
    {
        aliases.extend([
            "wxkfz".to_owned(),
            "devtools".to_owned(),
            "小程序".to_owned(),
        ]);
        kw.extend(["ide".to_owned(), "dev".to_owned(), "miniprogram".to_owned()]);
        "code"
    } else if l.contains("企业微信")
        || l.contains("wxwork")
        || l.contains("wecom")
        || has_kw("wxwork")
    {
        aliases.extend([
            "企业微信".to_owned(),
            "企微".to_owned(),
            "wxwork".to_owned(),
            "wecom".to_owned(),
            "qywx".to_owned(),
        ]);
        kw.push("chat".to_owned());
        "message"
    } else if l == "weixin"
        || l == "wechat"
        || l == "微信"
        || l.contains("weixin")
        || l.contains("wechat")
        || has_kw("weixin")
        || has_kw("wechat")
    {
        aliases.extend([
            "微信".to_owned(),
            "WeChat".to_owned(),
            "Weixin".to_owned(),
            "wx".to_owned(),
        ]);
        kw.push("chat".to_owned());
        if l == "weixin" || l == "wechat" {
            localized_label = Some("微信");
        }
        "message"
    } else if l.contains("antigravity") {
        aliases.extend(["agy".to_owned(), "ag".to_owned()]);
        kw.extend(["ide".to_owned(), "ai".to_owned(), "code".to_owned()]);
        "code"
    } else if l.contains("webstorm") {
        aliases.extend(["ws".to_owned(), "jetbrains".to_owned()]);
        kw.extend(["ide".to_owned(), "js".to_owned(), "ts".to_owned()]);
        "code"
    } else if l.contains("intellij") {
        aliases.extend(["idea".to_owned(), "jetbrains".to_owned()]);
        kw.extend(["ide".to_owned(), "java".to_owned()]);
        "code"
    } else if l.contains("pycharm") {
        aliases.extend(["pc".to_owned(), "jetbrains".to_owned()]);
        kw.extend(["ide".to_owned(), "python".to_owned()]);
        "code"
    } else if l.contains("cursor")
        || l.contains("trae")
        || l.contains("windsurf")
        || l.contains("android studio")
        || l.contains("clion")
        || l.contains("goland")
        || l.contains("rustrover")
        || l.contains("rider")
        || l.contains("visual studio")
        || l.contains("zcode")
    {
        kw.extend(["ide".to_owned(), "code".to_owned(), "dev".to_owned()]);
        "code"
    } else if l.contains("chrome") {
        aliases.extend([
            "谷歌浏览器".to_owned(),
            "谷歌".to_owned(),
            "浏览器".to_owned(),
        ]);
        kw.push("browser".to_owned());
        "globe"
    } else if l.contains("edge") {
        aliases.extend([
            "msedge".to_owned(),
            "微软浏览器".to_owned(),
            "浏览器".to_owned(),
        ]);
        kw.push("browser".to_owned());
        "globe"
    } else if l.contains("helium") {
        aliases.extend(["氦浏览器".to_owned(), "浏览器".to_owned()]);
        kw.push("browser".to_owned());
        "globe"
    } else if l.contains("qq浏览器") || l.contains("qqbrowser") || has_kw("qqbrowser") {
        aliases.extend([
            "QQ浏览器".to_owned(),
            "qqllq".to_owned(),
            "qqbrowser".to_owned(),
            "浏览器".to_owned(),
        ]);
        kw.push("browser".to_owned());
        "globe"
    } else if l.contains("firefox")
        || l.contains("brave")
        || l.contains("arc")
        || l.contains("浏览器")
    {
        if l.contains("firefox") {
            aliases.extend(["火狐".to_owned(), "ff".to_owned()]);
        }
        kw.push("browser".to_owned());
        "globe"
    } else if (l == "qq"
        || l == "qqxin"
        || l == "qqnt"
        || l == "腾讯qq"
        || l == "qqsclauncher"
        || has_kw("qq")
        || has_kw("qqsclauncher"))
        && !l.contains("音乐")
        && !l.contains("music")
        && !l.contains("浏览器")
        && !l.contains("browser")
        && !l.contains("游戏")
        && !l.contains("game")
        && !l.contains("邮箱")
        && !l.contains("mail")
        && !l.contains("拼音")
        && !l.contains("输入法")
        && !l.contains("影音")
        && !l.contains("听歌识曲")
    {
        aliases.extend([
            "QQ".to_owned(),
            "腾讯QQ".to_owned(),
            "扣扣".to_owned(),
            "koukou".to_owned(),
            "txqq".to_owned(),
            "聊天".to_owned(),
        ]);
        kw.push("chat".to_owned());
        if l == "qqxin" || l == "qqnt" || l == "qqsclauncher" {
            localized_label = Some("QQ");
        }
        "message"
    } else if l == "tim" || l == "腾讯tim" || has_kw("tim") {
        aliases.extend([
            "TIM".to_owned(),
            "腾讯TIM".to_owned(),
            "办公QQ".to_owned(),
            "QQ办公版".to_owned(),
        ]);
        kw.push("chat".to_owned());
        "message"
    } else if l.contains("feishu") || l.contains("飞书") || l.contains("lark") || has_kw("feishu")
    {
        aliases.extend([
            "飞书".to_owned(),
            "Feishu".to_owned(),
            "fs".to_owned(),
            "lark".to_owned(),
        ]);
        "message"
    } else if l.contains("dingtalk") || l.contains("钉钉") || has_kw("dingtalk") {
        aliases.extend(["钉钉".to_owned(), "DingTalk".to_owned(), "dd".to_owned()]);
        if !l.contains("钉钉") {
            localized_label = Some("钉钉");
        }
        "message"
    } else if l.contains("telegram") || l.contains("discord") || l.contains("slack") {
        if l.contains("telegram") {
            aliases.extend(["tg".to_owned(), "电报".to_owned()]);
        }
        if l.contains("discord") {
            aliases.push("dc".to_owned());
        }
        "message"
    } else if l.contains("cherry studio")
        || l.contains("grok")
        || l.contains("workbuddy")
        || l.contains("kiro")
    {
        kw.extend(["ai".to_owned(), "chat".to_owned(), "llm".to_owned()]);
        "ai"
    } else if l.contains("clash")
        || l.contains("flclash")
        || l.contains("bettbox")
        || l.contains("v2ray")
        || l.contains("mihomo")
    {
        aliases.extend(["代理".to_owned(), "vpn".to_owned(), "proxy".to_owned()]);
        "zap"
    } else if l.contains("music")
        || l.contains("音乐")
        || l.contains("spotify")
        || l.contains("网易云")
        || l.contains("listen1")
        || l.contains("酷狗")
    {
        if l.contains("网易云")
            || l.contains("netease")
            || l.contains("cloudmusic")
            || has_kw("cloudmusic")
        {
            aliases.extend([
                "网易云音乐".to_owned(),
                "网易云".to_owned(),
                "wyy".to_owned(),
                "cloudmusic".to_owned(),
            ]);
        }
        if l.contains("qq音乐") || l.contains("qqmusic") || has_kw("qqmusic") {
            aliases.extend(["QQ音乐".to_owned(), "qqyy".to_owned(), "qqmusic".to_owned()]);
        }
        "music"
    } else if l.contains("会议")
        || l.contains("meeting")
        || l.contains("wemeet")
        || l.contains("zoom")
        || l.contains("obs")
        || l.contains("potplayer")
        || l.contains("vlc")
        || l.contains("哔哩")
        || l.contains("bilibili")
        || l.contains("抖音")
        || l.contains("douyin")
        || l.contains("premiere")
        || l.contains("after effects")
        || l.contains("afterfx")
        || l.contains("audition")
    {
        if l.contains("抖音") || l.contains("douyin") {
            aliases.extend(["抖音".to_owned(), "dy".to_owned(), "douyin".to_owned()]);
        }
        if l.contains("哔哩") || l.contains("bilibili") {
            aliases.extend(["b站".to_owned(), "bz".to_owned(), "bilibili".to_owned()]);
        }
        if l.contains("腾讯会议") || l.contains("wemeet") {
            aliases.extend(["txhy".to_owned(), "wemeet".to_owned()]);
        }
        if l.contains("premiere") {
            aliases.push("pr".to_owned());
        }
        if l.contains("after effects") || l.contains("afterfx") {
            aliases.push("ae".to_owned());
        }
        if l.contains("audition") {
            aliases.push("au".to_owned());
        }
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
        || l.contains("picgo")
        || l.contains("画图")
    {
        if l.contains("photoshop") {
            aliases.push("ps".to_owned());
        }
        "image"
    } else if l.contains("figma")
        || l.contains("blender")
        || l.contains("剪映")
        || l.contains("xmind")
    {
        if l.contains("xmind") {
            aliases.push("思维导图".to_owned());
        }
        "pen-tool"
    } else if l.contains("obsidian")
        || l.contains("notion")
        || l.contains("typora")
        || l.contains("todoist")
        || l.contains("word")
        || l.contains("excel")
        || l.contains("powerpoint")
        || l.contains("wps")
        || l.contains("记事本")
        || l.contains("notepad")
        || l.contains("便笺")
    {
        if l.contains("obsidian") {
            aliases.extend(["ob".to_owned(), "笔记".to_owned()]);
        }
        if l.contains("notion") {
            aliases.push("笔记".to_owned());
        }
        "book"
    } else if l.contains("docker")
        || l.contains("steam")
        || l.contains("epic")
        || l.contains("battle.net")
        || l.contains("战网")
        || l.contains("5e")
        || l.contains("7-zip")
        || l.contains("7z")
        || l.contains("bandizip")
        || l.contains("winrar")
        || l.contains("网盘")
        || l.contains("云盘")
        || l.contains("utools")
    {
        if l.contains("7-zip") || l.contains("7z") {
            aliases.extend(["7z".to_owned(), "压缩".to_owned()]);
        }
        if l.contains("utools") {
            aliases.push("ut".to_owned());
        }
        if l.contains("百度网盘") || l.contains("baidunetdisk") || has_kw("baidunetdisk") {
            aliases.extend([
                "百度网盘".to_owned(),
                "网盘".to_owned(),
                "bdwp".to_owned(),
                "baidu".to_owned(),
            ]);
        }
        if l.contains("夸克") || l.contains("quark") || has_kw("quark") {
            aliases.extend(["夸克网盘".to_owned(), "夸克".to_owned(), "kkwp".to_owned()]);
        }
        if l.contains("战网") || l.contains("battle.net") {
            aliases.extend(["battlenet".to_owned(), "暴雪".to_owned()]);
        }
        "box"
    } else if l.contains("火绒") || l.contains("huorong") || l.contains("电脑管家") {
        if l.contains("火绒") {
            aliases.extend(["hr".to_owned(), "huorong".to_owned(), "杀毒".to_owned()]);
        }
        "activity"
    } else if l.contains("计算器") || l.contains("calc") {
        "calculator"
    } else if l.contains("截图") || l.contains("snip") || l.contains("pixpin") {
        "scissors"
    } else if l.contains("设置") || l.contains("settings") || l.contains("控制面板") {
        "settings"
    } else if l.contains("任务管理器") || l.contains("taskmgr") {
        "activity"
    } else if l.contains("资源管理器") || l.contains("explorer") || l.contains("everything") {
        if l.contains("everything") {
            aliases.extend(["ev".to_owned(), "文件搜索".to_owned()]);
        }
        "folder"
    } else {
        "spark"
    };

    (icon, aliases, kw, localized_label)
}

/// Filters out uninstallers, help docs, web links, updaters, and internal helper executables.
#[must_use]
pub fn should_skip_app_name(name: &str) -> bool {
    let l = name.trim().to_lowercase();
    if l.is_empty() {
        return true;
    }
    l.contains("uninstall")
        || l.contains("卸载")
        || l.contains("readme")
        || l.contains("license")
        || l.contains("documentation")
        || l.contains("website")
        || l.contains("help")
        || l.contains("帮助")
        || l.contains("参考文档")
        || l.contains("发布提示")
        || l.contains("官方网站")
        || l.contains("官网")
        || l.contains("检查更新")
        || l.contains("更新日志")
        || l.contains("release notes")
        || l.contains("changelog")
        || l.contains("manual")
        || l.contains("用户手册")
        || l.contains("使用说明")
        || l.starts_with("visit ")
        || l.starts_with("访问 ")
        || l.starts_with("关于 ")
        || l.starts_with("about ")
        || l.ends_with(" 日志")
        || l.ends_with("日志")
        || l.contains("driver")
        || l.contains("redistributable")
        || l.contains("runtime")
        || l.contains("remove only")
        || l.contains("sdk")
}

/// Filters out helper/updater/uninstaller `.exe` stems when scanning program folders & registry.
#[must_use]
pub fn should_skip_exe_stem(stem: &str) -> bool {
    let l = stem.trim().to_lowercase();
    l.is_empty()
        || l.starts_with("unins")
        || l.contains("uninstall")
        || l.contains("updater")
        || l.contains("update")
        || l.contains("elevate")
        || l.contains("crash")
        || l.contains("helper")
        || l.contains("setup")
        || l.contains("install")
        || l.contains("squirrel")
        || l.contains("maintenancetool")
        || l.contains("reporter")
        || l.contains("daemon")
        || l.contains("service")
        || l.contains("broker")
        || l.contains("agent")
        || matches!(
            l.as_str(),
            "msiexec" | "rundll32" | "regsvr32" | "node" | "rg" | "esbuild" | "pythonw"
        )
}

/// Cleans noisy shortcut suffixes (` - 快捷方式`, ` - Shortcut`, `(1)`, redundant long promotional tails).
#[must_use]
pub fn clean_app_title(raw: &str) -> String {
    let mut s = raw.trim().to_owned();
    for suffix in [" - 快捷方式", " - Shortcut", " (1)", "(1)", " (2)", "(2)"] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            let trimmed = stripped.trim();
            if !trimmed.is_empty() {
                s = trimmed.to_owned();
            }
        }
    }
    // Trim promotional parenthetical tails like "百度网盘-双击即可运行（先用手机转存...）"
    if let Some(idx) = s.find("（") {
        let head = s[..idx].trim().trim_end_matches('-').trim();
        if head.chars().count() >= 2 {
            s = head.to_owned();
        }
    }
    if let Some(idx) = s.find("-双击即可运行") {
        let head = s[..idx].trim();
        if head.chars().count() >= 2 {
            s = head.to_owned();
        }
    }
    s
}

/// Strips trailing version suffixes from Uninstall DisplayName (e.g. `"PicGo 2.3.1"` -> `"PicGo"`).
#[must_use]
pub fn strip_trailing_version(name: &str) -> String {
    let mut parts: Vec<&str> = name.split_whitespace().collect();
    while parts.len() >= 2 {
        let last = parts[parts.len() - 1];
        let is_ver = last
            .trim_start_matches('v')
            .trim_start_matches('V')
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
            && (last.contains('.') || last.contains('+'));
        let is_ver_label = last == "版本"
            || last.eq_ignore_ascii_case("64bit")
            || last.eq_ignore_ascii_case("x64");
        if is_ver || is_ver_label {
            parts.pop();
        } else {
            break;
        }
    }
    parts.join(" ")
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
            if matches!(ext.as_deref(), Some("lnk" | "appref-ms")) {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    let clean = clean_app_title(stem);
                    if !clean.is_empty() && !should_skip_app_name(&clean) {
                        out.push((clean, path));
                    }
                }
            }
        }
    }
}

fn walk_local_programs_exes(dir: &Path, depth: usize, out: &mut Vec<(String, PathBuf)>) {
    if depth > 2 {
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
            let dir_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_lowercase();
            if matches!(
                dir_name.as_str(),
                "resources" | "locales" | "tools" | "bin" | "lib" | "node_modules" | "cache"
            ) {
                continue;
            }
            walk_local_programs_exes(&path, depth + 1, out);
        } else if ft.is_file()
            && path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                let clean = clean_app_title(stem);
                if !should_skip_exe_stem(&clean) && !should_skip_app_name(&clean) {
                    out.push((clean, path));
                }
            }
        }
    }
}

/// Normalizes a Windows executable path for cross-source deduplication
/// (lowercased, `/` -> `\`, redundant internal `\\` collapsed while keeping UNC `\\server\...`).
fn normalize_exe_key(path: &str) -> Option<String> {
    let trimmed = path.trim().trim_matches('"');
    if !trimmed.to_ascii_lowercase().ends_with(".exe") {
        return None;
    }
    let replaced = trimmed.replace('/', "\\");
    let is_unc = replaced.starts_with("\\\\");
    let body = if is_unc { &replaced[2..] } else { &replaced };
    let mut out = String::with_capacity(replaced.len());
    if is_unc {
        out.push_str("\\\\");
    }
    let mut prev_sep = false;
    for ch in body.chars() {
        if ch == '\\' {
            if !prev_sep {
                out.push('\\');
                prev_sep = true;
            }
        } else {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_sep = false;
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn should_replace_title(
    current: &str,
    candidate: &str,
    current_priority: f32,
    candidate_priority: f32,
) -> bool {
    if current.eq_ignore_ascii_case(candidate) {
        return false;
    }
    if candidate_priority > current_priority + 0.001 {
        return true;
    }
    if current_priority > candidate_priority + 0.001 {
        return false;
    }
    let cur_lower = current.to_lowercase();
    let cand_lower = candidate.to_lowercase();
    // Drop noisy `.exe` suffix in favor of clean display title (e.g. "claude.exe" -> "Claude").
    if cur_lower.ends_with(".exe") && !cand_lower.ends_with(".exe") {
        return true;
    }
    // Prefer canonical shorter base name when current is just a suffix variant (e.g. "QQxin" -> "QQ").
    if cand_lower.chars().count() >= 2
        && cur_lower.starts_with(&cand_lower)
        && !cur_lower.contains(' ')
        && cand_lower.len() < cur_lower.len()
    {
        return true;
    }
    false
}

struct MergedAppBuilder {
    title: String,
    subtitle: String,
    launch_target: String,
    canonical_exe: Option<String>,
    reveal_path: Option<String>,
    icon_path: Option<String>,
    aliases: Vec<String>,
    keywords: Vec<String>,
    priority: f32,
    can_elevate: bool,
}

impl MergedAppBuilder {
    fn merge_from(&mut self, other: Self) {
        let replace_title =
            should_replace_title(&self.title, &other.title, self.priority, other.priority);
        if replace_title {
            let old_title = std::mem::replace(&mut self.title, other.title);
            if !old_title.eq_ignore_ascii_case(&self.title)
                && !self
                    .aliases
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(&old_title))
            {
                self.aliases.push(old_title);
            }
        } else if !other.title.eq_ignore_ascii_case(&self.title)
            && !self
                .aliases
                .iter()
                .any(|x| x.eq_ignore_ascii_case(&other.title))
        {
            self.aliases.push(other.title);
        }

        if other.priority > self.priority {
            self.priority = other.priority;
            self.subtitle = other.subtitle;
            if !other.launch_target.is_empty() {
                self.launch_target = other.launch_target;
            }
        }
        if self.canonical_exe.is_none() && other.canonical_exe.is_some() {
            self.canonical_exe = other.canonical_exe;
        }
        if self.icon_path.is_none() && other.icon_path.is_some() {
            self.icon_path = other.icon_path;
        }
        if self.reveal_path.is_none() && other.reveal_path.is_some() {
            self.reveal_path = other.reveal_path;
        }
        for a in other.aliases {
            if !a.eq_ignore_ascii_case(&self.title)
                && !self.aliases.iter().any(|x| x.eq_ignore_ascii_case(&a))
            {
                self.aliases.push(a);
            }
        }
        for k in other.keywords {
            if !self.keywords.iter().any(|x| x.eq_ignore_ascii_case(&k)) {
                self.keywords.push(k);
            }
        }
    }
}

fn push_merged_app(
    entries: &mut Vec<MergedAppBuilder>,
    by_title: &mut HashMap<String, usize>,
    by_target: &mut HashMap<String, usize>,
    by_exe: &mut HashMap<String, usize>,
    candidate: MergedAppBuilder,
) {
    let title_key = candidate.title.to_lowercase();
    let target_key = candidate.launch_target.to_lowercase();
    let exe_key = candidate.canonical_exe.clone();
    if let Some(&idx) = by_title
        .get(&title_key)
        .or_else(|| by_target.get(&target_key))
        .or_else(|| exe_key.as_ref().and_then(|k| by_exe.get(k)))
    {
        entries[idx].merge_from(candidate);
        let winner_title_key = entries[idx].title.to_lowercase();
        by_title.entry(title_key).or_insert(idx);
        by_title.entry(winner_title_key).or_insert(idx);
        if !target_key.is_empty() {
            by_target.entry(target_key).or_insert(idx);
        }
        if let Some(ek) = exe_key {
            by_exe.entry(ek).or_insert(idx);
        }
        return;
    }
    let idx = entries.len();
    by_title.insert(title_key, idx);
    if !target_key.is_empty() {
        by_target.insert(target_key, idx);
    }
    if let Some(ek) = exe_key {
        by_exe.insert(ek, idx);
    }
    entries.push(candidate);
}

fn add_builtin_system_tools(
    entries: &mut Vec<MergedAppBuilder>,
    by_title: &mut HashMap<String, usize>,
    by_target: &mut HashMap<String, usize>,
    by_exe: &mut HashMap<String, usize>,
) {
    type SystemToolSpec<'a> = (
        &'a str,
        &'a str,
        &'a str,
        &'a [&'a str],
        &'a [&'a str],
        &'static str,
    );

    let system_tools: &[SystemToolSpec<'_>] = &[
        (
            "wt",
            "Windows Terminal",
            "系统工具",
            &["终端", "命令行"],
            &["wt", "terminal", "shell", "cmd"],
            "terminal",
        ),
        (
            "pwsh",
            "PowerShell",
            "系统工具",
            &["命令行", "终端"],
            &["pwsh", "powershell", "ps"],
            "terminal",
        ),
        (
            "cmd",
            "命令提示符",
            "系统工具",
            &["Command Prompt", "cmd"],
            &["cmd", "terminal", "dos"],
            "terminal",
        ),
        (
            "calc",
            "计算器",
            "系统工具",
            &["Calculator", "jsq"],
            &["calc", "math"],
            "calculator",
        ),
        (
            "notepad",
            "记事本",
            "系统工具",
            &["Notepad", "jsb"],
            &["notepad", "text", "txt"],
            "file-text",
        ),
        (
            "taskmgr",
            "任务管理器",
            "系统工具",
            &["Task Manager", "rwglq"],
            &["taskmgr", "process", "cpu", "memory"],
            "activity",
        ),
        (
            "snipping",
            "截图工具",
            "系统工具",
            &["Snipping Tool", "jt"],
            &["screenshot", "snip", "capture"],
            "scissors",
        ),
        (
            "explorer",
            "文件资源管理器",
            "系统工具",
            &["File Explorer", "zyglq"],
            &["explorer", "files", "folder"],
            "folder",
        ),
        (
            "mspaint",
            "画图",
            "系统工具",
            &["Paint", "ht"],
            &["mspaint", "draw", "image"],
            "image",
        ),
        (
            "mstsc",
            "远程桌面连接",
            "系统工具",
            &["Remote Desktop", "rdp"],
            &["mstsc", "rdp", "remote"],
            "globe",
        ),
        (
            "regedit",
            "注册表编辑器",
            "系统工具",
            &["Registry Editor", "zcb"],
            &["regedit", "registry"],
            "wrench",
        ),
        (
            "control",
            "控制面板",
            "系统工具",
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

    for &(id, title, sub, aliases, keywords, _icon_name) in system_tools {
        let target = tool_targets.get(id).copied().unwrap_or(id);
        push_merged_app(
            entries,
            by_title,
            by_target,
            by_exe,
            MergedAppBuilder {
                title: title.to_owned(),
                subtitle: sub.to_owned(),
                launch_target: target.to_owned(),
                canonical_exe: None,
                reveal_path: None,
                icon_path: None,
                aliases: aliases.iter().map(|s| (*s).to_owned()).collect(),
                keywords: keywords.iter().map(|s| (*s).to_owned()).collect(),
                priority: 0.92,
                can_elevate: !target.starts_with("ms-"),
            },
        );
    }
}

fn finalize_merged_apps(entries: Vec<MergedAppBuilder>) -> SearchIndex<AppEntry> {
    let mut docs = Vec::with_capacity(entries.len());
    for (i, item) in entries.into_iter().enumerate() {
        let (icon_name, mut meta_aliases, mut meta_kw, localized_label) =
            infer_app_metadata(&item.title, &item.keywords);
        for a in item.aliases {
            if !meta_aliases.iter().any(|x| x.eq_ignore_ascii_case(&a)) {
                meta_aliases.push(a);
            }
        }
        for k in item.keywords {
            if !meta_kw.iter().any(|x| x.eq_ignore_ascii_case(&k)) {
                meta_kw.push(k);
            }
        }
        let subtitle = match localized_label {
            Some(label) => format!("{label} · {}", item.subtitle),
            None => item.subtitle,
        };
        let title_copy = item.title.clone();
        let entry = AppEntry {
            key: format!("app_{i}"),
            title: item.title,
            subtitle,
            launch_target: item.launch_target,
            reveal_path: item.reveal_path,
            icon_path: item.icon_path,
            icon_name,
            can_elevate: item.can_elevate,
        };
        // Pass empty searchable subtitle so generic labels ("应用") never trigger false-positive matches.
        docs.push(IndexedDocument::new(
            entry,
            title_copy,
            "",
            meta_aliases,
            meta_kw,
            item.priority,
        ));
    }
    SearchIndex::from_docs(docs)
}

/// Fast synchronous seed (<3ms): Taskbar Pinned + Built-in system tools so instant keystrokes never block.
fn build_seed_apps_index() -> SearchIndex<AppEntry> {
    let mut entries = Vec::new();
    let mut by_title = HashMap::new();
    let mut by_target = HashMap::new();
    let mut by_exe = HashMap::new();

    if let Ok(app_data) = std::env::var("APPDATA") {
        let taskbar = PathBuf::from(app_data)
            .join("Microsoft")
            .join("Internet Explorer")
            .join("Quick Launch")
            .join("User Pinned")
            .join("TaskBar");
        if taskbar.exists() {
            let mut found = Vec::new();
            walk_shortcuts(&taskbar, 0, &mut found);
            for (name, path) in found {
                let path_str = path.to_string_lossy().into_owned();
                push_merged_app(
                    &mut entries,
                    &mut by_title,
                    &mut by_target,
                    &mut by_exe,
                    MergedAppBuilder {
                        title: name,
                        subtitle: "固定应用".to_owned(),
                        launch_target: path_str.clone(),
                        canonical_exe: None,
                        reveal_path: Some(path_str.clone()),
                        icon_path: Some(path_str),
                        aliases: Vec::new(),
                        keywords: Vec::new(),
                        priority: 1.0,
                        can_elevate: true,
                    },
                );
            }
        }
    }

    add_builtin_system_tools(&mut entries, &mut by_title, &mut by_target, &mut by_exe);
    finalize_merged_apps(entries)
}

fn build_windows_apps_index(scanner: Option<&dyn AppCatalogScanner>) -> SearchIndex<AppEntry> {
    let mut entries: Vec<MergedAppBuilder> = Vec::new();
    let mut by_title: HashMap<String, usize> = HashMap::new();
    let mut by_target: HashMap<String, usize> = HashMap::new();
    let mut by_exe: HashMap<String, usize> = HashMap::new();

    // 1. Taskbar Pinned (highest priority — daily favorites) + Start Menu + Desktop
    let mut shortcut_roots: Vec<(PathBuf, &str, f32)> = Vec::new();
    if let Ok(app_data) = std::env::var("APPDATA") {
        shortcut_roots.push((
            PathBuf::from(&app_data)
                .join("Microsoft")
                .join("Internet Explorer")
                .join("Quick Launch")
                .join("User Pinned")
                .join("TaskBar"),
            "固定应用",
            1.0,
        ));
        shortcut_roots.push((
            PathBuf::from(app_data)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
            "应用",
            0.98,
        ));
    }
    if let Ok(program_data) = std::env::var("ProgramData") {
        shortcut_roots.push((
            PathBuf::from(program_data)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
            "应用",
            0.98,
        ));
    }
    if let Ok(user_profile) = std::env::var("USERPROFILE") {
        shortcut_roots.push((
            PathBuf::from(user_profile).join("Desktop"),
            "桌面应用",
            0.97,
        ));
    }
    shortcut_roots.push((PathBuf::from(r"C:\Users\Public\Desktop"), "桌面应用", 0.96));

    for (root, source_label, priority) in shortcut_roots {
        if !root.exists() {
            continue;
        }
        let mut found = Vec::new();
        walk_shortcuts(&root, 0, &mut found);
        for (name, path) in found {
            let path_str = path.to_string_lossy().into_owned();
            let mut keywords = Vec::new();
            let mut icon_path = Some(path_str.clone());
            let mut canonical_exe: Option<String> = None;
            if let Some(sc) = scanner {
                if let Some((resolved, has_args)) = sc.resolve_shortcut_info(&path) {
                    let resolved_path = Path::new(&resolved);
                    if let Some(stem) = resolved_path.file_stem().and_then(|s| s.to_str()) {
                        if !should_skip_exe_stem(stem) {
                            keywords.push(stem.to_lowercase());
                        }
                    }
                    if resolved_path.exists()
                        && resolved_path
                            .extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                    {
                        if !has_args {
                            canonical_exe = normalize_exe_key(&resolved);
                        }
                        icon_path = Some(resolved);
                    }
                }
            }
            push_merged_app(
                &mut entries,
                &mut by_title,
                &mut by_target,
                &mut by_exe,
                MergedAppBuilder {
                    title: name,
                    subtitle: source_label.to_owned(),
                    launch_target: path_str.clone(),
                    canonical_exe,
                    reveal_path: Some(path_str),
                    icon_path,
                    aliases: Vec::new(),
                    keywords,
                    priority,
                    can_elevate: true,
                },
            );
        }
    }

    // 2. Per-user `%LOCALAPPDATA%\Programs` top-level executables (Antigravity, Notion, uTools, Xmind, VS Code, Cursor...)
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let programs_dir = PathBuf::from(local_app_data).join("Programs");
        if programs_dir.exists() {
            let mut found_exes = Vec::new();
            walk_local_programs_exes(&programs_dir, 0, &mut found_exes);
            for (name, path) in found_exes {
                let path_str = path.to_string_lossy().into_owned();
                let canonical_exe = normalize_exe_key(&path_str);
                push_merged_app(
                    &mut entries,
                    &mut by_title,
                    &mut by_target,
                    &mut by_exe,
                    MergedAppBuilder {
                        title: name,
                        subtitle: "应用".to_owned(),
                        launch_target: path_str.clone(),
                        canonical_exe,
                        reveal_path: Some(path_str.clone()),
                        icon_path: Some(path_str),
                        aliases: Vec::new(),
                        keywords: Vec::new(),
                        priority: 0.96,
                        can_elevate: true,
                    },
                );
            }
        }
    }

    // 3. OS-native catalog scanner (Win32 FOLDERID_AppsFolder UWP/MSIX/Store + Registry App Paths + Uninstall)
    if let Some(sc) = scanner {
        for app in sc.scan_extra_apps() {
            let clean = clean_app_title(&strip_trailing_version(&app.title));
            if clean.is_empty() || should_skip_app_name(&clean) {
                continue;
            }
            let mut aliases = app.aliases;
            if !app.title.eq_ignore_ascii_case(&clean) {
                aliases.push(app.title);
            }
            let canonical_exe = normalize_exe_key(&app.launch_target);
            push_merged_app(
                &mut entries,
                &mut by_title,
                &mut by_target,
                &mut by_exe,
                MergedAppBuilder {
                    title: clean,
                    subtitle: app.subtitle,
                    launch_target: app.launch_target,
                    canonical_exe,
                    reveal_path: app.reveal_path,
                    icon_path: app.icon_path,
                    aliases,
                    keywords: app.keywords,
                    priority: app.priority,
                    can_elevate: app.can_elevate,
                },
            );
        }
    }

    // 4. Built-in bilingual Windows tools
    add_builtin_system_tools(&mut entries, &mut by_title, &mut by_target, &mut by_exe);

    finalize_merged_apps(entries)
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
    register_real_windows_providers_with_scanner(registry, frecency, None);
}

/// Registers real local search providers with an optional platform-native [`AppCatalogScanner`],
/// returning a handle to [`WindowsAppsProvider`] so the app shell can trigger manual refreshes.
pub fn register_real_windows_providers_with_scanner(
    registry: &ProviderRegistry,
    frecency: Arc<FrecencyCache>,
    scanner: Option<Arc<dyn AppCatalogScanner>>,
) -> Arc<WindowsAppsProvider> {
    let apps = Arc::new(WindowsAppsProvider::new_with_scanner(
        Arc::clone(&frecency),
        scanner,
    ));
    registry.register(Arc::clone(&apps) as Arc<dyn Provider>);
    registry.register(Arc::new(WindowsSettingsProvider::new(Arc::clone(
        &frecency,
    ))));
    registry.register(Arc::new(SmartCalculatorProvider::new()));
    registry.register(Arc::new(LocalFilesProvider::new(frecency)));
    registry.register(Arc::new(WebQuickProvider::new()));
    apps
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

    #[test]
    fn weixin_v4_matches_chinese_alias_and_outranks_devtools_and_wxwork() {
        let idx = finalize_merged_apps(vec![
            MergedAppBuilder {
                title: "Weixin".to_owned(),
                subtitle: "应用".to_owned(),
                launch_target: r"D:\Weixin\Weixin.exe".to_owned(),
                canonical_exe: Some(r"d:\weixin\weixin.exe".to_owned()),
                reveal_path: Some(r"D:\Weixin\Weixin.exe".to_owned()),
                icon_path: Some(r"D:\Weixin\Weixin.exe".to_owned()),
                aliases: Vec::new(),
                keywords: vec!["weixin".to_owned()],
                priority: 0.98,
                can_elevate: true,
            },
            MergedAppBuilder {
                title: "微信开发者工具".to_owned(),
                subtitle: "应用".to_owned(),
                launch_target: r"D:\WeChatDevTools\微信开发者工具.exe".to_owned(),
                canonical_exe: None,
                reveal_path: None,
                icon_path: None,
                aliases: Vec::new(),
                keywords: Vec::new(),
                priority: 0.98,
                can_elevate: true,
            },
            MergedAppBuilder {
                title: "企业微信".to_owned(),
                subtitle: "应用".to_owned(),
                launch_target: r"D:\WXWork\WXWork.exe".to_owned(),
                canonical_exe: None,
                reveal_path: None,
                icon_path: None,
                aliases: Vec::new(),
                keywords: vec!["wxwork".to_owned()],
                priority: 0.98,
                can_elevate: true,
            },
        ]);

        for q in ["微信", "wx", "wechat", "weixin"] {
            let compiled = CompiledSearchQuery::compile(q).expect("query compiles");
            let hits = idx.search(&compiled, 5, || false);
            assert_eq!(
                hits.first().map(|h| h.doc.payload.title.as_str()),
                Some("Weixin"),
                "query '{q}' should rank Weixin #1, got {:?}",
                hits.iter()
                    .map(|h| (&h.doc.payload.title, h.match_score))
                    .collect::<Vec<_>>()
            );
        }

        // Enterprise WeChat and DevTools stay discoverable via their own queries.
        let qy = CompiledSearchQuery::compile("企业微信").expect("query compiles");
        assert_eq!(
            idx.search(&qy, 5, || false)
                .first()
                .map(|h| h.doc.payload.title.as_str()),
            Some("企业微信")
        );
    }

    #[test]
    fn qq_deduplicates_by_canonical_exe_and_matches_all_aliases_and_ime_forms() {
        let mut entries = Vec::new();
        let mut by_title = HashMap::new();
        let mut by_target = HashMap::new();
        let mut by_exe = HashMap::new();

        // Insert QQxin BEFORE QQ to prove order-independent canonical title selection.
        push_merged_app(
            &mut entries,
            &mut by_title,
            &mut by_target,
            &mut by_exe,
            MergedAppBuilder {
                title: "QQxin".to_owned(),
                subtitle: "应用".to_owned(),
                launch_target: r"C:\ProgramData\Start Menu\QQ\QQxin.lnk".to_owned(),
                canonical_exe: normalize_exe_key(r"D:\QQxin\QQ.exe"),
                reveal_path: Some(r"C:\ProgramData\Start Menu\QQ\QQxin.lnk".to_owned()),
                icon_path: Some(r"D:\QQxin\QQ.exe".to_owned()),
                aliases: Vec::new(),
                keywords: vec!["qq".to_owned()],
                priority: 0.98,
                can_elevate: true,
            },
        );
        push_merged_app(
            &mut entries,
            &mut by_title,
            &mut by_target,
            &mut by_exe,
            MergedAppBuilder {
                title: "QQ".to_owned(),
                subtitle: "应用".to_owned(),
                launch_target: r"C:\ProgramData\Start Menu\QQ\QQ.lnk".to_owned(),
                canonical_exe: normalize_exe_key(r"D:\\QQxin\QQ.exe"),
                reveal_path: Some(r"C:\ProgramData\Start Menu\QQ\QQ.lnk".to_owned()),
                icon_path: Some(r"D:\QQxin\QQ.exe".to_owned()),
                aliases: Vec::new(),
                keywords: vec!["qq".to_owned()],
                priority: 0.98,
                can_elevate: true,
            },
        );
        push_merged_app(
            &mut entries,
            &mut by_title,
            &mut by_target,
            &mut by_exe,
            MergedAppBuilder {
                title: "QQ音乐".to_owned(),
                subtitle: "应用".to_owned(),
                launch_target: r"C:\ProgramData\Start Menu\QQ音乐\QQ音乐.lnk".to_owned(),
                canonical_exe: normalize_exe_key(r"D:\QQMusic\QQMusic.exe"),
                reveal_path: None,
                icon_path: Some(r"D:\QQMusic\QQMusic.exe".to_owned()),
                aliases: Vec::new(),
                keywords: vec!["qqmusic".to_owned()],
                priority: 0.98,
                can_elevate: true,
            },
        );
        // Shortcut with CLI args keeps `canonical_exe: None` so it does not collapse into QQ音乐.
        push_merged_app(
            &mut entries,
            &mut by_title,
            &mut by_target,
            &mut by_exe,
            MergedAppBuilder {
                title: "听歌识曲".to_owned(),
                subtitle: "应用".to_owned(),
                launch_target: r"C:\ProgramData\Start Menu\QQ音乐\听歌识曲.lnk".to_owned(),
                canonical_exe: None,
                reveal_path: None,
                icon_path: Some(r"D:\QQMusic\QQMusic.exe".to_owned()),
                aliases: Vec::new(),
                keywords: vec!["qqmusic".to_owned()],
                priority: 0.98,
                can_elevate: true,
            },
        );

        assert_eq!(entries.len(), 3, "QQxin and QQ must merge into one entry");
        let idx = finalize_merged_apps(entries);

        for q in [
            "qq", "QQ", "Qq", "q'q", "ｑｑ", "ＱＱ", "扣扣", "txqq", "腾讯qq", "qqxin",
        ] {
            let compiled = CompiledSearchQuery::compile(q).expect("query compiles");
            let hits = idx.search(&compiled, 5, || false);
            assert_eq!(
                hits.first().map(|h| h.doc.payload.title.as_str()),
                Some("QQ"),
                "query '{q}' should rank QQ #1, got {:?}",
                hits.iter()
                    .map(|h| (&h.doc.payload.title, h.match_score))
                    .collect::<Vec<_>>()
            );
        }

        let music_q = CompiledSearchQuery::compile("qq音乐").expect("query compiles");
        assert_eq!(
            idx.search(&music_q, 5, || false)
                .first()
                .map(|h| h.doc.payload.title.as_str()),
            Some("QQ音乐")
        );
    }
}
