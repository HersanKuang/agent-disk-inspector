//! 内置扫描范围与启发式用途分类。
//!
//! 扫描范围由经人工审核的应用数据根（`apps`）组成，可以是整个缓存根或混合数据根；
//! 应用数据根内部的条目由内置启发式分类器按名称语义、结构线索与文件魔数区分为
//! 建议清理项与建议保留项，不再维护可清理名称白名单。
//!
//! 可清理项仅在应用数据根及其可遍历容器内生效；未识别内容进入“建议保留项”，
//! 默认不选中，仅用户显式勾选后才可按废纸篓流程清理。

mod classify;

pub use classify::{
    Classification, ClassifyInput, CleanableMatch, RetainedMatch, classify_entry,
    looks_like_chromium_container,
};

use agent_disk_policy::{is_protected_path, normalize_lexically};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    env,
    path::{Path, PathBuf},
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RuleError {
    #[error("failed to parse scope: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("rule '{rule_id}' has an empty path")]
    EmptyPath { rule_id: String },
    #[error("rule '{rule_id}' uses a relative path: {path}")]
    RelativePath { rule_id: String, path: String },
    #[error("rule '{rule_id}' references an unknown environment variable: {variable}")]
    UnknownEnvironmentVariable { rule_id: String, variable: String },
    #[error("rule '{rule_id}' points to a protected location: {path}")]
    ProtectedPath { rule_id: String, path: String },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskLevel {
    Safe,
    Regenerable,
    #[default]
    Review,
    Protected,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeleteMode {
    #[default]
    Trash,
    Permanent,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppRootKind {
    /// 混合数据根：由启发式分类器递归识别其中的可清理项与建议保留项。
    #[default]
    Data,
    /// 整个根目录就是应用缓存。
    Cache,
    /// 仍在使用中的 CLI 数据根：整根目录作为单个建议保留项展示，仍可由用户显式勾选清理。
    CliData,
    /// 应用已不存在、只剩 CLI 数据残留的目录：整根目录作为建议清理项，可整体移入废纸篓。
    CliResidue,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppRootDefinition {
    #[serde(default)]
    pub id: String,
    pub path: String,
    #[serde(default)]
    pub kind: AppRootKind,
    #[serde(default)]
    pub purpose: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppDefinition {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub category: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    #[serde(default)]
    pub bundle_ids: Vec<String>,
    #[serde(default)]
    pub app_names: Vec<String>,
    #[serde(default)]
    pub roots: Vec<AppRootDefinition>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopeFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub apps: Vec<AppDefinition>,
}

impl Default for ScopeFile {
    fn default() -> Self {
        Self {
            version: default_version(),
            apps: Vec::new(),
        }
    }
}

fn default_version() -> u32 {
    3
}

fn default_enabled() -> bool {
    true
}

#[derive(Debug, Clone)]
pub struct ResolvedAppRoot {
    pub id: String,
    pub app_id: String,
    pub kind: AppRootKind,
    pub purpose: Option<String>,
    pub path: PathBuf,
    pub display_path: String,
}

#[derive(Debug, Clone)]
pub struct ResolvedApp {
    pub id: String,
    pub name: String,
    pub category: String,
    pub enabled: bool,
    pub bundle_ids: Vec<String>,
    pub app_names: Vec<String>,
    pub roots: Vec<ResolvedAppRoot>,
}

#[derive(Debug, Clone, Default)]
pub struct ResolvedScope {
    pub apps: Vec<ResolvedApp>,
}

impl ResolvedScope {
    pub fn root(&self, root_id: &str) -> Option<(&ResolvedApp, &ResolvedAppRoot)> {
        self.apps.iter().find_map(|app| {
            app.roots
                .iter()
                .find(|root| root.id == root_id)
                .map(|root| (app, root))
        })
    }
}

/// 运行时按应用数据根与启发式分类解析出的可清理目标，不来自固定叶子路径清单。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedRule {
    pub id: String,
    pub app_id: String,
    pub name: String,
    pub category: String,
    pub path: PathBuf,
    pub display_path: String,
    pub risk: RiskLevel,
    pub enabled: bool,
    pub default_selected: bool,
    pub delete_mode: DeleteMode,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleResolutionIssue {
    pub rule_id: String,
    pub message: String,
}

pub fn parse_scope(input: &str) -> Result<ScopeFile, RuleError> {
    Ok(toml::from_str(input)?)
}

pub fn resolve_scope(scope_file: &ScopeFile) -> (ResolvedScope, Vec<RuleResolutionIssue>) {
    resolve_scope_with_home(scope_file, dirs::home_dir().as_deref())
}

pub fn resolve_scope_with_home(
    scope_file: &ScopeFile,
    home: Option<&Path>,
) -> (ResolvedScope, Vec<RuleResolutionIssue>) {
    let mut issues = Vec::new();
    let mut apps = Vec::new();
    let mut seen_app_ids = HashSet::new();
    let mut seen_root_ids = HashSet::new();

    for app_definition in &scope_file.apps {
        if app_definition.id.trim().is_empty() || app_definition.name.trim().is_empty() {
            issues.push(RuleResolutionIssue {
                rule_id: app_definition.id.clone(),
                message: "app id and name must not be empty".to_string(),
            });
            continue;
        }
        if !seen_app_ids.insert(app_definition.id.clone()) {
            issues.push(RuleResolutionIssue {
                rule_id: app_definition.id.clone(),
                message: "duplicate app id; later app ignored".to_string(),
            });
            continue;
        }

        let mut roots = Vec::new();
        for (index, root_definition) in app_definition.roots.iter().enumerate() {
            let root_suffix = if root_definition.id.trim().is_empty() {
                index.to_string()
            } else {
                root_definition.id.trim().to_string()
            };
            let root_id = format!("{}:{}", app_definition.id, root_suffix);
            if !seen_root_ids.insert(root_id.clone()) {
                issues.push(RuleResolutionIssue {
                    rule_id: root_id,
                    message: "duplicate root id; later root ignored".to_string(),
                });
                continue;
            }

            match resolve_root_path(&root_id, &root_definition.path, home) {
                Ok((path, display_path)) => roots.push(ResolvedAppRoot {
                    id: root_id,
                    app_id: app_definition.id.clone(),
                    kind: root_definition.kind,
                    purpose: root_definition
                        .purpose
                        .as_deref()
                        .map(str::trim)
                        .filter(|purpose| !purpose.is_empty())
                        .map(str::to_string),
                    path,
                    display_path,
                }),
                Err(error) => issues.push(RuleResolutionIssue {
                    rule_id: root_id,
                    message: error.to_string(),
                }),
            }
        }

        let has_identity_seed = app_definition
            .bundle_ids
            .iter()
            .chain(app_definition.app_names.iter())
            .any(|value| !value.trim().is_empty());
        if roots.is_empty() && app_definition.enabled && !has_identity_seed {
            issues.push(RuleResolutionIssue {
                rule_id: app_definition.id.clone(),
                message: "app has no valid scan roots or identity seed".to_string(),
            });
        }

        let category = if app_definition.category.trim().is_empty() {
            app_definition.name.clone()
        } else {
            app_definition.category.clone()
        };
        apps.push(ResolvedApp {
            id: app_definition.id.clone(),
            name: app_definition.name.clone(),
            category,
            enabled: app_definition.enabled,
            bundle_ids: app_definition
                .bundle_ids
                .iter()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
                .collect(),
            app_names: app_definition
                .app_names
                .iter()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
                .collect(),
            roots,
        });
    }

    (ResolvedScope { apps }, issues)
}

fn resolve_root_path(
    root_id: &str,
    raw_path: &str,
    home: Option<&Path>,
) -> Result<(PathBuf, String), RuleError> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(RuleError::EmptyPath {
            rule_id: root_id.to_string(),
        });
    }

    let expanded = expand_environment(trimmed, root_id)?;
    let expanded = expand_home(&expanded, home, root_id)?;
    if !expanded.is_absolute() {
        return Err(RuleError::RelativePath {
            rule_id: root_id.to_string(),
            path: raw_path.to_string(),
        });
    }

    let normalized = normalize_lexically(&expanded);
    if let Some(home) = home {
        ensure_not_protected(root_id, &normalized, home)?;
    }

    let resolved_path = std::fs::canonicalize(&normalized).unwrap_or_else(|_| normalized.clone());
    if let Some(home) = home {
        ensure_not_protected(root_id, &resolved_path, home)?;
    }

    let display_path = display_path(&resolved_path, home);
    Ok((resolved_path, display_path))
}

fn expand_environment(input: &str, rule_id: &str) -> Result<String, RuleError> {
    let chars: Vec<char> = input.chars().collect();
    let mut output = String::with_capacity(input.len());
    let mut index = 0;

    while index < chars.len() {
        if chars[index] != '$' {
            output.push(chars[index]);
            index += 1;
            continue;
        }

        if chars.get(index + 1) == Some(&'{') {
            let start = index + 2;
            let Some(end_offset) = chars[start..].iter().position(|c| *c == '}') else {
                output.push('$');
                index += 1;
                continue;
            };
            let end = start + end_offset;
            let variable: String = chars[start..end].iter().collect();
            output.push_str(&lookup_env(rule_id, &variable)?);
            index = end + 1;
            continue;
        }

        let start = index + 1;
        let mut end = start;
        while end < chars.len() && (chars[end].is_ascii_alphanumeric() || chars[end] == '_') {
            end += 1;
        }
        if end == start {
            output.push('$');
            index += 1;
            continue;
        }

        let variable: String = chars[start..end].iter().collect();
        output.push_str(&lookup_env(rule_id, &variable)?);
        index = end;
    }

    Ok(output)
}

fn lookup_env(rule_id: &str, variable: &str) -> Result<String, RuleError> {
    env::var(variable).map_err(|_| RuleError::UnknownEnvironmentVariable {
        rule_id: rule_id.to_string(),
        variable: variable.to_string(),
    })
}

fn expand_home(input: &str, home: Option<&Path>, rule_id: &str) -> Result<PathBuf, RuleError> {
    if input == "~" {
        return home
            .map(Path::to_path_buf)
            .ok_or_else(|| RuleError::EmptyPath {
                rule_id: rule_id.to_string(),
            });
    }

    if let Some(rest) = input.strip_prefix("~/") {
        return home
            .map(|home| home.join(rest))
            .ok_or_else(|| RuleError::EmptyPath {
                rule_id: rule_id.to_string(),
            });
    }

    Ok(PathBuf::from(input))
}

fn ensure_not_protected(rule_id: &str, path: &Path, home: &Path) -> Result<(), RuleError> {
    if is_protected_path(path, home) {
        return Err(RuleError::ProtectedPath {
            rule_id: rule_id.to_string(),
            path: path.display().to_string(),
        });
    }

    Ok(())
}

fn display_path(path: &Path, home: Option<&Path>) -> String {
    if let Some(home) = home
        && let Ok(relative) = path.strip_prefix(home)
    {
        if relative.as_os_str().is_empty() {
            return "~".to_string();
        }
        return format!("~/{}", relative.display());
    }

    path.display().to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MagicKind {
    Zip,
    Sqlite,
    Plist,
    MachO,
    Gzip,
    Unknown,
}

pub fn detect_magic(head: &[u8]) -> MagicKind {
    if head.starts_with(b"PK\x03\x04")
        || head.starts_with(b"PK\x05\x06")
        || head.starts_with(b"PK\x07\x08")
    {
        return MagicKind::Zip;
    }
    if head.starts_with(b"SQLite format 3\0") {
        return MagicKind::Sqlite;
    }
    if head.starts_with(b"bplist00") {
        return MagicKind::Plist;
    }
    if head.len() >= 4 {
        let prefix = &head[..4];
        const MACHO_MAGICS: [[u8; 4]; 6] = [
            [0xfe, 0xed, 0xfa, 0xce],
            [0xce, 0xfa, 0xed, 0xfe],
            [0xfe, 0xed, 0xfa, 0xcf],
            [0xcf, 0xfa, 0xed, 0xfe],
            [0xca, 0xfe, 0xba, 0xbe],
            [0xbe, 0xba, 0xfe, 0xca],
        ];
        if MACHO_MAGICS.iter().any(|magic| magic == prefix) {
            return MagicKind::MachO;
        }
    }
    if head.starts_with(&[0x1f, 0x8b]) {
        return MagicKind::Gzip;
    }
    MagicKind::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scope_file() -> ScopeFile {
        ScopeFile {
            version: 3,
            apps: vec![AppDefinition {
                id: "demo".to_string(),
                name: "Demo".to_string(),
                category: String::new(),
                enabled: true,
                bundle_ids: Vec::new(),
                app_names: Vec::new(),
                roots: vec![
                    AppRootDefinition {
                        id: "dotdir".to_string(),
                        path: "~/.demo".to_string(),
                        kind: AppRootKind::Data,
                        purpose: None,
                    },
                    AppRootDefinition {
                        id: "caches".to_string(),
                        path: "~/Library/Caches/Demo".to_string(),
                        kind: AppRootKind::Cache,
                        purpose: Some("应用缓存".to_string()),
                    },
                ],
            }],
        }
    }

    #[test]
    fn expands_home_and_environment_variables() {
        let home = Path::new("/Users/example");
        let expanded = expand_home("~/Library/Caches/demo", Some(home), "demo").unwrap();
        assert_eq!(expanded, home.join("Library/Caches/demo"));

        let value = expand_environment("$HOME/cache", "demo").unwrap();
        assert_eq!(value, format!("{}/cache", env::var("HOME").unwrap()));
    }

    #[test]
    fn parses_scope_without_name_whitelists() {
        let parsed = parse_scope(
            r#"
            version = 3
            [[apps]]
            id = "demo"
            name = "Demo"
            roots = [{ id = "dotdir", path = "~/.demo", kind = "data" }]
            "#,
        )
        .unwrap();
        assert_eq!(parsed.apps.len(), 1);
        assert_eq!(parsed.version, 3);
    }

    #[test]
    fn resolves_app_roots() {
        let home = Path::new("/Users/example");
        let (scope, issues) = resolve_scope_with_home(&scope_file(), Some(home));

        assert!(issues.is_empty(), "issues: {issues:?}");
        assert_eq!(scope.apps.len(), 1);
        assert_eq!(scope.apps[0].category, "Demo");
        assert_eq!(scope.apps[0].roots.len(), 2);
        assert_eq!(scope.apps[0].roots[0].id, "demo:dotdir");
        assert_eq!(scope.apps[0].roots[0].display_path, "~/.demo");
        assert_eq!(scope.apps[0].roots[1].kind, AppRootKind::Cache);
        assert_eq!(scope.apps[0].roots[1].purpose.as_deref(), Some("应用缓存"));
    }

    #[test]
    fn rejects_protected_root_and_duplicate_ids() {
        let home = Path::new("/Users/example");
        let mut file = scope_file();
        file.apps[0].roots.push(AppRootDefinition {
            id: "bad".to_string(),
            path: "~/Library/Caches".to_string(),
            kind: AppRootKind::Data,
            purpose: None,
        });
        file.apps[0].roots.push(AppRootDefinition {
            id: "dotdir".to_string(),
            path: "~/.other".to_string(),
            kind: AppRootKind::Data,
            purpose: None,
        });
        file.apps.push(file.apps[0].clone());

        let (scope, issues) = resolve_scope_with_home(&file, Some(home));
        assert_eq!(scope.apps.len(), 1);
        assert_eq!(scope.apps[0].roots.len(), 2);
        assert!(
            issues
                .iter()
                .any(|issue| issue.rule_id == "demo:bad" && issue.message.contains("protected"))
        );
        assert!(
            issues
                .iter()
                .any(|issue| issue.rule_id == "demo" && issue.message.contains("duplicate app id"))
        );
        assert!(
            issues
                .iter()
                .any(|issue| issue.message.contains("duplicate root id"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_escape_after_canonicalize() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let home = temp.path();
        let caches = home.join("Library/Caches");
        std::fs::create_dir_all(&caches).unwrap();
        std::os::unix::fs::symlink("/", caches.join("escape")).unwrap();

        let file = ScopeFile {
            version: 3,
            apps: vec![AppDefinition {
                id: "escape-app".to_string(),
                name: "Escape".to_string(),
                category: String::new(),
                enabled: true,
                bundle_ids: Vec::new(),
                app_names: Vec::new(),
                roots: vec![AppRootDefinition {
                    id: "caches".to_string(),
                    path: "~/Library/Caches/escape".to_string(),
                    kind: AppRootKind::Data,
                    purpose: None,
                }],
            }],
        };
        let (scope, issues) = resolve_scope_with_home(&file, Some(home));

        assert!(scope.apps[0].roots.is_empty());
        assert!(issues.iter().any(
            |issue| issue.rule_id == "escape-app:caches" && issue.message.contains("protected")
        ));
        assert!(
            issues.iter().any(|issue| issue.rule_id == "escape-app"
                && issue.message.contains("no valid scan roots"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_into_protected_home_tree() {
        let temp = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let home = temp.path();
        let personal = home.join("Documents/AgentData");
        fs::create_dir_all(&personal).unwrap();
        std::os::unix::fs::symlink(&personal, home.join(".demo")).unwrap();

        let file = ScopeFile {
            version: 3,
            apps: vec![AppDefinition {
                id: "escape-app".to_string(),
                name: "Escape".to_string(),
                category: String::new(),
                enabled: true,
                bundle_ids: Vec::new(),
                app_names: Vec::new(),
                roots: vec![AppRootDefinition {
                    id: "dotdir".to_string(),
                    path: "~/.demo".to_string(),
                    kind: AppRootKind::Data,
                    purpose: None,
                }],
            }],
        };
        let (scope, issues) = resolve_scope_with_home(&file, Some(home));

        assert!(scope.apps[0].roots.is_empty());
        assert!(issues.iter().any(
            |issue| issue.rule_id == "escape-app:dotdir" && issue.message.contains("protected")
        ));
    }
}
