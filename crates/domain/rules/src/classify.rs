//! 内置启发式分类器：不依赖名称白名单，按名称语义、结构线索与文件魔数把应用数据根内的条目
//! 分为建议清理项与建议保留项。分类结果只用于生成扫描报告，不直接触发清理。

use crate::{MagicKind, RiskLevel, detect_magic};

const CONFIG_AND_DATA_EXTENSIONS: &[&str] = &[
    "json",
    "jsonl",
    "toml",
    "yaml",
    "yml",
    "plist",
    "ini",
    "conf",
    "cfg",
    "lock",
    "db",
    "sqlite",
    "sqlite3",
    "ldb",
    "leveldb",
    "db-wal",
    "db-shm",
    "sqlite-wal",
    "sqlite-shm",
    "pem",
    "key",
    "crt",
    "cer",
    "p12",
];

const ARCHIVE_EXTENSIONS: &[&str] = &[
    "zip", "dmg", "pkg", "gz", "tgz", "tar", "xz", "7z", "rar", "vsix", "crx", "exe", "msi",
];

const UPDATE_TOKENS: &[&str] = &[
    "update",
    "updates",
    "updater",
    "download",
    "downloads",
    "installer",
    "pending",
];

const CONTAINER_NAMES: &[(&str, &str)] = &[
    ("default", "Chromium 配置与缓存容器"),
    ("partitions", "Chromium 配置与缓存容器"),
    ("profiles", "应用配置容器"),
    ("profile", "应用配置容器"),
    ("app", "应用运行数据容器"),
    ("sandboxruntime", "沙箱运行时"),
];

