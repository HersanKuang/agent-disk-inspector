//! 本机磁盘上的 Agent 应用自动识别。
//!
//! 只读遍历本机磁盘（跳过系统与无关目录、不跟随符号链接）：
//! - 内置目录（`config/default-scope.toml`）中登记的应用为高置信身份种子，按 bundle id / 应用名匹配，
//!   其数据根由内置显式条目与标准用户目录精确身份推导合并而成；
//! - 未收录应用通过应用包元数据与通用 Agent 特征打分识别，分为“自动识别”和“疑似候选”；
//! - 无应用包的 CLI 工具按标准用户目录与结构证据给出“疑似候选”；
//! - 所有新识别数据根都只在标准用户目录中推导，扫描仍套用内置通用可清理规则，不纳管任意路径。

use agent_disk_policy::is_protected_home_path;
use agent_disk_rules::{AppRootKind, ResolvedApp, ResolvedAppRoot, ResolvedScope};
use base64::Engine;
use plist::Value;
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
};

const MAX_SCAN_DEPTH: usize = 6;
const MAX_SCAN_DIRS: usize = 50_000;
const MAX_ICON_BYTES: u64 = 8 * 1024 * 1024;

/// 目录剪枝：系统目录、隐藏目录、包管理器缓存与构建产物目录不参与应用识别。
const SKIP_DIR_NAMES: &[&str] = &[
    "System",
    "private",
    "dev",
    "Library",
    "usr",
    "bin",
    "sbin",
    "etc",
    "var",
    "cores",
    "Volumes",
    "Network",
    "home",
    "node_modules",
    "target",
    "Cellar",
    "Caskroom",
    "Music",
    "Pictures",
    "Movies",
];

/// 高区分度的 Agent 产品与厂商特征词。
const STRONG_AGENT_TERMS: &[&str] = &[
    "codex",
    "claude",
    "chatgpt",
    "openai",
    "anthropic",
    "cursor",
    "windsurf",
    "cline",
    "aider",
    "qoder",
    "trae",
    "workbuddy",
    "codebuddy",
    "doubao",
    "豆包",
    "deepseek",
    "kimi",
    "kiro",
    "qwen",
    "qianwen",
    "qwenwork",
    "通义",
    "千问",
    "tongyi",
    "comate",
    "lingma",
    "灵码",
    "manus",
    "devin",
    "openhands",
    "antigravity",
    "tabnine",
    "codeium",
    "sourcegraph",
    "opencode",
    "blackbox",
    "augment",
    "goose",
    "copilot",
    "supermaven",
    "roo code",
    "continue.dev",
    "coding agent",
    "ai agent",
    "ai coding",
    "code assistant",
    "ai assistant",
];

/// 通用 Agent 特征词，单独命中只作为低置信候选信号。
const GENERIC_AGENT_TERMS: &[&str] = &["agent", "assistant", "mcp", "llm"];

/// 明显不是 Agent 应用的名称片段，避免辅助程序或安装器误报。
const EXCLUDED_TERMS: &[&str] = &[
    "uninstaller",
    "updater",
    "installer",
    "crash reporter",
    "helper",
    "daemon",
];

const AGENT_TRACE_NAMES: &[&str] = &[
    "sessions",
    "session",
    "projects",
    "memories",
    "memory",
    "skills",
    "plugins",
    "mcp.json",
    "conversations",
    "history.jsonl",
    "agents",
    "prompts",
    "workflows",
    "sandbox_runtime",
    "extensions",
    "agentworkspaces",
];

const STRONG_TRACE_NAMES: &[&str] = &[
    "memories",
    "skills",
    "conversations",
    "history.jsonl",
    "sandbox_runtime",
    "agents",
    "agentworkspaces",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanAppConfidence {
    /// 内置目录中登记并核对过的应用。
    Curated,
    /// 通过通用特征识别到的 Agent 应用。
    Detected,
    /// 只命中弱特征、需要用户勾选确认的疑似应用。
    Candidate,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScanApp {
    pub id: String,
    pub name: String,
    pub icon_data_url: Option<String>,
    pub confidence: ScanAppConfidence,
}

/// 识别到的应用及其可用数据根，不直接暴露给前端。
#[derive(Debug, Clone)]
pub struct DetectedApp {
    pub app: ResolvedApp,
    pub confidence: ScanAppConfidence,
    pub icon_data_url: Option<String>,
}

impl DetectedApp {
    pub fn summary(&self) -> ScanApp {
        ScanApp {
            id: self.app.id.clone(),
            name: self.app.name.clone(),
            icon_data_url: self.icon_data_url.clone(),
            confidence: self.confidence,
        }
    }
}

#[derive(Debug, Clone)]
struct BundleInfo {
    path: PathBuf,
    bundle_id: Option<String>,
    names: Vec<String>,
    display_name: String,
    executable: Option<String>,
    category: Option<String>,
    icon_file: Option<String>,
}

/// 本机磁盘识别入口：整盘只读查找应用包，并检查内置 CLI 数据根是否存在。
pub fn detect_agent_apps(
    scope: &ResolvedScope,
    scan_roots: &[PathBuf],
    home: Option<&Path>,
) -> Vec<DetectedApp> {
    let cli_dirs = cli_search_dirs(home);
    detect_agent_apps_with_cli_dirs(scope, scan_roots, home, &cli_dirs)
}

fn detect_agent_apps_with_cli_dirs(
    scope: &ResolvedScope,
    scan_roots: &[PathBuf],
    home: Option<&Path>,
    cli_dirs: &[PathBuf],
) -> Vec<DetectedApp> {
    let bundles = discover_bundles(scan_roots);
    let mut detected = Vec::new();
    let mut matched_bundles: HashSet<usize> = HashSet::new();
    let mut reserved_roots: HashSet<PathBuf> = scope
        .apps
        .iter()
        .flat_map(|app| app.roots.iter())
        .map(|root| canonical_or_owned(&root.path))
        .collect();

    for app in scope.apps.iter().filter(|app| app.enabled) {
        let matched = best_bundle_match(app, &bundles);
        let derived = derive_curated_roots(app, home, &reserved_roots);
        let data_present = !derived.is_empty()
            || app
                .roots
                .iter()
                .any(|root| is_existing_directory(&root.path));
        if let Some(index) = matched {
            matched_bundles.insert(index);
        }
        if matched.is_none() && !data_present {
            continue;
        }
        let mut resolved = app.clone();
        resolved.roots.extend(derived.iter().cloned());
        if matched.is_none() {
            classify_unbundled_app_roots(&mut resolved, cli_dirs);
        }
        for root in &derived {
            reserved_roots.insert(canonical_or_owned(&root.path));
        }
        detected.push(DetectedApp {
            app: resolved,
            confidence: ScanAppConfidence::Curated,
            icon_data_url: matched.and_then(|index| load_icon_data_url(&bundles[index])),
        });
    }

    let mut used_ids: HashSet<String> = detected.iter().map(|item| item.app.id.clone()).collect();
    let mut discovered = Vec::new();
    for (index, bundle) in bundles.iter().enumerate() {
        if matched_bundles.contains(&index) || is_excluded_bundle(bundle) {
            continue;
        }
        let Some(mut app_id) = dynamic_app_id(bundle) else {
            continue;
        };
        if !used_ids.insert(app_id.clone()) {
            let mut suffix = 2;
            loop {
                let candidate = format!("{app_id}-{suffix}");
                if used_ids.insert(candidate.clone()) {
                    app_id = candidate;
                    break;
                }
                suffix += 1;
            }
        }
        let roots = derive_dynamic_roots(bundle, home, &app_id, &reserved_roots);
        let Some(confidence) = classify_bundle(bundle, &roots) else {
            continue;
        };
        for root in &roots {
            reserved_roots.insert(canonical_or_owned(&root.path));
        }
        let app = ResolvedApp {
            id: app_id,
            name: bundle.display_name.clone(),
            category: bundle.display_name.clone(),
            enabled: true,
            bundle_ids: bundle
                .bundle_id
                .iter()
                .map(|value| value.to_ascii_lowercase())
                .collect(),
            app_names: bundle.names.clone(),
            roots,
        };
        discovered.push(DetectedApp {
            app,
            confidence,
            icon_data_url: load_icon_data_url(bundle),
        });
    }
    discovered.sort_by(|left, right| {
        left.app
            .name
            .to_lowercase()
            .cmp(&right.app.name.to_lowercase())
    });
    detected.extend(discovered);
    let mut cli_candidates =
        discover_cli_data_apps(home, &mut used_ids, &mut reserved_roots, cli_dirs);
    cli_candidates.sort_by(|left, right| {
        left.app
            .name
            .to_lowercase()
            .cmp(&right.app.name.to_lowercase())
    });
    detected.extend(cli_candidates);
    detected
}

pub fn detect_installed_apps(
    scope: &ResolvedScope,
    scan_roots: &[PathBuf],
    home: Option<&Path>,
) -> Vec<ScanApp> {
    detect_agent_apps(scope, scan_roots, home)
        .iter()
        .map(DetectedApp::summary)
        .collect()
}

/// 本机磁盘扫描根：启动盘根目录与 `/Volumes` 下的本地卷挂载点。
pub fn local_disk_roots() -> Vec<PathBuf> {
    let mut roots = vec![PathBuf::from("/")];
    if let Ok(entries) = fs::read_dir("/Volumes") {
        let mut volumes: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| is_existing_directory(path))
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| !name.starts_with('.'))
            })
            .collect();
        volumes.sort();
        roots.extend(volumes);
    }
    roots
}

fn is_existing_directory(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Ok(meta) if meta.is_dir())
}

/// 未匹配到应用包的 CLI/工具类应用，按 CLI 可执行文件是否仍在区分：
/// - 可执行文件仍在：所有混合数据根整目录作为建议保留项；
/// - 已检测不到应用：所有混合数据根整目录作为建议清理项，避免逐个删除目录后仍残留应用身份。
fn classify_unbundled_app_roots(app: &mut ResolvedApp, cli_dirs: &[PathBuf]) {
    let targets: Vec<usize> = app
        .roots
        .iter()
        .enumerate()
        .filter(|(_, root)| root.kind == AppRootKind::Data)
        .map(|(index, _)| index)
        .collect();
    if targets.is_empty() {
        return;
    }
    let kind = if cli_executable_available(app, cli_dirs) {
        AppRootKind::CliData
    } else {
        AppRootKind::CliResidue
    };
    for index in targets {
        app.roots[index].kind = kind;
    }
}

/// CLI 可执行文件名从应用 id、名称与别名拆出：完整连字符名称和去重后的非通用词元。
fn cli_command_candidates(app: &ResolvedApp) -> Vec<String> {
    let mut candidates: Vec<String> = Vec::new();
    let mut push = |value: String| {
        if !value.is_empty() && value.len() <= 64 && !candidates.contains(&value) {
            candidates.push(value);
        }
    };
    for source in std::iter::once(app.id.as_str())
        .chain(std::iter::once(app.name.as_str()))
        .chain(app.app_names.iter().map(String::as_str))
    {
        let lower = source.trim().to_ascii_lowercase();
        if lower.is_empty() || !lower.is_ascii() {
            continue;
        }
        let tokens: Vec<String> = lower
            .split(|character: char| !character.is_ascii_alphanumeric())
            .filter(|token| !token.is_empty())
            .map(str::to_string)
            .collect();
        if tokens.is_empty() {
            continue;
        }
        push(tokens.join("-"));
        for token in tokens {
            if token.len() >= 3 && !is_generic_identity_token(&token) {
                push(token);
            }
        }
    }
    candidates
}

/// 本机 CLI 可执行文件的搜索目录：当前 PATH、常见包管理器 bin 与系统标准目录。
fn cli_search_dirs(home: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |path: PathBuf| {
        if !path.as_os_str().is_empty() && seen.insert(path.clone()) {
            dirs.push(path);
        }
    };
    if let Some(path_value) = env::var_os("PATH") {
        for path in env::split_paths(&path_value) {
            push(path);
        }
    }
    if let Some(home) = home {
        for relative in [
            ".local/bin",
            "bin",
            "Library/pnpm/bin",
            ".bun/bin",
            ".cargo/bin",
            ".volta/bin",
            ".npm-global/bin",
            ".yarn/bin",
            ".local/share/pnpm",
        ] {
            push(home.join(relative));
        }
    }
    for path in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        push(PathBuf::from(path));
    }
    dirs
}

fn cli_executable_available(app: &ResolvedApp, cli_dirs: &[PathBuf]) -> bool {
    let candidates = cli_command_candidates(app);
    if candidates.is_empty() {
        return false;
    }
    cli_dirs.iter().any(|dir| {
        candidates.iter().any(|command| {
            let path = dir.join(command);
            is_executable_file(&path)
        })
    })
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn matches_app(app: &ResolvedApp, bundle: &BundleInfo) -> bool {
    let bundle_id_matches = bundle.bundle_id.as_deref().is_some_and(|actual| {
        app.bundle_ids
            .iter()
            .any(|expected| expected.eq_ignore_ascii_case(actual))
    });
    if bundle_id_matches {
        return true;
    }
    // 声明了 bundle id 的内置应用只按 bundle id 精确匹配，
    // 避免名称别名把同名的其他产品误挂到内置数据根上。
    if !app.bundle_ids.is_empty() {
        return false;
    }

    bundle.names.iter().any(|actual| {
        let actual = actual.trim();
        app.name.eq_ignore_ascii_case(actual)
            || app
                .app_names
                .iter()
                .any(|expected| expected.eq_ignore_ascii_case(actual))
    })
}

fn is_excluded_bundle(bundle: &BundleInfo) -> bool {
    if bundle
        .bundle_id
        .as_deref()
        .is_some_and(|id| id.to_ascii_lowercase().starts_with("com.apple."))
    {
        return true;
    }
    let text = bundle_identity_text(bundle);
    EXCLUDED_TERMS
        .iter()
        .any(|term| contains_ascii_term(&text, term))
}

/// 只取应用包自身的元数据作为词法证据；安装路径与版权/版本文本不参与打分或排除。
fn bundle_identity_text(bundle: &BundleInfo) -> String {
    let mut parts = vec![
        bundle.display_name.clone(),
        bundle.bundle_id.clone().unwrap_or_default(),
        bundle.executable.clone().unwrap_or_default(),
        bundle.category.clone().unwrap_or_default(),
    ];
    parts.extend(bundle.names.iter().cloned());
    parts.join(" ").to_lowercase()
}

fn classify_bundle(bundle: &BundleInfo, roots: &[ResolvedAppRoot]) -> Option<ScanAppConfidence> {
    let text = bundle_identity_text(bundle);
    let mut lexical_score = 0;
    for term in STRONG_AGENT_TERMS {
        if contains_term(&text, term) {
            lexical_score += 4;
        }
    }
    for term in GENERIC_AGENT_TERMS {
        if contains_term(&text, term) {
            lexical_score += 1;
        }
    }
    if bundle
        .category
        .as_deref()
        .is_some_and(|category| category.contains("developer-tools"))
    {
        lexical_score += 1;
    }
    if lexical_score == 0 {
        return None;
    }
    let trace_bonus = if roots.iter().any(|root| has_agent_trace(&root.path)) {
        2
    } else {
        0
    };
    let score = lexical_score + trace_bonus;

    if score >= 4 {
        Some(ScanAppConfidence::Detected)
    } else if score >= 2 {
        Some(ScanAppConfidence::Candidate)
    } else {
        None
    }
}

fn contains_term(text: &str, term: &str) -> bool {
    if term.is_ascii() {
        contains_ascii_term(text, term)
    } else {
        text.contains(term)
    }
}

fn contains_ascii_term(text: &str, term: &str) -> bool {
    if term.is_empty() {
        return false;
    }
    let bytes = text.as_bytes();
    let term_bytes = term.as_bytes();
    let mut start = 0;
    while let Some(found) = text[start..].find(term) {
        let index = start + found;
        let before_ok = index == 0 || !is_word_byte(bytes[index - 1]);
        let after = index + term_bytes.len();
        let after_ok = after >= bytes.len() || !is_word_byte(bytes[after]);
        if before_ok && after_ok {
            return true;
        }
        start = index + term_bytes.len();
    }
    false
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
}

fn has_agent_trace(root: &Path) -> bool {
    let Ok(entries) = fs::read_dir(root) else {
        return false;
    };
    let mut general_hits = 0;
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if STRONG_TRACE_NAMES.iter().any(|trace| *trace == name) {
            return true;
        }
        if AGENT_TRACE_NAMES.iter().any(|trace| *trace == name) {
            general_hits += 1;
        }
    }
    general_hits >= 2
}

fn dynamic_app_id(bundle: &BundleInfo) -> Option<String> {
    if let Some(bundle_id) = bundle.bundle_id.as_deref() {
        let normalized = bundle_id.trim().to_ascii_lowercase();
        if !normalized.is_empty() {
            return Some(format!("bundle:{normalized}"));
        }
    }
    let normalized = normalize_identifier(&bundle.display_name);
    if normalized.is_empty() {
        None
    } else {
        Some(format!("name:{normalized}"))
    }
}