const CHROMIUM_CONTAINER_MARKERS: &[&str] = &[
    "preferences",
    "local state",
    "local storage",
    "session storage",
    "cookies",
    "cache",
    "code cache",
    "gpucache",
    "service worker",
    "indexeddb",
    "network",
    "shared dictionary",
    "crashpad",
    "dips",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Classification {
    Cleanable(CleanableMatch),
    Retained(RetainedMatch),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanableMatch {
    pub category: &'static str,
    pub purpose: String,
    pub risk: RiskLevel,
    pub default_selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetainedMatch {
    pub category: &'static str,
    pub purpose: String,
    pub traverse: bool,
    pub significant: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct ClassifyInput<'a> {
    pub name: &'a str,
    pub is_file: bool,
    pub magic: Option<&'a [u8]>,
    /// Chromium/Electron 配置容器内部只按目录发现缓存，不对内部零散文件做清理分类，
    /// 避免把 LevelDB、特性数据库等内部 `LOG` 文件误当成应用日志。
    pub inside_chromium_profile: bool,
}

/// 判断一个条目应该进入建议清理项还是建议保留项。
pub fn classify_entry(input: &ClassifyInput<'_>) -> Classification {
    let info = NameInfo::new(input.name);
    if input.name.to_ascii_lowercase().ends_with(".app") {
        return Classification::Retained(retained("runtime", "应用程序包", false, true));
    }
    let allow_cleanable = !(input.is_file && input.inside_chromium_profile)
        && !has_high_confidence_retained_signal(&info, input.is_file, input.magic);
    if allow_cleanable
        && let Some(cleanable) = classify_cleanable(&info, input.is_file, input.magic)
    {
        return Classification::Cleanable(cleanable);
    }
    Classification::Retained(classify_retained(&info, input.is_file, input.magic))
}

/// 高置信保留信号优先于缓存/日志等可清理词，避免 `sessions_cache`、`projects_cache`、
/// `logs.db` 这类混合名称被误判为默认勾选的可清理项。
fn has_high_confidence_retained_signal(
    info: &NameInfo,
    is_file: bool,
    magic: Option<&[u8]>,
) -> bool {
    if is_sensitive_storage(info) || magic_is_sqlite(magic) {
        return true;
    }
    if info.has_any(&[
        "auth",
        "credential",
        "credentials",
        "keyblob",
        "keychain",
        "bdticket",
        "token",
        "tokens",
        "cookie",
        "cookies",
        "secret",
        "secrets",
        "password",
        "passwd",
        "jwt",
        "login",
        "session",
        "sessions",
        "conversation",
        "conversations",
        "history",
        "snapshot",
        "snapshots",
        "transcript",
        "transcripts",
        "memory",
        "memories",
        "brain",
        "project",
        "projects",
        "workspace",
        "workspaces",
        "worktree",
        "worktrees",
        "sites",
        "task",
        "tasks",
        "projectworkspaces",
        "workspacestorage",
        "plugin",
        "plugins",
        "skill",
        "skills",
        "builtin",
        "builtinskills",
        "toolhost",
        "prompt",
        "prompts",
        "instruction",
        "instructions",
        "workflow",
        "workflows",
        "agent",
        "agents",
        "registry",
        "db",
        "leveldb",
    ]) {
        return true;
    }
    if info.has_any(&[
        "runtime",
        "runtimes",
        "node",
        "node_modules",
        "modules",
        "package",
        "packages",
        "binary",
        "binaries",
        "bin",
        "lib",
        "libs",
        "vendor",
        "vendors",
        "envs",
        "environment",
        "environments",
        "sidecar",
        "repl",
        "bundled",
        "resources",
    ]) {
        return true;
    }
    if (info.has_any(&["local"]) && info.has_any(&["models"]))
        || info.compact_is("webstorage")
        || info.compact_is("sandboxenvsdir")
        || info.compact_is("mcp")
        || info.compact_is("mcps")
        || info.compact_is("config")
        || info.compact_is("configs")
        || info.compact_is("settings")
        || info.compact_is("preferences")
        || info.has_any(&["permission", "security", "argv", "keybindings"])
    {
        return true;
    }
    if (!is_file && info.extension_is(&["db", "sqlite", "sqlite3", "ldb", "leveldb"]))
        || (is_file && info.extension_is(CONFIG_AND_DATA_EXTENSIONS))
    {
        return true;
    }
    false
}

/// 判断目录的子项名称是否具备 Chromium/Electron 配置容器特征。
pub fn looks_like_chromium_container(children: &[String]) -> bool {
    let hits = children
        .iter()
        .filter(|name| {
            let compact = compact_lowercase(name);
            CHROMIUM_CONTAINER_MARKERS.iter().any(|marker| {
                let marker_compact = compact_lowercase(marker);
                compact == marker_compact || compact.contains(&marker_compact)
            })
        })
        .count();
    hits >= 2
}

struct NameInfo {
    compact: String,
    tokens: Vec<String>,
    extension: Option<String>,
}

impl NameInfo {
    fn new(name: &str) -> Self {
        let compact = compact_lowercase(name);
        let tokens = split_tokens(name);
        let extension = file_extension(name);
        Self {
            compact,
            tokens,
            extension,
        }
    }

    fn has(&self, token: &str) -> bool {
        self.tokens.iter().any(|candidate| candidate == token)
    }

    fn has_any(&self, tokens: &[&str]) -> bool {
        tokens.iter().any(|token| self.has(token))
    }

    fn compact_is(&self, value: &str) -> bool {
        self.compact == value
    }

    fn compact_contains(&self, value: &str) -> bool {
        self.compact.contains(value)
    }

    fn extension_is(&self, values: &[&str]) -> bool {
        self.extension
            .as_deref()
            .is_some_and(|extension| values.contains(&extension))
    }
}

fn compact_lowercase(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

fn split_tokens(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut tokens = Vec::new();
    let mut current = String::new();

    for (index, character) in chars.iter().enumerate() {
        if !character.is_ascii_alphanumeric() {
            flush_token(&mut tokens, &mut current);
            continue;
        }

        let previous = index.checked_sub(1).and_then(|i| chars.get(i)).copied();
        let next = chars.get(index + 1).copied();
        let starts_new_token = if current.is_empty() {
            false
        } else if character.is_ascii_uppercase() {
            let previous_lower_or_digit =
                previous.is_some_and(|prev| prev.is_ascii_lowercase() || prev.is_ascii_digit());
            let acronym_ends = previous.is_some_and(|prev| prev.is_ascii_uppercase())
                && next.is_some_and(|next| next.is_ascii_lowercase());
            previous_lower_or_digit || acronym_ends
        } else {
            false
        };

        if starts_new_token {
            flush_token(&mut tokens, &mut current);
        }
        current.push(character.to_ascii_lowercase());
    }
    flush_token(&mut tokens, &mut current);
    tokens
}

fn flush_token(tokens: &mut Vec<String>, current: &mut String) {
    if !current.is_empty() {
        tokens.push(std::mem::take(current));
    }
}

fn file_extension(name: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    let dot = lower.rfind('.')?;
    if dot == 0 || dot + 1 == lower.len() {
        return None;
    }
    Some(lower[dot + 1..].to_string())
}

fn classify_cleanable(
    info: &NameInfo,
    is_file: bool,
    magic: Option<&[u8]>,
) -> Option<CleanableMatch> {
    if is_file {
        classify_cleanable_file(info, magic)
    } else {
        classify_cleanable_directory(info)
    }
}

fn classify_cleanable_directory(info: &NameInfo) -> Option<CleanableMatch> {
    if info.has_any(&["tmp", "temp"]) {
        return Some(safe("temp", "临时目录"));
    }
    if (info.has("service") && info.has("worker")) || info.compact_contains("serviceworker") {
        return Some(regenerable("service-worker", "Service Worker 缓存"));
    }
    if info.has_any(&["crash", "crashes", "crashpad", "breakpad", "dump", "dumps"]) {
        return Some(safe("crash", "崩溃报告缓存"));
    }
    if info.has_any(&["diagnostic", "diagnostics"]) {
        return Some(safe("diagnostic", "诊断信息"));
    }
    if info.has("telemetry") {
        if info.has("pending") {
            return Some(regenerable("telemetry", "待上报事件缓存"));
        }
        return Some(regenerable("telemetry", "遥测缓存"));
    }
    if info.has("sentry") {
        return Some(regenerable("diagnostic", "崩溃与诊断缓存"));
    }
    if info.has_any(&["log", "logs"]) {
        return Some(safe("logs", "日志"));
    }
    if info.has_update_target() {
        let purpose = if info.has("pending") && !info.has("telemetry") {
            "待安装更新包"
        } else {
            "更新下载包"
        };
        return Some(regenerable("update", purpose));
    }
    if info.has_any(&["download", "downloads"]) {
        return Some(regenerable("download", "下载缓存"));
    }
    if info.has_any(&["cache", "caches", "cached"]) || info.compact_contains("cache") {
        return Some(cache_match(info));
    }
    None
}

fn classify_cleanable_file(info: &NameInfo, magic: Option<&[u8]>) -> Option<CleanableMatch> {
    let extension = info.extension.as_deref();
    if extension == Some("log") {
        return Some(safe("logs", "日志"));
    }
    if info.has_any(&["log", "logs"]) && !info.extension_is(CONFIG_AND_DATA_EXTENSIONS) {
        return Some(safe("logs", "日志"));
    }
    if matches!(extension, Some("tmp" | "temp"))
        || (info.has_any(&["tmp", "temp"]) && extension.is_none())
    {
        return Some(safe("temp", "临时文件"));
    }
    if matches!(extension, Some("dmp" | "mdmp" | "crash")) {
        return Some(safe("crash", "崩溃报告"));
    }
    if let Some(extension) = extension
        && ARCHIVE_EXTENSIONS.contains(&extension)
        && info.has_any(UPDATE_TOKENS)
        && archive_magic_matches(extension, magic)
    {
        let purpose = if extension == "zip" && info.has("update") {
            "更新包副本"
        } else if info.has_any(&["download", "downloads"]) {
            "下载包"
        } else {
            "更新下载包"
        };
        return Some(regenerable("update", purpose));
    }
    if extension == Some("cache") {
        return Some(safe("cache", "缓存"));
    }
    None
}

fn archive_magic_matches(extension: &str, magic: Option<&[u8]>) -> bool {
    match extension {
        "zip" | "vsix" | "crx" => magic.is_some_and(|head| detect_magic(head) == MagicKind::Zip),
        "gz" | "tgz" => magic.is_some_and(|head| detect_magic(head) == MagicKind::Gzip),
        _ => true,
    }
}

impl NameInfo {
    fn has_update_target(&self) -> bool {
        if self.has("telemetry") {
            return false;
        }
        if self.has("installer") || self.compact_is("update") || self.compact_is("updates") {
            return true;
        }
        if self.has("pending") {
            return true;
        }
        self.has("update")
            && self.has_any(&[
                "download",
                "downloads",
                "data",
                "package",
                "packages",
                "cache",
                "pending",
                "installer",
            ])
    }
}

fn cache_match(info: &NameInfo) -> CleanableMatch {
    let purpose = if info.compact_contains("gecko") {
        "Web 资源缓存"
    } else if info.has("code") {
        "代码缓存"
    } else if info.has_any(&["gpu", "shader", "shaders", "dawn", "graphite", "webgpu"]) {
        "GPU 缓存"
    } else if info.has_any(&["web", "browser"]) {
        "Web 资源缓存"
    } else if info.compact_is("cache") {
        "应用缓存"
    } else if info.has("cached") {
        "缓存数据"
    } else {
        "缓存"
    };
    let is_regenerable = info.has_any(&[
        "profile",
        "profiles",
        "config",
        "configuration",
        "configurations",
        "extension",
        "extensions",
        "vsix",
        "vsixs",
        "crx",
        "storage",
        "model",
        "models",
        "autofill",
        "optimization",
        "persistent",
    ]);
    if is_regenerable {
        regenerable("cache", purpose)
    } else {
        safe("cache", purpose)
    }
}

fn classify_retained(info: &NameInfo, is_file: bool, magic: Option<&[u8]>) -> RetainedMatch {
    if is_file {
        classify_retained_file(info, magic)
    } else {
        classify_retained_directory(info)
    }
}

fn classify_retained_directory(info: &NameInfo) -> RetainedMatch {
    if is_sensitive_storage(info) {
        return retained("user-storage", "用户数据与本地存储", false, true);
    }
    if info.has_any(&["db", "leveldb"])
        || info.extension_is(&["db", "sqlite", "sqlite3", "ldb", "leveldb"])
    {
        return retained("database", "数据库", false, true);
    }
    if info.compact_is("webstorage") {
        return retained("user-storage", "用户数据与本地存储", true, true);
    }
    if info.compact_is("user") || info.compact_is("users") {
        return retained("user-storage", "用户数据容器", true, true);
    }
    if info.compact_is("data")
        || info.compact_is("storage")
        || info.compact_is("storages")
        || info.compact_is("sdkstorage")
    {
        return retained("user-storage", "用户数据与本地存储", true, true);
    }
    if info.compact_is("sandboxenvsdir") {
        return retained("container", "沙箱运行时", true, true);
    }
    if let Some((_, purpose)) = CONTAINER_NAMES
        .iter()
        .find(|(name, _)| info.compact_is(name))
    {
        return retained("container", purpose, true, true);
    }
    if info.has_any(&["databases", "database", "sqlite"]) {
        return retained("database", "用户数据与本地存储", false, true);
    }
    if info.has_any(&[
        "attachment",
        "attachments",
        "blob",
        "blobs",
        "backup",
        "backups",
    ]) {
        return retained("user-data", "用户数据与本地存储", false, true);
    }
    if info.has_any(&[
        "auth",
        "credential",
        "credentials",
        "keyblob",
        "keychain",
        "bdticket",
        "token",
        "tokens",
        "cookie",
        "cookies",
        "secret",
        "secrets",
        "password",
        "passwd",
        "jwt",
        "login",
    ]) {
        return retained("credential", "登录凭据与密钥", false, true);
    }
    if info.has_any(&["session", "sessions", "conversation", "conversations"]) {
        return retained("session", "会话数据", false, true);
    }
    if info.has_any(&[
        "history",
        "snapshot",
        "snapshots",
        "transcript",
        "transcripts",
    ]) {
        return retained("session", "会话数据", false, true);
    }
    if info.has_any(&["memory", "memories", "brain"]) {
        return retained("memory", "记忆数据", false, true);
    }
    if info.has_any(&[
        "project",
        "projects",
        "workspace",
        "workspaces",
        "worktree",
        "worktrees",
        "work",
        "task",
        "tasks",
        "sites",
        "projectworkspaces",
        "workspacestorage",
    ]) {
        return retained("project", "项目与工作区", false, true);
    }
    if info.has_any(&[
        "plugin",
        "plugins",
        "extension",
        "extensions",
        "skill",
        "skills",
        "builtin",
        "builtinskills",
        "mcp",
        "mcps",
        "toolhost",
        "prompt",
        "prompts",
        "instruction",
        "instructions",
        "workflow",
        "workflows",
        "agent",
        "agents",
        "registry",
    ]) {
        return retained("plugin", "插件、扩展与技能", false, true);
    }
    if info.has_any(&[
        "config",
        "configs",
        "configuration",
        "settings",
        "preferences",
    ]) {
        return retained("config", "用户配置", false, true);
    }
    if info.has_any(&["permission", "security", "argv", "keybindings"]) {
        return retained("config", "用户配置", false, true);
    }
    if info.has_any(&[
        "runtime",
        "runtimes",
        "node",
        "node_modules",
        "modules",
        "package",
        "packages",
        "binary",
        "binaries",
        "bin",
        "lib",
        "libs",
        "vendor",
        "vendors",
        "envs",
        "environment",
        "environments",
        "model",
        "models",
        "sidecar",
        "repl",
        "bundled",
        "resources",
    ]) {
        return retained("runtime", "运行时与依赖", false, true);
    }
    if info.has_any(&["local", "storage", "user", "data", "shared", "saman"]) {
        return retained("user-storage", "用户数据与本地存储", true, true);
    }
    retained("unknown", "未识别目录", true, false)
}

fn is_sensitive_storage(info: &NameInfo) -> bool {
    info.compact_is("localstorage")
        || info.compact_is("sessionstorage")
        || info.compact_is("indexeddb")
        || info.compact_is("sharedstorage")
        || info.compact_is("sharedprotodb")
        || info.compact_is("dips")
        || info.compact_is("transportsecurity")
        || info.compact_is("trusttokens")
        || info.compact_is("networkpersistentstate")
        || info.compact.starts_with("saman")
}

fn classify_retained_file(info: &NameInfo, magic: Option<&[u8]>) -> RetainedMatch {
    if is_sensitive_storage(info) {
        return retained("user-storage", "用户数据与本地存储", false, true);
    }
    if info.has_any(&[
        "auth",
        "credential",
        "credentials",
        "keyblob",
        "keychain",
        "bdticket",
        "token",
        "tokens",
        "cookie",
        "cookies",
        "secret",
        "secrets",
        "password",
        "passwd",
        "jwt",
        "login",
    ]) {
        return retained("credential", "登录凭据与密钥", false, true);
    }
    if info.has_any(&["session", "sessions", "conversation", "conversations"]) {
        return retained("session", "会话数据", false, true);
    }
    if info.has_any(&[
        "history",
        "snapshot",
        "snapshots",
        "transcript",
        "transcripts",
    ]) {
        return retained("session", "会话数据", false, true);
    }
    if info.has_any(&["memory", "memories", "brain"]) {
        return retained("memory", "记忆数据", false, true);
    }
    if info.has_any(&[
        "plugin",
        "plugins",
        "extension",
        "extensions",
        "skill",
        "skills",
        "mcp",
        "mcps",
    ]) {
        return retained("plugin", "插件、扩展与技能", false, true);
    }
    if info.extension_is(&[
        "db",
        "sqlite",
        "sqlite3",
        "ldb",
        "leveldb",
        "db-wal",
        "db-shm",
        "sqlite-wal",
        "sqlite-shm",
    ]) || magic_is_sqlite(magic)
    {
        let purpose = if magic_is_sqlite(magic) {
            "SQLite 数据库"
        } else {
            "数据库"
        };
        return retained("database", purpose, false, true);
    }
    if info.extension_is(CONFIG_AND_DATA_EXTENSIONS)
        || info.has_any(&[
            "config",
            "configs",
            "configuration",
            "settings",
            "preferences",
            "state",
            "installation",
            "device",
            "permission",
            "security",
            "argv",
            "keybindings",
        ])
    {
        return retained("config", "用户配置", false, true);
    }
    if info.has_any(&[
        "runtime",
        "runtimes",
        "node",
        "node_modules",
        "modules",
        "package",
        "packages",
        "binary",
        "binaries",
        "bin",
        "lib",
        "libs",
        "vendor",
        "vendors",
        "models",
        "sidecar",
    ]) {
        return retained("runtime", "运行时与依赖", false, true);
    }
    let purpose = magic_purpose(magic);
    retained("unknown", purpose, false, false)
}

fn magic_is_sqlite(magic: Option<&[u8]>) -> bool {
    magic.is_some_and(|head| detect_magic(head) == MagicKind::Sqlite)
}

fn magic_purpose(magic: Option<&[u8]>) -> &'static str {
    match magic.map(detect_magic) {
        Some(MagicKind::Zip) => "压缩包",
        Some(MagicKind::Sqlite) => "SQLite 数据库",
        Some(MagicKind::Plist) => "属性列表",
        Some(MagicKind::MachO) => "可执行文件",
        Some(MagicKind::Gzip) => "压缩数据",
        _ => "未识别文件",
    }
}

fn safe(category: &'static str, purpose: &str) -> CleanableMatch {
    CleanableMatch {
        category,
        purpose: purpose.to_string(),
        risk: RiskLevel::Safe,
        default_selected: true,
    }
}

fn regenerable(category: &'static str, purpose: &str) -> CleanableMatch {
    CleanableMatch {
        category,
        purpose: purpose.to_string(),
        risk: RiskLevel::Regenerable,
        default_selected: false,
    }
}

fn retained(
    category: &'static str,
    purpose: &str,
    traverse: bool,
    significant: bool,
) -> RetainedMatch {
    RetainedMatch {
        category,
        purpose: purpose.to_string(),
        traverse,
        significant,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classify(name: &str, is_file: bool) -> Classification {
        classify_with_magic(name, is_file, None)
    }

    fn classify_with_magic(name: &str, is_file: bool, magic: Option<&[u8]>) -> Classification {
        classify_entry(&ClassifyInput {
            name,
            is_file,
            magic,
            inside_chromium_profile: false,
        })
    }

    fn cleanable(name: &str, is_file: bool) -> CleanableMatch {
        match classify(name, is_file) {
            Classification::Cleanable(cleanable) => cleanable,
            Classification::Retained(retained) => panic!("expected cleanable, got {retained:?}"),
        }
    }

    fn retained(name: &str, is_file: bool) -> RetainedMatch {
        match classify(name, is_file) {
            Classification::Retained(retained) => retained,
            Classification::Cleanable(cleanable) => panic!("expected retained, got {cleanable:?}"),
        }
    }

    #[test]
    fn classifies_cache_names_without_a_fixed_whitelist() {
        for name in [
            "Cache",
            "gecko_cache",
            "Code Cache",
            "GPUCache",
            "DawnGraphiteCache",
            "hub_event_cache",
            "local_cache",
            "CachedData",
            "__pycache__",
        ] {
            let matched = cleanable(name, false);
            assert_eq!(matched.risk, RiskLevel::Safe, "{name}");
            assert!(matched.default_selected, "{name}");
        }
        assert_eq!(cleanable("gecko_cache", false).purpose, "Web 资源缓存");
        assert_eq!(cleanable("Code Cache", false).purpose, "代码缓存");
        assert_eq!(cleanable("GPUCache", false).purpose, "GPU 缓存");
        assert_eq!(cleanable("Cache", false).purpose, "应用缓存");

        for name in [
            "CachedProfilesData",
            "CachedConfigurations",
            "CachedExtensionVSIXs",
            "component_crx_cache",
            "extensions_crx_cache",
            "storage-cache",
            "models_cache",
        ] {
            let matched = cleanable(name, false);
            assert_eq!(matched.risk, RiskLevel::Regenerable, "{name}");
            assert!(!matched.default_selected, "{name}");
        }
    }

    #[test]
    fn classifies_logs_temp_crash_update_and_service_worker_dirs() {
        assert_eq!(cleanable("logs", false).purpose, "日志");
        assert_eq!(cleanable("tmp", false).purpose, "临时目录");
        assert_eq!(cleanable("ClipboardTemp", false).purpose, "临时目录");
        assert_eq!(cleanable("Crashpad", false).purpose, "崩溃报告缓存");
        assert_eq!(cleanable("diagnostics", false).purpose, "诊断信息");
        assert_eq!(
            cleanable("Service Worker", false).purpose,
            "Service Worker 缓存"
        );
        assert_eq!(cleanable("update_downloads", false).purpose, "更新下载包");
        assert_eq!(cleanable("pending", false).purpose, "待安装更新包");
        assert_eq!(
            cleanable("pending-telemetry", false).purpose,
            "待上报事件缓存"
        );
        assert_eq!(cleanable("updates", false).risk, RiskLevel::Regenerable);
        assert!(!cleanable("updates", false).default_selected);
    }

    #[test]
    fn classifies_files_by_extension_and_magic() {
        assert_eq!(cleanable("daemon.old.log", true).purpose, "日志");
        assert_eq!(cleanable("scratch.tmp", true).purpose, "临时文件");
        assert_eq!(cleanable("crash.dmp", true).purpose, "崩溃报告");

        let update_zip = match classify_with_magic("update.zip", true, Some(b"PK\x03\x04rest")) {
            Classification::Cleanable(matched) => matched,
            other => panic!("expected cleanable, got {other:?}"),
        };
        assert_eq!(update_zip.purpose, "更新包副本");
        assert_eq!(update_zip.risk, RiskLevel::Regenerable);

        match classify_with_magic("update.zip", true, Some(b"not a zip")) {
            Classification::Retained(matched) => assert_eq!(matched.purpose, "未识别文件"),
            other => panic!("expected retained, got {other:?}"),
        }
        let backup = match classify_with_magic("backup.zip", true, Some(b"PK\x03\x04rest")) {
            Classification::Retained(matched) => matched,
            other => panic!("expected retained, got {other:?}"),
        };
        assert_eq!(backup.purpose, "压缩包");
    }

    #[test]
    fn retains_sessions_credentials_config_plugins_and_runtime_dependencies() {
        let cases = [
            ("sessions", "会话数据", false),
            ("archived_sessions", "会话数据", false),
            ("memories", "记忆数据", false),
            ("projects", "项目与工作区", false),
            ("projects", "项目与工作区", false),
            ("plugins", "插件、扩展与技能", false),
            ("extensions", "插件、扩展与技能", false),
            ("Cookies", "登录凭据与密钥", false),
            ("auth.json", "登录凭据与密钥", false),
            ("settings.json", "用户配置", false),
            ("node_modules", "运行时与依赖", false),
            ("packages", "运行时与依赖", false),
            ("local-models", "运行时与依赖", false),
            ("local_storage", "用户数据与本地存储", false),
        ];
        for (name, purpose, traverse) in cases {
            let matched = retained(name, false);
            assert_eq!(matched.purpose, purpose, "{name}");
            assert_eq!(matched.traverse, traverse, "{name}");
            assert!(matched.significant, "{name}");
        }

        assert_eq!(retained("settings.json", true).purpose, "用户配置");
        assert_eq!(retained("notes.txt", true).purpose, "未识别文件");
        assert_eq!(retained("Cookies", true).purpose, "登录凭据与密钥");
    }

    #[test]
    fn marks_containers_for_traversal_but_prunes_retained_sinks() {
        for name in [
            "Default",
            "Partitions",
            "User",
            "profiles",
            "sandbox_runtime",
            "WebStorage",
        ] {
            let matched = retained(name, false);
            assert!(matched.traverse, "{name}");
        }
        for name in [
            "sessions",
            "projects",
            "plugins",
            "node_modules",
            "local_storage",
        ] {
            let matched = retained(name, false);
            assert!(!matched.traverse, "{name}");
        }
        assert_eq!(
            retained("Default", false).purpose,
            "Chromium 配置与缓存容器"
        );
        assert_eq!(retained("sandbox_runtime", false).purpose, "沙箱运行时");
    }

    #[test]
    fn retains_application_bundles_database_dirs_and_chromium_internal_files() {
        let bundle = retained("Codex Computer Use.app", false);
        assert_eq!(bundle.purpose, "应用程序包");
        assert!(!bundle.traverse);

        let database = retained("AvailabilityDB", false);
        assert_eq!(database.purpose, "数据库");
        assert!(!database.traverse);

        let leveldb = retained("LevelDB", false);
        assert_eq!(leveldb.purpose, "数据库");
        assert!(!leveldb.traverse);

        let internal_log = classify_entry(&ClassifyInput {
            name: "000008.log",
            is_file: true,
            magic: None,
            inside_chromium_profile: true,
        });
        match internal_log {
            Classification::Retained(matched) => assert_eq!(matched.purpose, "未识别文件"),
            other => panic!("expected retained, got {other:?}"),
        }
    }

    #[test]
    fn prefers_high_confidence_retained_signals_over_cleanable_names() {
        for name in [
            "sessions_cache",
            "projects_cache",
            "plugins-cache",
            "auth_cache",
            "node_modules_cache",
            "local-models-cache",
        ] {
            let matched = retained(name, false);
            assert!(matched.significant, "{name}");
        }
        match classify_with_magic("logs.db", true, Some(b"SQLite format 3\0")) {
            Classification::Retained(matched) => assert_eq!(matched.purpose, "SQLite 数据库"),
            other => panic!("expected retained, got {other:?}"),
        }
        assert_eq!(
            cleanable("models_cache", false).risk,
            RiskLevel::Regenerable
        );
    }

    #[test]
    fn detects_chromium_container_structure() {
        let children = [
            "Preferences".to_string(),
            "Local Storage".to_string(),
            "Cache".to_string(),
            "Cookies".to_string(),
        ];
        assert!(looks_like_chromium_container(&children));
        assert!(!looks_like_chromium_container(&[
            "notes.txt".to_string(),
            "readme.md".to_string()
        ]));
    }
}