fn normalize_identifier(input: &str) -> String {
    input
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

#[derive(Debug, Clone)]
struct RootCandidate {
    suffix: &'static str,
    path: PathBuf,
    kind: AppRootKind,
    purpose: Option<&'static str>,
}

/// 目录匹配时排除的通用标识词，避免把 `App`、`Desktop` 等目录误挂到应用上。
const GENERIC_IDENTITY_TOKENS: &[&str] = &[
    "com",
    "org",
    "net",
    "io",
    "cn",
    "co",
    "inc",
    "ltd",
    "llc",
    "corp",
    "app",
    "apps",
    "application",
    "desktop",
    "client",
    "electron",
    "mac",
    "macos",
    "os",
    "ai",
    "agent",
    "assistant",
    "mcp",
    "llm",
    "code",
    "cli",
    "pro",
    "lite",
    "free",
    "plus",
    "stable",
    "beta",
    "alpha",
    "dev",
    "develop",
    "development",
    "release",
    "releases",
    "studio",
    "tech",
    "software",
    "systems",
    "labs",
    "lab",
    "tools",
    "tool",
    "platform",
    "cloud",
    "service",
    "services",
    "data",
    "config",
    "cache",
    "caches",
    "support",
    "library",
    "user",
    "users",
    "home",
    "bin",
    "lib",
    "main",
    "core",
    "base",
    "common",
    "shared",
    "product",
    "suite",
    "edition",
    "example",
    "sample",
    "demo",
    "test",
    "tests",
];

/// Electron/Chromium 应用数据根的常见顶层标记。
const ELECTRON_PROFILE_MARKERS: &[&str] = &[
    "Local State",
    "Preferences",
    "Local Storage",
    "Session Storage",
    "GPUCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "GraphiteDawnCache",
    "Code Cache",
    "Cache",
];

/// CLI 风格数据根的常见顶层标记，与 Agent 痕迹名一起作为结构证据。
const CLI_DATA_MARKERS: &[&str] = &[
    "storages",
    "storage",
    "profiles",
    "profile",
    "config.json",
    "settings.json",
    "auth.json",
    "credentials.yaml",
    "credentials.json",
];

/// 单个 `skills` / `agents` 目录已常见于带 AI 功能的 IDE，不再单独作为强证据。
const WEAK_STRUCTURE_TRACE_NAMES: &[&str] = &["skills", "agents"];

fn is_generic_identity_token(token: &str) -> bool {
    GENERIC_IDENTITY_TOKENS.contains(&token)
}

fn split_identity_tokens(input: &str) -> Vec<String> {
    input
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(str::to_ascii_lowercase)
        .filter(|token| token.len() >= 3)
        .collect()
}

/// 从 bundle id 与显示名拆出高区分度的产品身份令牌。
/// 例如 `com.deepseek.dsh` + `DeepSeek Harness` 得到 `dsh`、`harness`，
/// 厂商词 `deepseek` 单独出现不足以命中，避免不同产品共用厂商目录时误挂。
fn identity_product_tokens(bundle: &BundleInfo) -> HashSet<String> {
    let mut bundle_tokens: Vec<String> = Vec::new();
    let mut bundle_product: Option<String> = None;
    if let Some(bundle_id) = bundle.bundle_id.as_deref() {
        let tokens = split_identity_tokens(bundle_id);
        // bundle id 最后一段是通用词（如 Android Studio 的 `com.google.android.studio`）时，
        // 不回退到前一段，避免把厂商词 `android` 当作产品令牌。
        bundle_product = tokens
            .last()
            .filter(|token| !is_generic_identity_token(token))
            .cloned();
        for token in tokens {
            if !is_generic_identity_token(&token) && !bundle_tokens.contains(&token) {
                bundle_tokens.push(token);
            }
        }
    }
    let mut product_tokens: HashSet<String> = bundle_product.into_iter().collect();
    let mut names = vec![bundle.display_name.as_str()];
    names.extend(bundle.names.iter().map(String::as_str));
    for name in names {
        for token in split_identity_tokens(name) {
            if is_generic_identity_token(&token) || bundle_tokens.contains(&token) {
                continue;
            }
            product_tokens.insert(token);
        }
    }
    product_tokens
}

fn directory_matches_product(name: &str, product_tokens: &HashSet<String>) -> bool {
    split_identity_tokens(name)
        .iter()
        .any(|token| product_tokens.contains(token))
}

/// 结构证据：Electron/Chromium 标记至少两个，或 Agent/CLI 数据标记至少两个，
/// 或命中强痕迹目录；名字相像但内容为空的目录不会被采纳。
fn has_structure_evidence(root: &Path) -> bool {
    let Ok(entries) = fs::read_dir(root) else {
        return false;
    };
    let mut electron_hits = 0;
    let mut general_hits = 0;
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if STRONG_TRACE_NAMES.contains(&lower.as_str())
            && !WEAK_STRUCTURE_TRACE_NAMES.contains(&lower.as_str())
        {
            return true;
        }
        if ELECTRON_PROFILE_MARKERS.contains(&name.as_str()) {
            electron_hits += 1;
            continue;
        }
        if AGENT_TRACE_NAMES.contains(&lower.as_str()) || CLI_DATA_MARKERS.contains(&lower.as_str())
        {
            general_hits += 1;
        }
    }
    electron_hits >= 2 || general_hits >= 2
}

fn sorted_child_dirs(dir: &Path) -> Vec<fs::DirEntry> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut children: Vec<fs::DirEntry> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_type()
                .is_ok_and(|file_type| file_type.is_dir() && !file_type.is_symlink())
        })
        .collect();
    children.sort_by_key(|entry| entry.file_name());
    children
}

/// 按身份令牌在标准用户目录做有限枚举：Application Support 直接子目录、
/// 一层 scoped `@vendor/<package>` 目录，以及主目录下的 `~/.*` 配置目录与
/// 按产品令牌命名、具备结构证据的直接子目录。
fn token_root_candidates(bundle: &BundleInfo, home: &Path) -> Vec<RootCandidate> {
    let product_tokens = identity_product_tokens(bundle);
    if product_tokens.is_empty() {
        return Vec::new();
    }
    let mut candidates = Vec::new();

    let support = home.join("Library/Application Support");
    for entry in sorted_child_dirs(&support) {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if name.starts_with('@') {
            for child in sorted_child_dirs(&path) {
                let child_name = child.file_name().to_string_lossy().to_string();
                if child_name.starts_with('.') {
                    continue;
                }
                let child_path = child.path();
                if directory_matches_product(&child_name, &product_tokens)
                    && has_structure_evidence(&child_path)
                {
                    candidates.push(RootCandidate {
                        suffix: "derived-app-support",
                        path: child_path,
                        kind: AppRootKind::Data,
                        purpose: None,
                    });
                }
            }
            continue;
        }
        if directory_matches_product(&name, &product_tokens) && has_structure_evidence(&path) {
            candidates.push(RootCandidate {
                suffix: "derived-app-support",
                path,
                kind: AppRootKind::Data,
                purpose: None,
            });
        }
    }

    for entry in sorted_child_dirs(home) {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        if let Some(stripped) = name.strip_prefix('.') {
            if stripped.is_empty() || stripped.starts_with('.') {
                continue;
            }
            if directory_matches_product(stripped, &product_tokens) && has_structure_evidence(&path)
            {
                candidates.push(RootCandidate {
                    suffix: "derived-dotdir",
                    path,
                    kind: AppRootKind::Data,
                    purpose: None,
                });
            }
            continue;
        }
        if directory_matches_product(&name, &product_tokens) && has_structure_evidence(&path) {
            candidates.push(RootCandidate {
                suffix: "derived-home-dir",
                path,
                kind: AppRootKind::Data,
                purpose: None,
            });
        }
    }

    for entry in sorted_child_dirs(&home.join("Documents")) {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if directory_matches_product(&name, &product_tokens) && has_structure_evidence(&path) {
            candidates.push(RootCandidate {
                suffix: "derived-documents-dir",
                path,
                kind: AppRootKind::Data,
                purpose: None,
            });
        }
    }
    candidates.sort_by(|left, right| left.path.cmp(&right.path));
    candidates
}

fn canonical_or_owned(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// 内置应用只做精确身份路径推导（bundle id / 应用名），
/// 不做模糊 token 枚举与点目录推导，避免抢占其他应用的数据根；
/// 历史别名与 CLI 点目录仍由内置 TOML 显式声明。
fn derive_curated_roots(
    app: &ResolvedApp,
    home: Option<&Path>,
    reserved_roots: &HashSet<PathBuf>,
) -> Vec<ResolvedAppRoot> {
    let Some(home) = home else {
        return Vec::new();
    };
    let names: Vec<&str> = std::iter::once(app.name.as_str())
        .chain(app.app_names.iter().map(String::as_str))
        .collect();
    let candidates = derive_identity_candidates(
        app.bundle_ids.first().map(String::as_str),
        &names,
        home,
        false,
    );
    materialize_roots(candidates, home, &app.id, reserved_roots)
}

/// 应用在 `~/Documents` 下可能使用的目录名：原名、连字符形式与全小写形式。
/// 例如 `Trae CN` → `Trae CN`/`Trae-CN`/`trae-cn`，`DeepSeek Harness` → `deepseek-harness`。
fn documents_identity_names(name: &str) -> Vec<String> {
    let mut names = vec![name.to_string()];
    let tokens: Vec<&str> = name
        .split(|character: char| !character.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.is_empty() {
        return names;
    }
    let hyphenated = tokens.join("-");
    let lower = hyphenated.to_lowercase();
    for candidate in [hyphenated, lower] {
        if !names.contains(&candidate) {
            names.push(candidate);
        }
    }
    names
}

fn derive_identity_candidates(
    bundle_id: Option<&str>,
    names: &[&str],
    home: &Path,
    include_dotdir_candidates: bool,
) -> Vec<RootCandidate> {
    let mut candidates = Vec::new();
    if let Some(bundle_id) = bundle_id {
        let bundle_id = bundle_id.trim();
        if !bundle_id.is_empty() && !bundle_id.contains('/') && !bundle_id.contains('\\') {
            candidates.extend([
                RootCandidate {
                    suffix: "caches",
                    path: home.join("Library/Caches").join(bundle_id),
                    kind: AppRootKind::Cache,
                    purpose: Some("应用缓存"),
                },
                RootCandidate {
                    suffix: "app-support",
                    path: home.join("Library/Application Support").join(bundle_id),
                    kind: AppRootKind::Data,
                    purpose: None,
                },
                RootCandidate {
                    suffix: "container-caches",
                    path: home
                        .join("Library/Containers")
                        .join(bundle_id)
                        .join("Data/Library/Caches"),
                    kind: AppRootKind::Cache,
                    purpose: Some("应用缓存"),
                },
                RootCandidate {
                    suffix: "container-app-support",
                    path: home
                        .join("Library/Containers")
                        .join(bundle_id)
                        .join("Data/Library/Application Support"),
                    kind: AppRootKind::Data,
                    purpose: None,
                },
            ]);
        }
    }

    let mut dot_names: Vec<String> = Vec::new();
    for name in names {
        if name.is_empty() || name.contains('/') || name.contains('\\') || name.starts_with('.') {
            continue;
        }
        candidates.push(RootCandidate {
            suffix: "app-support-name",
            path: home.join("Library/Application Support").join(name),
            kind: AppRootKind::Data,
            purpose: None,
        });
        candidates.push(RootCandidate {
            suffix: "caches-name",
            path: home.join("Library/Caches").join(name),
            kind: AppRootKind::Cache,
            purpose: Some("应用缓存"),
        });
        // 部分 Agent 桌面端把工作区/任务数据直接放在主目录或文稿目录下
        // （如 ~/Qianwen、~/Doubao、~/Documents/Codex、~/Documents/Trae-CN），
        // 这里只按应用身份名精确匹配，不枚举其他个人目录。
        candidates.push(RootCandidate {
            suffix: "home-dir",
            path: home.join(name),
            kind: AppRootKind::Data,
            purpose: None,
        });
        for documents_name in documents_identity_names(name) {
            candidates.push(RootCandidate {
                suffix: "documents-dir",
                path: home.join("Documents").join(documents_name),
                kind: AppRootKind::Data,
                purpose: None,
            });
        }
        if !include_dotdir_candidates {
            continue;
        }
        let normalized = normalize_identifier(name);
        if !normalized.is_empty() {
            dot_names.push(normalized);
        }
        if let Some(first_word) = name.split_whitespace().next() {
            let first = normalize_identifier(first_word);
            if !first.is_empty() {
                dot_names.push(first);
            }
        }
    }
    if include_dotdir_candidates {
        for dot_name in dot_names {
            candidates.push(RootCandidate {
                suffix: "dotdir",
                path: home.join(format!(".{dot_name}")),
                kind: AppRootKind::Data,
                purpose: None,
            });
        }
    }
    candidates
}

fn derive_dynamic_roots(
    bundle: &BundleInfo,
    home: Option<&Path>,
    app_id: &str,
    reserved_roots: &HashSet<PathBuf>,
) -> Vec<ResolvedAppRoot> {
    let Some(home) = home else {
        return Vec::new();
    };
    let names: Vec<&str> = std::iter::once(bundle.display_name.as_str())
        .chain(bundle.names.iter().map(String::as_str))
        .collect();
    let mut candidates =
        derive_identity_candidates(bundle.bundle_id.as_deref(), &names, home, true);
    candidates.extend(token_root_candidates(bundle, home));
    materialize_roots(candidates, home, app_id, reserved_roots)
}

fn materialize_roots(
    candidates: Vec<RootCandidate>,
    home: &Path,
    app_id: &str,
    reserved_roots: &HashSet<PathBuf>,
) -> Vec<ResolvedAppRoot> {
    let mut roots = Vec::new();
    let mut seen_paths = HashSet::new();
    let mut suffix_counts: HashMap<&'static str, usize> = HashMap::new();
    for candidate in candidates {
        let Some(actual_path) = existing_directory_path(&candidate.path) else {
            continue;
        };
        let canonical = canonical_or_owned(&actual_path);
        if !canonical.starts_with(home)
            || is_protected_home_path(&canonical, home)
            || reserved_roots.contains(&canonical)
        {
            continue;
        }
        if !seen_paths.insert(canonical) {
            continue;
        }
        let count = suffix_counts.entry(candidate.suffix).or_insert(0);
        *count += 1;
        let root_suffix = if *count == 1 {
            candidate.suffix.to_string()
        } else {
            format!("{}-{}", candidate.suffix, *count)
        };
        roots.push(ResolvedAppRoot {
            id: format!("{app_id}:{root_suffix}"),
            app_id: app_id.to_string(),
            kind: candidate.kind,
            purpose: candidate.purpose.map(str::to_string),
            display_path: display_path(&actual_path, home),
            path: actual_path,
        });
    }
    roots
}

/// 返回实际存在的目录路径；在大小写不敏感卷上采用磁盘上的真实目录名，
/// 避免推导候选的大小写与用户目录不一致。符号链接不视为目录。
fn existing_directory_path(path: &Path) -> Option<PathBuf> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_dir() {
        return None;
    }
    let parent = path.parent()?;
    let target = path.file_name()?.to_string_lossy().to_lowercase();
    if let Ok(entries) = fs::read_dir(parent) {
        for entry in entries.filter_map(Result::ok) {
            if entry.file_name().to_string_lossy().to_lowercase() == target {
                return Some(entry.path());
            }
        }
    }
    Some(path.to_path_buf())
}

fn display_path(path: &Path, home: &Path) -> String {
    if let Ok(relative) = path.strip_prefix(home) {
        if relative.as_os_str().is_empty() {
            return "~".to_string();
        }
        return format!("~/{}", relative.display());
    }
    path.display().to_string()
}

/// CLI 候选数据根的结构证据标记；比动态 bundle 的标记更宽松，但仍要求至少两个命中或强痕迹。
const CLI_CANDIDATE_MARKERS: &[&str] = &[
    "logs",
    "cache",
    "caches",
    "telemetry",
    "state.json",
    "preferences",
    "local state",
    "history.jsonl",
];

fn contains_cli_identity_token(name: &str) -> bool {
    if split_identity_tokens(name).iter().any(|token| {
        STRONG_AGENT_TERMS
            .iter()
            .any(|term| term.eq_ignore_ascii_case(token))
    }) {
        return true;
    }
    let lower = name.to_lowercase();
    STRONG_AGENT_TERMS
        .iter()
        .filter(|term| !term.is_ascii())
        .any(|term| lower.contains(term))
}

fn has_cli_structure_evidence(root: &Path) -> bool {
    let Ok(entries) = fs::read_dir(root) else {
        return false;
    };
    let mut hits = 0;
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if STRONG_TRACE_NAMES.contains(&lower.as_str())
            && !WEAK_STRUCTURE_TRACE_NAMES.contains(&lower.as_str())
        {
            return true;
        }
        if ELECTRON_PROFILE_MARKERS.contains(&name.as_str())
            || AGENT_TRACE_NAMES.contains(&lower.as_str())
            || CLI_DATA_MARKERS.contains(&lower.as_str())
            || CLI_CANDIDATE_MARKERS.contains(&lower.as_str())
        {
            hits += 1;
        }
    }
    hits >= 2
}

/// 无 `.app` 包的工具/残留应用：在主目录点目录、按应用身份命名的直接子目录
/// 与 `~/Documents` 下的直接子目录中，按强 Agent 身份令牌与结构证据给出候选，
/// 默认不选中，需用户显式确认后才参与扫描。
fn discover_cli_data_apps(
    home: Option<&Path>,
    used_ids: &mut HashSet<String>,
    reserved_roots: &mut HashSet<PathBuf>,
    cli_dirs: &[PathBuf],
) -> Vec<DetectedApp> {
    let Some(home) = home else {
        return Vec::new();
    };
    let mut discovered = Vec::new();
    let documents = home.join("Documents");
    let entries = sorted_child_dirs(home)
        .into_iter()
        .map(|entry| (entry, true))
        .chain(
            sorted_child_dirs(&documents)
                .into_iter()
                .map(|entry| (entry, false)),
        );
    for (entry, in_home) in entries {
        let raw = entry.file_name().to_string_lossy().into_owned();
        if !in_home && raw.starts_with('.') {
            continue;
        }
        let (name, is_dotdir) = match raw.strip_prefix('.') {
            Some(stripped) => (stripped, true),
            None => (raw.as_str(), false),
        };
        if name.is_empty() || name.starts_with('.') || !contains_cli_identity_token(name) {
            continue;
        }
        let normalized = normalize_identifier(name);
        if normalized.is_empty()
            || EXCLUDED_TERMS
                .iter()
                .any(|term| contains_ascii_term(&normalized, term))
        {
            continue;
        }
        let path = entry.path();
        let canonical = canonical_or_owned(&path);
        if !canonical.starts_with(home)
            || is_protected_home_path(&canonical, home)
            || reserved_roots.contains(&canonical)
            || !has_cli_structure_evidence(&path)
        {
            continue;
        }
        let (app_id, root_suffix) = if is_dotdir {
            (format!("cli:{normalized}"), "dotdir")
        } else if in_home {
            (format!("home:{normalized}"), "home-dir")
        } else {
            (format!("documents:{normalized}"), "documents-dir")
        };
        if !used_ids.insert(app_id.clone()) {
            continue;
        }
        let root = ResolvedAppRoot {
            id: format!("{app_id}:{root_suffix}"),
            app_id: app_id.clone(),
            kind: AppRootKind::Data,
            purpose: None,
            display_path: display_path(&path, home),
            path: path.clone(),
        };
        reserved_roots.insert(canonical);
        let mut app = ResolvedApp {
            id: app_id,
            name: name.to_string(),
            category: name.to_string(),
            enabled: true,
            bundle_ids: Vec::new(),
            app_names: vec![name.to_string()],
            roots: vec![root],
        };
        let kind = if cli_executable_available(&app, cli_dirs) {
            AppRootKind::CliData
        } else {
            AppRootKind::CliResidue
        };
        app.roots[0].kind = kind;
        discovered.push(DetectedApp {
            app,
            confidence: ScanAppConfidence::Candidate,
            icon_data_url: None,
        });
    }
    discovered
}

fn best_bundle_match(app: &ResolvedApp, bundles: &[BundleInfo]) -> Option<usize> {
    bundles
        .iter()
        .enumerate()
        .filter(|(_, bundle)| matches_app(app, bundle))
        .min_by_key(|(_, bundle)| bundle_score(&bundle.path))
        .map(|(index, _)| index)
}

fn bundle_score(path: &Path) -> (u8, usize) {
    let display = path.to_string_lossy();
    let tier = if display.starts_with("/Applications/") {
        0
    } else if display.contains("/Applications/") {
        1
    } else {
        2
    };
    (tier, display.len())
}

fn discover_bundles(roots: &[PathBuf]) -> Vec<BundleInfo> {
    let mut bundles = Vec::new();
    let mut visited = HashSet::new();
    let mut budget = MAX_SCAN_DIRS;
    for root in roots {
        walk_directory(root, 0, &mut bundles, &mut visited, &mut budget);
    }
    bundles
}

fn walk_directory(
    dir: &Path,
    depth: usize,
    bundles: &mut Vec<BundleInfo>,
    visited: &mut HashSet<PathBuf>,
    budget: &mut usize,
) {
    if depth > MAX_SCAN_DEPTH || *budget == 0 {
        return;
    }
    let Ok(canonical) = fs::canonicalize(dir) else {
        return;
    };
    if !visited.insert(canonical) {
        return;
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    *budget -= 1;

    let mut children: Vec<_> = entries.filter_map(Result::ok).collect();
    children.sort_by_key(|entry| entry.file_name());

    for entry in children {
        if *budget == 0 {
            break;
        }
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() || !file_type.is_dir() {
            continue;
        }
        let path = entry.path();
        if name.ends_with(".app") {
            if let Some(bundle) = read_bundle(&path) {
                bundles.push(bundle);
            }
            continue;
        }
        if should_skip_dir(name) {
            continue;
        }
        walk_directory(&path, depth + 1, bundles, visited, budget);
    }
}

fn should_skip_dir(name: &str) -> bool {
    name.starts_with('.') || SKIP_DIR_NAMES.contains(&name)
}

fn read_bundle(path: &Path) -> Option<BundleInfo> {
    let stem = path.file_stem().and_then(|name| name.to_str());
    let fallback_name = stem.unwrap_or("Application").to_string();
    let mut info = BundleInfo {
        path: path.to_path_buf(),
        bundle_id: None,
        names: stem.into_iter().map(str::to_string).collect(),
        display_name: fallback_name,
        executable: None,
        category: None,
        icon_file: None,
    };

    let plist_path = path.join("Contents/Info.plist");
    let Ok(value) = Value::from_file(&plist_path) else {
        return Some(info);
    };
    let Some(dict) = value.as_dictionary() else {
        return Some(info);
    };
    if let Some(bundle_id) = dict.get("CFBundleIdentifier").and_then(Value::as_string) {
        let trimmed = bundle_id.trim();
        if !trimmed.is_empty() {
            info.bundle_id = Some(trimmed.to_string());
        }
    }
    for key in ["CFBundleName", "CFBundleDisplayName"] {
        if let Some(name) = dict.get(key).and_then(Value::as_string) {
            let trimmed = name.trim();
            if !trimmed.is_empty() && !info.names.iter().any(|existing| existing == trimmed) {
                info.names.push(trimmed.to_string());
            }
        }
    }
    if let Some(name) = dict
        .get("CFBundleDisplayName")
        .or_else(|| dict.get("CFBundleName"))
        .and_then(Value::as_string)
    {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            info.display_name = trimmed.to_string();
        }
    } else if let Some(stem) = stem {
        info.display_name = stem.to_string();
    }
    if let Some(executable) = dict.get("CFBundleExecutable").and_then(Value::as_string) {
        let trimmed = executable.trim();
        if !trimmed.is_empty() {
            info.executable = Some(trimmed.to_string());
        }
    }
    if let Some(category) = dict
        .get("LSApplicationCategoryType")
        .and_then(Value::as_string)
    {
        let trimmed = category.trim();
        if !trimmed.is_empty() {
            info.category = Some(trimmed.to_string());
        }
    }
    if let Some(icon) = dict.get("CFBundleIconFile").and_then(Value::as_string) {
        let trimmed = icon.trim();
        if !trimmed.is_empty() {
            info.icon_file = Some(trimmed.to_string());
        }
    }
    Some(info)
}

fn load_icon_data_url(bundle: &BundleInfo) -> Option<String> {
    let resources = bundle.path.join("Contents/Resources");
    let mut candidates = Vec::new();
    if let Some(icon_file) = &bundle.icon_file {
        let mut path = resources.join(icon_file);
        if path.extension().is_none() {
            path.set_extension("icns");
        }
        candidates.push(path);
    }
    if let Ok(entries) = fs::read_dir(&resources) {
        let mut icons: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("icns"))
            })
            .collect();
        icons.sort();
        for path in icons {
            if !candidates.contains(&path) {
                candidates.push(path);
            }
        }
    }

    for path in candidates {
        let Ok(metadata) = fs::metadata(&path) else {
            continue;
        };
        if metadata.len() > MAX_ICON_BYTES {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Some(png) = png_from_icns(&bytes) else {
            continue;
        };
        let encoded = base64::engine::general_purpose::STANDARD.encode(png);
        return Some(format!("data:image/png;base64,{encoded}"));
    }
    None
}

/// 从 ICNS 容器中取出最小的可用 PNG 图标块（优先 256 / 128 像素），不解析旧式压缩格式。
fn png_from_icns(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.len() < 8 || &bytes[..4] != b"icns" {
        return None;
    }
    let declared = u32::from_be_bytes(bytes[4..8].try_into().ok()?) as usize;
    let end = declared.min(bytes.len());
    let mut offset = 8;
    let mut best: Option<(u8, &[u8])> = None;
    while offset + 8 <= end {
        let tag = &bytes[offset..offset + 4];
        let chunk_len = u32::from_be_bytes(bytes[offset + 4..offset + 8].try_into().ok()?) as usize;
        if chunk_len < 8 || offset + chunk_len > end {
            break;
        }
        let data = &bytes[offset + 8..offset + chunk_len];
        if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            let rank = match tag {
                b"ic08" => 0,
                b"ic07" => 1,
                b"ic09" => 2,
                b"ic10" => 3,
                b"ic11" => 4,
                b"ic12" => 5,
                b"ic13" => 6,
                b"ic14" => 7,
                _ => 8,
            };
            if best.is_none_or(|(current, _)| rank < current) {
                best = Some((rank, data));
            }
        }
        offset += chunk_len;
    }
    best.map(|(_, data)| data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_disk_rules::{parse_scope, resolve_scope_with_home};

    const PNG_HEAD: &[u8] = b"\x89PNG\r\n\x1a\nfake-png";

    fn scope_for(root: &Path, app_toml: &str) -> ResolvedScope {
        let file = parse_scope(app_toml).unwrap();
        let (scope, issues) = resolve_scope_with_home(&file, Some(root));
        assert!(issues.is_empty(), "issues: {issues:?}");
        scope
    }

    fn create_bundle(
        root: &Path,
        relative: &str,
        bundle_id: &str,
        name: &str,
        category: Option<&str>,
    ) -> PathBuf {
        let bundle = root.join(relative);
        let contents = bundle.join("Contents");
        fs::create_dir_all(contents.join("Resources")).unwrap();
        let category_entry = category
            .map(|value| format!("<key>LSApplicationCategoryType</key><string>{value}</string>"))
            .unwrap_or_default();
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{bundle_id}</string>
<key>CFBundleName</key><string>{name}</string>
<key>CFBundleIconFile</key><string>icon.icns</string>
{category_entry}
</dict></plist>"#
        );
        fs::write(contents.join("Info.plist"), plist).unwrap();
        let mut icns = Vec::new();
        icns.extend_from_slice(b"icns");
        icns.extend_from_slice(&0u32.to_be_bytes());
        icns.extend_from_slice(b"ic08");
        let chunk_len = (8 + PNG_HEAD.len()) as u32;
        icns.extend_from_slice(&chunk_len.to_be_bytes());
        icns.extend_from_slice(PNG_HEAD);
        let total = icns.len() as u32;
        icns[4..8].copy_from_slice(&total.to_be_bytes());
        fs::write(contents.join("Resources/icon.icns"), icns).unwrap();
        bundle
    }

    #[test]
    fn detects_curated_bundle_by_id_and_name_with_icon() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Demo Agent.app",
            "com.example.demo",
            "Demo Agent",
            None,
        );

        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "demo"
            name = "Demo Agent"
            bundle_ids = ["com.example.demo"]
            roots = [{ id = "dotdir", path = "~/.demo-agent", kind = "data" }]
            [[apps]]
            id = "cli"
            name = "Demo CLI"
            roots = [{ id = "dotdir", path = "~/.demo-cli", kind = "data" }]
            "#,
        );
        fs::create_dir_all(root.join(".demo-cli")).unwrap();

        let apps = detect_installed_apps(&scope, &[root.join("Applications")], Some(root));

        assert_eq!(
            apps.iter().map(|app| app.id.as_str()).collect::<Vec<_>>(),
            vec!["demo", "cli"]
        );
        assert_eq!(apps[0].confidence, ScanAppConfidence::Curated);
        assert_eq!(apps[1].confidence, ScanAppConfidence::Curated);
        let icon = apps[0].icon_data_url.as_deref().unwrap();
        assert!(icon.starts_with("data:image/png;base64,"));
        assert!(apps[1].icon_data_url.is_none());
    }

    #[test]
    fn skips_hidden_and_nested_library_directories() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Demo.app",
            "com.example.demo",
            "Demo",
            None,
        );
        create_bundle(
            root,
            "Library/Application Support/Hidden.app",
            "com.example.demo",
            "Demo",
            None,
        );
        create_bundle(root, ".hidden/Demo.app", "com.example.demo", "Demo", None);

        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "demo"
            name = "Demo"
            bundle_ids = ["com.example.demo"]
            roots = [{ id = "dotdir", path = "~/.demo", kind = "data" }]
            "#,
        );
        let bundles = discover_bundles(&[root.to_path_buf()]);

        assert_eq!(bundles.len(), 1);
        assert_eq!(bundles[0].path, root.join("Applications/Demo.app"));
        let apps = detect_installed_apps(&scope, &[root.to_path_buf()], Some(root));
        assert_eq!(apps.len(), 1);
    }

    #[test]
    fn ignores_unrelated_apps_in_catalog_only_scope() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Other.app",
            "com.example.other",
            "Other",
            None,
        );
        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "demo"
            name = "Demo"
            bundle_ids = ["com.example.demo"]
            roots = [{ id = "dotdir", path = "~/.demo", kind = "data" }]
            "#,
        );

        let apps = detect_installed_apps(&scope, &[root.join("Applications")], Some(root));
        assert!(apps.is_empty());
    }

    #[test]
    fn classifies_unlisted_agent_bundle_and_derives_standard_roots() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Claude.app",
            "com.anthropic.claudefordesktop",
            "Claude",
            None,
        );
        fs::create_dir_all(root.join("Library/Caches/com.anthropic.claudefordesktop")).unwrap();
        fs::create_dir_all(
            root.join("Library/Application Support/com.anthropic.claudefordesktop/sessions"),
        )
        .unwrap();
        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "demo"
            name = "Demo"
            bundle_ids = ["com.example.demo"]
            roots = [{ id = "dotdir", path = "~/.demo", kind = "data" }]
            "#,
        );

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));

        assert_eq!(detected.len(), 1);
        let app = &detected[0];
        assert_eq!(app.confidence, ScanAppConfidence::Detected);
        assert_eq!(app.app.id, "bundle:com.anthropic.claudefordesktop");
        assert_eq!(app.app.name, "Claude");
        assert!(
            app.app
                .roots
                .iter()
                .any(|root| root.kind == AppRootKind::Cache)
        );
        assert!(
            app.app
                .roots
                .iter()
                .any(|root| root.kind == AppRootKind::Data)
        );
    }

    #[test]
    fn marks_weak_generic_bundle_as_candidate() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Foo Agent.app",
            "com.example.fooagent",
            "Foo Agent",
            Some("public.app-category.developer-tools"),
        );
        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "demo"
            name = "Demo"
            bundle_ids = ["com.example.demo"]
            roots = [{ id = "dotdir", path = "~/.demo", kind = "data" }]
            "#,
        );

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));
        let candidate = detected
            .iter()
            .find(|item| item.app.id == "bundle:com.example.fooagent")
            .expect("agent candidate");
        assert_eq!(candidate.confidence, ScanAppConfidence::Candidate);
    }

    #[test]
    fn derives_scoped_electron_and_token_dotdir_roots_from_identity_tokens() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/DeepSeek Harness.app",
            "com.deepseek.dsh",
            "DeepSeek Harness",
            Some("public.app-category.developer-tools"),
        );
        let support = root.join("Library/Application Support/@deepseek-ai/dsh-desktop");
        for dir in ["Cache", "GPUCache", "Code Cache"] {
            fs::create_dir_all(support.join(dir)).unwrap();
        }
        let dotdir = root.join(".dsh");
        for dir in ["sessions", "profiles", "storages"] {
            fs::create_dir_all(dotdir.join(dir)).unwrap();
        }
        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "demo"
            name = "Demo"
            bundle_ids = ["com.example.demo"]
            roots = [{ id = "dotdir", path = "~/.demo", kind = "data" }]
            "#,
        );

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));
        let app = detected
            .iter()
            .find(|item| item.app.id == "bundle:com.deepseek.dsh")
            .expect("deepseek bundle");
        assert_eq!(app.confidence, ScanAppConfidence::Detected);
        let paths: HashSet<PathBuf> = app
            .app
            .roots
            .iter()
            .map(|root| fs::canonicalize(&root.path).unwrap())
            .collect();
        assert!(paths.contains(&fs::canonicalize(&support).unwrap()));
        assert!(paths.contains(&fs::canonicalize(&dotdir).unwrap()));
        assert!(
            app.app
                .roots
                .iter()
                .any(|root| root.id == "bundle:com.deepseek.dsh:derived-app-support")
        );
        assert!(
            app.app
                .roots
                .iter()
                .any(|root| root.id == "bundle:com.deepseek.dsh:derived-dotdir")
        );
    }

    #[test]
    fn rejects_token_named_roots_without_structure_evidence() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Agent Widget.app",
            "com.example.fooagent",
            "Agent Widget",
            Some("public.app-category.developer-tools"),
        );
        fs::create_dir_all(root.join("Library/Application Support/fooagent-desktop/skills/sample"))
            .unwrap();
        let dotdir = root.join(".fooagent");
        fs::create_dir_all(dotdir.join("skills/sample")).unwrap();
        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "demo"
            name = "Demo"
            bundle_ids = ["com.example.demo"]
            roots = [{ id = "dotdir", path = "~/.demo", kind = "data" }]
            "#,
        );

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));
        let app = detected
            .iter()
            .find(|item| item.app.id == "bundle:com.example.fooagent")
            .expect("widget bundle");
        assert_eq!(app.confidence, ScanAppConfidence::Candidate);
        assert!(app.app.roots.is_empty());
    }

    #[test]
    fn ignores_scoped_directory_when_only_vendor_token_matches() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/DeepSeek Chat.app",
            "com.deepseek.chat",
            "DeepSeek Chat",
            Some("public.app-category.developer-tools"),
        );
        let support = root.join("Library/Application Support/@deepseek-ai/dsh-desktop");
        for dir in ["Cache", "GPUCache", "Code Cache"] {
            fs::create_dir_all(support.join(dir)).unwrap();
        }
        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "demo"
            name = "Demo"
            bundle_ids = ["com.example.demo"]
            roots = [{ id = "dotdir", path = "~/.demo", kind = "data" }]
            "#,
        );

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));
        let app = detected
            .iter()
            .find(|item| item.app.id == "bundle:com.deepseek.chat")
            .expect("deepseek chat bundle");
        assert!(!app.app.roots.iter().any(|root| root.path == support));
    }

    #[test]
    fn generic_trailing_bundle_segment_does_not_yield_product_tokens() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Widget Studio.app",
            "com.example.widget.studio",
            "Widget Studio",
            Some("public.app-category.developer-tools"),
        );
        fs::create_dir_all(root.join(".widget-studio/skills/sample-skill")).unwrap();

        let bundles = discover_bundles(&[root.join("Applications")]);
        assert_eq!(bundles.len(), 1);
        assert!(identity_product_tokens(&bundles[0]).is_empty());

        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "demo"
            name = "Demo"
            bundle_ids = ["com.example.demo"]
            roots = [{ id = "dotdir", path = "~/.demo", kind = "data" }]
            "#,
        );
        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));
        assert!(detected.iter().all(|item| {
            item.app.id != "bundle:com.example.widget.studio"
                || item
                    .app
                    .roots
                    .iter()
                    .all(|root| !root.path.ends_with(".widget-studio"))
        }));
    }

    #[test]
    fn does_not_detect_android_studio_as_agent_despite_skills_dir() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Android Studio.app",
            "com.google.android.studio",
            "Android Studio",
            Some("public.app-category.developer-tools"),
        );
        fs::create_dir_all(root.join(".android-studio/skills/sample-skill")).unwrap();
        fs::create_dir_all(root.join(".android/cache")).unwrap();
        fs::write(root.join(".android/analytics.settings"), b"settings").unwrap();
        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "demo"
            name = "Demo"
            bundle_ids = ["com.example.demo"]
            roots = [{ id = "dotdir", path = "~/.demo", kind = "data" }]
            "#,
        );

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));
        assert!(
            detected.iter().all(|item| {
                item.app.id != "bundle:com.google.android.studio"
                    || (item.confidence != ScanAppConfidence::Detected
                        && item
                            .app
                            .roots
                            .iter()
                            .all(|root| !root.path.ends_with(".android-studio")))
            }),
            "android studio must not get token roots or detected confidence"
        );
    }

    #[test]
    fn detects_deepseek_bundle_by_vendor_term() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/DeepSeek Harness.app",
            "com.deepseek.dsh",
            "DeepSeek Harness",
            Some("public.app-category.developer-tools"),
        );
        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "demo"
            name = "Demo"
            bundle_ids = ["com.example.demo"]
            roots = [{ id = "dotdir", path = "~/.demo", kind = "data" }]
            "#,
        );

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));
        let app = detected
            .iter()
            .find(|item| item.app.id == "bundle:com.deepseek.dsh")
            .expect("deepseek bundle");
        assert_eq!(app.confidence, ScanAppConfidence::Detected);
    }

    #[test]
    fn does_not_treat_macpaw_duplicate_finder_as_agent() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Gemini 2.app",
            "com.macpaw.site.Gemini2",
            "Gemini 2",
            None,
        );
        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "demo"
            name = "Demo"
            bundle_ids = ["com.example.demo"]
            roots = [{ id = "dotdir", path = "~/.demo", kind = "data" }]
            "#,
        );

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));
        assert!(detected.is_empty());
    }

    #[test]
    fn derives_multiple_distinct_roots_with_same_suffix() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Nova Agent.app",
            "com.example.nova.terminal",
            "Nova Agent",
            Some("public.app-category.developer-tools"),
        );
        let first = root.join("Library/Application Support/@example-ai/terminal-desktop");
        let second = root.join("Library/Application Support/@example-ai/terminal-cli");
        for dir in [&first, &second] {
            for marker in ["Cache", "GPUCache", "Code Cache"] {
                fs::create_dir_all(dir.join(marker)).unwrap();
            }
        }
        let dot_first = root.join(".terminal");
        let dot_second = root.join(".nova-terminal");
        for dir in [&dot_first, &dot_second] {
            for marker in ["sessions", "profiles", "storages"] {
                fs::create_dir_all(dir.join(marker)).unwrap();
            }
        }
        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "demo"
            name = "Demo"
            bundle_ids = ["com.example.demo"]
            roots = [{ id = "dotdir", path = "~/.demo", kind = "data" }]
            "#,
        );

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));
        let app = detected
            .iter()
            .find(|item| item.app.id == "bundle:com.example.nova.terminal")
            .expect("nova bundle");
        let paths: HashSet<PathBuf> = app
            .app
            .roots
            .iter()
            .map(|root| fs::canonicalize(&root.path).unwrap())
            .collect();
        for expected in [&first, &second, &dot_first, &dot_second] {
            assert!(
                paths.contains(&fs::canonicalize(expected).unwrap()),
                "missing derived root: {}",
                expected.display()
            );
        }
        let ids: HashSet<&str> = app.app.roots.iter().map(|root| root.id.as_str()).collect();
        assert_eq!(ids.len(), app.app.roots.len(), "root ids must be unique");
    }

    #[test]
    fn builtin_claude_code_alias_does_not_claim_claude_desktop() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Claude.app",
            "com.anthropic.claudefordesktop",
            "Claude",
            None,
        );
        fs::create_dir_all(root.join(".claude")).unwrap();
        let support = root.join("Library/Application Support/Claude");
        for marker in ["Cache", "GPUCache", "Code Cache"] {
            fs::create_dir_all(support.join(marker)).unwrap();
        }
        let scope = scope_for(root, crate::builtin::DEFAULT_SCOPE_TOML);

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));
        let cli = detected
            .iter()
            .find(|item| item.app.id == "claude-code")
            .expect("claude-code cli");
        assert_eq!(cli.confidence, ScanAppConfidence::Curated);
        assert!(cli.app.roots.iter().all(|item| item.path != support));

        let desktop = detected
            .iter()
            .find(|item| item.app.id == "bundle:com.anthropic.claudefordesktop")
            .expect("claude desktop");
        assert_eq!(desktop.confidence, ScanAppConfidence::Detected);
        assert!(desktop.app.roots.iter().any(|item| {
            fs::canonicalize(&item.path).unwrap() == fs::canonicalize(&support).unwrap()
        }));
        assert!(
            desktop
                .app
                .roots
                .iter()
                .all(|item| item.path != root.join(".claude"))
        );
    }

    #[test]
    fn curated_app_with_bundle_ids_does_not_match_unrelated_bundle_by_name() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/ChatGPT.app",
            "com.other.chat",
            "ChatGPT",
            None,
        );
        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "codex"
            name = "Codex"
            bundle_ids = ["com.openai.codex"]
            app_names = ["Codex", "ChatGPT"]
            roots = [{ id = "dotdir", path = "~/.codex", kind = "data" }]
            "#,
        );

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));
        assert!(detected.iter().all(|item| item.app.id != "codex"));
    }

    #[test]
    fn ignores_install_path_and_copyright_in_classification() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        let reader = create_bundle(
            root,
            "Applications/AI Assistant Tools/Reader.app",
            "com.example.reader",
            "Reader",
            None,
        );
        let plist = reader.join("Contents/Info.plist");
        let mut content = fs::read_to_string(&plist).unwrap();
        content = content.replace(
            "</dict>",
            "<key>NSHumanReadableCopyright</key><string>Powered by OpenAI and Anthropic</string></dict>",
        );
        fs::write(&plist, content).unwrap();
        create_bundle(
            root,
            "Applications/Installer/Codex Reader.app",
            "com.example.codex.reader",
            "Codex Reader",
            None,
        );
        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "demo"
            name = "Demo"
            bundle_ids = ["com.example.demo"]
            roots = [{ id = "dotdir", path = "~/.demo", kind = "data" }]
            "#,
        );

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));
        assert!(
            detected
                .iter()
                .all(|item| item.app.id != "bundle:com.example.reader")
        );
        let agent = detected
            .iter()
            .find(|item| item.app.id == "bundle:com.example.codex.reader")
            .expect("codex reader still detected");
        assert_eq!(agent.confidence, ScanAppConfidence::Detected);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_dynamic_root_redirected_into_personal_home_tree() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Nova Agent.app",
            "com.example.nova.terminal",
            "Nova Agent",
            Some("public.app-category.developer-tools"),
        );
        let support_target = root.join("Desktop/Support");
        fs::create_dir_all(&support_target).unwrap();
        fs::create_dir_all(root.join("Library")).unwrap();
        std::os::unix::fs::symlink(&support_target, root.join("Library/Application Support"))
            .unwrap();
        let redirected = support_target.join("Terminal Agent");
        for marker in ["Cache", "GPUCache", "Code Cache"] {
            fs::create_dir_all(redirected.join(marker)).unwrap();
        }
        let scope = scope_for(
            root,
            r#"
            version = 2
            [[apps]]
            id = "demo"
            name = "Demo"
            bundle_ids = ["com.example.demo"]
            roots = [{ id = "dotdir", path = "~/.demo", kind = "data" }]
            "#,
        );

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));
        let app = detected
            .iter()
            .find(|item| item.app.id == "bundle:com.example.nova.terminal")
            .expect("nova bundle");
        assert!(app.app.roots.iter().all(|item| {
            fs::canonicalize(&item.path).unwrap() != fs::canonicalize(&redirected).unwrap()
        }));
    }

    #[test]
    fn curated_app_derives_standard_roots_from_identity_seed() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Codex.app",
            "com.openai.codex",
            "Codex",
            None,
        );
        for dir in [
            ".codex",
            ".claude",
            "Library/Caches/com.openai.codex",
            "Library/Application Support/com.openai.codex",
            "Library/Caches/Codex",
            "Library/Application Support/Codex",
            "Library/Application Support/Claude",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        let scope = scope_for(root, crate::builtin::DEFAULT_SCOPE_TOML);

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));
        let codex = detected
            .iter()
            .find(|item| item.app.id == "codex")
            .expect("codex");
        assert_eq!(codex.confidence, ScanAppConfidence::Curated);
        let paths: HashSet<PathBuf> = codex
            .app
            .roots
            .iter()
            .map(|item| fs::canonicalize(&item.path).unwrap())
            .collect();
        for expected in [
            "Library/Caches/com.openai.codex",
            "Library/Application Support/com.openai.codex",
            "Library/Caches/Codex",
            "Library/Application Support/Codex",
        ] {
            assert!(
                paths.contains(&fs::canonicalize(root.join(expected)).unwrap()),
                "missing derived root: {expected}"
            );
        }
        assert!(
            !paths.contains(
                &fs::canonicalize(root.join("Library/Application Support/Claude")).unwrap()
            )
        );
        let cli = detected
            .iter()
            .find(|item| item.app.id == "claude-code")
            .expect("claude-code");
        assert!(
            cli.app
                .roots
                .iter()
                .all(|item| item.path != root.join("Library/Application Support/Claude"))
        );
    }

    #[test]
    fn curated_derivation_respects_explicit_data_cache_root() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Trae CN.app",
            "cn.trae.app",
            "Trae CN",
            None,
        );
        for dir in ["Library/Caches/Trae CN/User", "Library/Caches/Trae"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        let scope = scope_for(root, crate::builtin::DEFAULT_SCOPE_TOML);

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));
        let trae = detected
            .iter()
            .find(|item| item.app.id == "trae-cn")
            .expect("trae-cn");
        let caches = trae
            .app
            .roots
            .iter()
            .find(|item| item.display_path == "~/Library/Caches/Trae CN")
            .expect("explicit caches root");
        assert_eq!(caches.kind, AppRootKind::Data);
        assert!(
            trae.app
                .roots
                .iter()
                .any(|item| item.display_path == "~/Library/Caches/Trae")
        );
    }

    #[test]
    fn detects_cli_data_root_candidate_by_identity_and_structure() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        for dir in [
            ".supermaven/logs",
            ".supermaven/cache",
            ".npm/logs",
            ".npm/cache",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        let scope = scope_for(root, "version = 3");

        let detected = detect_agent_apps(&scope, &[], Some(root));
        let candidate = detected
            .iter()
            .find(|item| item.app.id == "cli:supermaven")
            .expect("supermaven candidate");
        assert_eq!(candidate.confidence, ScanAppConfidence::Candidate);
        assert_eq!(candidate.app.roots.len(), 1);
        assert_eq!(candidate.app.roots[0].display_path, "~/.supermaven");
        assert!(detected.iter().all(|item| item.app.id != "cli:npm"));
    }

    #[test]
    fn rejects_cli_candidate_without_structure_evidence() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join(".supermaven")).unwrap();
        fs::write(root.join(".supermaven/config.json"), b"{}").unwrap();
        let scope = scope_for(root, "version = 3");

        let detected = detect_agent_apps(&scope, &[], Some(root));
        assert!(detected.is_empty());
    }

    #[test]
    fn extracts_preferred_png_chunk_from_icns() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"icns");
        bytes.extend_from_slice(&0u32.to_be_bytes());
        for (tag, payload) in [
            (b"ic07", &b"\x89PNG\r\n\x1a\nsmall"[..]),
            (b"ic08", &b"\x89PNG\r\n\x1a\nlarge"[..]),
        ] {
            bytes.extend_from_slice(tag);
            bytes.extend_from_slice(&((8 + payload.len()) as u32).to_be_bytes());
            bytes.extend_from_slice(payload);
        }
        let total = bytes.len() as u32;
        bytes[4..8].copy_from_slice(&total.to_be_bytes());

        assert_eq!(png_from_icns(&bytes), Some(&b"\x89PNG\r\n\x1a\nlarge"[..]));
        assert!(png_from_icns(b"not-an-icns").is_none());
    }

    #[test]
    fn marks_missing_cli_root_as_residue_and_installed_cli_root_as_retained() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        let scope = scope_for(
            root,
            r#"
            version = 3
            [[apps]]
            id = "kiro"
            name = "Kiro"
            app_names = ["Kiro"]
            roots = [
              { id = "dotdir", path = "~/.kiro", kind = "data" },
              { id = "extension-support", path = "~/Library/Application Support/KiroExtension", kind = "data" },
            ]
            "#,
        );
        fs::create_dir_all(root.join(".kiro")).unwrap();
        fs::write(root.join(".kiro/config.json"), "{}").unwrap();
        fs::create_dir_all(root.join("Library/Application Support/KiroExtension/Data")).unwrap();
        fs::write(
            root.join("Library/Application Support/KiroExtension/Data/state.json"),
            "{}",
        )
        .unwrap();

        let empty_bin = root.join("empty-bin");
        fs::create_dir_all(&empty_bin).unwrap();
        let missing = detect_agent_apps_with_cli_dirs(&scope, &[], Some(root), &[empty_bin]);
        assert_eq!(missing.len(), 1);
        assert!(
            missing[0]
                .app
                .roots
                .iter()
                .all(|root| root.kind == AppRootKind::CliResidue)
        );

        let bin = root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let executable = bin.join("kiro");
        fs::write(&executable, b"#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let installed = detect_agent_apps_with_cli_dirs(&scope, &[], Some(root), &[bin]);
        assert_eq!(installed.len(), 1);
        assert!(
            installed[0]
                .app
                .roots
                .iter()
                .all(|root| root.kind == AppRootKind::CliData)
        );
    }

    #[test]
    fn builtin_qianwen_home_residue_is_detected_as_curated() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        let workspace = root.join("Qianwen/AgentWorkspaces/users/user_guest");
        fs::create_dir_all(workspace.join("default_workspace")).unwrap();
        fs::write(workspace.join("workspace.json"), b"{}").unwrap();
        let scope = scope_for(root, crate::builtin::DEFAULT_SCOPE_TOML);

        let detected = detect_agent_apps_with_cli_dirs(&scope, &[], Some(root), &[]);

        let qianwen = detected
            .iter()
            .find(|item| item.app.id == "qianwen")
            .expect("qianwen curated app");
        assert_eq!(qianwen.confidence, ScanAppConfidence::Curated);
        let home_root = qianwen
            .app
            .roots
            .iter()
            .find(|root| root.display_path == "~/Qianwen")
            .expect("home directory root");
        assert_eq!(home_root.id, "qianwen:home-dir");
        assert_eq!(home_root.kind, AppRootKind::CliResidue);
    }

    #[test]
    fn curated_app_derives_exact_home_directory_root() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("CodeBuddy/Tasks")).unwrap();
        let scope = scope_for(
            root,
            r#"
            version = 3
            [[apps]]
            id = "codebuddy"
            name = "CodeBuddy"
            app_names = ["CodeBuddy"]
            "#,
        );

        let detected = detect_agent_apps_with_cli_dirs(&scope, &[], Some(root), &[]);

        let codebuddy = detected
            .iter()
            .find(|item| item.app.id == "codebuddy")
            .expect("codebuddy curated app");
        assert_eq!(codebuddy.confidence, ScanAppConfidence::Curated);
        let home_root = codebuddy
            .app
            .roots
            .iter()
            .find(|root| root.display_path == "~/CodeBuddy")
            .expect("home directory root");
        assert_eq!(home_root.id, "codebuddy:home-dir");
        assert_eq!(home_root.kind, AppRootKind::CliResidue);
    }

    #[test]
    fn classifies_qianwen_bundle_and_derives_home_and_support_roots() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Qianwen.app",
            "com.qianwen.mac",
            "Qianwen",
            Some("public.app-category.productivity"),
        );
        fs::create_dir_all(root.join("Qianwen/AgentWorkspaces/users/user_guest")).unwrap();
        let support = root.join("Library/Application Support/Qianwen");
        fs::create_dir_all(support.join("qwen-agent/sessions")).unwrap();
        let scope = scope_for(root, "version = 3");

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));

        let qianwen = detected
            .iter()
            .find(|item| item.app.id == "bundle:com.qianwen.mac")
            .expect("qianwen bundle");
        assert_eq!(qianwen.confidence, ScanAppConfidence::Detected);
        let paths: HashSet<PathBuf> = qianwen
            .app
            .roots
            .iter()
            .map(|root| fs::canonicalize(&root.path).unwrap())
            .collect();
        assert!(paths.contains(&fs::canonicalize(root.join("Qianwen")).unwrap()));
        assert!(paths.contains(&fs::canonicalize(&support).unwrap()));
        assert!(
            qianwen
                .app
                .roots
                .iter()
                .all(|root| root.kind == AppRootKind::Data)
        );
    }

    #[test]
    fn derives_token_matched_home_directory_with_structure_evidence() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        create_bundle(
            root,
            "Applications/Nova Agent.app",
            "com.example.nova.terminal",
            "Nova Agent",
            Some("public.app-category.developer-tools"),
        );
        for base in [root.join("terminal"), root.join("Documents/terminal")] {
            for marker in ["Cache", "GPUCache", "Code Cache"] {
                fs::create_dir_all(base.join(marker)).unwrap();
            }
        }
        let scope = scope_for(root, "version = 3");

        let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(root));

        let app = detected
            .iter()
            .find(|item| item.app.id == "bundle:com.example.nova.terminal")
            .expect("nova bundle");
        let home_root = app
            .app
            .roots
            .iter()
            .find(|root| root.display_path == "~/terminal")
            .expect("token matched home root");
        assert_eq!(
            home_root.id,
            "bundle:com.example.nova.terminal:derived-home-dir"
        );
        let documents_root = app
            .app
            .roots
            .iter()
            .find(|root| root.display_path == "~/Documents/terminal")
            .expect("token matched documents root");
        assert_eq!(
            documents_root.id,
            "bundle:com.example.nova.terminal:derived-documents-dir"
        );
    }

    #[test]
    fn detects_unbundled_home_directory_candidate_by_identity_and_structure() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("Qianwen/AgentWorkspaces/users/user_guest")).unwrap();
        fs::create_dir_all(root.join("Doubao/chats")).unwrap();
        fs::create_dir_all(root.join("Doubao/skills")).unwrap();
        fs::create_dir_all(root.join("Documents/Supermaven/logs")).unwrap();
        fs::create_dir_all(root.join("Documents/Supermaven/cache")).unwrap();
        let scope = scope_for(root, "version = 3");

        let detected = detect_agent_apps(&scope, &[], Some(root));

        let qianwen = detected
            .iter()
            .find(|item| item.app.id == "home:qianwen")
            .expect("unbundled home qianwen candidate");
        assert_eq!(qianwen.confidence, ScanAppConfidence::Candidate);
        assert_eq!(qianwen.app.roots.len(), 1);
        assert_eq!(qianwen.app.roots[0].display_path, "~/Qianwen");
        assert_eq!(qianwen.app.roots[0].kind, AppRootKind::CliResidue);
        let supermaven = detected
            .iter()
            .find(|item| item.app.id == "documents:supermaven")
            .expect("unbundled documents candidate");
        assert_eq!(supermaven.confidence, ScanAppConfidence::Candidate);
        assert_eq!(
            supermaven.app.roots[0].display_path,
            "~/Documents/Supermaven"
        );
        assert_eq!(
            supermaven.app.roots[0].id,
            "documents:supermaven:documents-dir"
        );
        assert_eq!(supermaven.app.roots[0].kind, AppRootKind::CliResidue);
        assert!(detected.iter().all(|item| item.app.id != "home:doubao"));
    }

    #[test]
    fn builtin_curated_apps_derive_documents_directory_roots() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let root = temp.path();
        for dir in [
            "Documents/Codex/2026-12-20/new-chat/work",
            "Documents/Qoder",
            "Documents/Trae-CN/default",
            "Documents/deepseek-harness/default-workspace",
            "Documents/qwen-agent/anonymous/workspace/default",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        let scope = scope_for(root, crate::builtin::DEFAULT_SCOPE_TOML);

        let detected = detect_agent_apps_with_cli_dirs(&scope, &[], Some(root), &[]);

        for (app_id, display_path) in [
            ("codex", "~/Documents/Codex"),
            ("qoder", "~/Documents/Qoder"),
            ("trae-cn", "~/Documents/Trae-CN"),
            ("deepseek-harness", "~/Documents/deepseek-harness"),
            ("qianwen", "~/Documents/qwen-agent"),
        ] {
            let app = detected
                .iter()
                .find(|item| item.app.id == app_id)
                .unwrap_or_else(|| panic!("missing app: {app_id}"));
            let documents_root = app
                .app
                .roots
                .iter()
                .find(|root| root.display_path == display_path)
                .unwrap_or_else(|| panic!("missing documents root for {app_id}: {display_path}"));
            assert_eq!(documents_root.id, format!("{app_id}:documents-dir"));
            assert_eq!(documents_root.kind, AppRootKind::CliResidue);
        }
    }
}
