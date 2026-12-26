use crate::detect::{DetectedApp, ScanApp, detect_agent_apps, local_disk_roots};
use crate::error::AppError;
use agent_disk_platform::{PlatformCapabilities, capabilities, home_dir};
use agent_disk_rules::{
    ResolvedApp, ResolvedScope, RuleResolutionIssue, parse_scope, resolve_scope,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

pub(crate) const DEFAULT_SCOPE_TOML: &str = include_str!("../../../../config/default-scope.toml");

#[derive(Debug, Clone)]
pub struct LoadedScope {
    pub scope: ResolvedScope,
    pub issues: Vec<RuleResolutionIssue>,
    pub scan_tools: Vec<String>,
    pub scan_target_count: usize,
}

/// 加载仓库内置、经过人工审核的应用数据根。
/// 应用数据根配置位于 `config/default-scope.toml`。
/// 应用数据根内的清理/保留分类由内置启发式分类器完成，不读取用户规则文件，
/// 也不接受前端传入任意路径。
pub fn load_builtin_scope() -> Result<LoadedScope, AppError> {
    let defaults =
        parse_scope(DEFAULT_SCOPE_TOML).map_err(|error| AppError::rules_load(error.to_string()))?;
    let (scope, issues) = resolve_scope(&defaults);

    let mut scan_tools = Vec::new();
    for app in scope.apps.iter().filter(|app| app.enabled) {
        if !app.category.is_empty() && !scan_tools.contains(&app.category) {
            scan_tools.push(app.category.clone());
        }
    }

    let scan_target_count = scope
        .apps
        .iter()
        .filter(|app| app.enabled)
        .map(|app| app.roots.len())
        .sum();

    Ok(LoadedScope {
        scope,
        issues,
        scan_tools,
        scan_target_count,
    })
}

/// 整盘识别结果：包含已识别的内置应用与通用识别出的 Agent 应用。
#[derive(Debug, Clone)]
pub struct DetectedScope {
    pub loaded: LoadedScope,
    pub detected: Vec<DetectedApp>,
    /// 全量重新发现用范围：内置应用 + 本次识别出的动态应用，供清理与访达定位复检。
    pub scope: ResolvedScope,
}

/// 只读扫描本机磁盘识别 Agent 应用，并合并为当前可复检范围。
pub fn detect_scope() -> Result<DetectedScope, AppError> {
    let loaded = load_builtin_scope()?;
    let home = home_dir();
    let detected = detect_agent_apps(&loaded.scope, &local_disk_roots(), home.as_deref());
    let scope = merge_detected_scope(&loaded.scope, &detected);

    Ok(DetectedScope {
        loaded,
        detected,
        scope,
    })
}

/// 合并内置范围与本次识别出的应用：同一 id 以内置应用经检测扩充后的数据根为准，
/// 保持扫描时所选应用与清理/访达复检发现范围一致；再追加识别出的动态应用。
fn merge_detected_scope(loaded: &ResolvedScope, detected: &[DetectedApp]) -> ResolvedScope {
    let detected_by_id: HashMap<&str, &ResolvedApp> = detected
        .iter()
        .map(|item| (item.app.id.as_str(), &item.app))
        .collect();
    let loaded_ids: HashSet<&str> = loaded.apps.iter().map(|app| app.id.as_str()).collect();
    let mut apps = Vec::with_capacity(loaded.apps.len() + detected.len());
    for app in &loaded.apps {
        match detected_by_id.get(app.id.as_str()) {
            Some(resolved) => apps.push((*resolved).clone()),
            None => apps.push(app.clone()),
        }
    }
    for item in detected {
        if !loaded_ids.contains(item.app.id.as_str()) {
            apps.push(item.app.clone());
        }
    }
    ResolvedScope { apps }
}

impl DetectedScope {
    pub fn summary_apps(&self) -> Vec<ScanApp> {
        self.detected.iter().map(DetectedApp::summary).collect()
    }

    /// 只保留用户勾选且本次识别到的应用；未知、未识别或空选择一律拒绝。
    pub fn select(&self, app_ids: &[String]) -> Result<ResolvedScope, AppError> {
        let mut selected: Vec<&str> = Vec::new();
        for raw_id in app_ids {
            let app_id = raw_id.trim();
            if selected.contains(&app_id) {
                continue;
            }
            if !self.detected.iter().any(|item| item.app.id == app_id) {
                return Err(AppError::invalid_selection(format!(
                    "app '{app_id}' is not part of the current detected scope"
                )));
            }
            selected.push(app_id);
        }
        if selected.is_empty() {
            return Err(AppError::invalid_selection("no apps selected"));
        }

        Ok(ResolvedScope {
            apps: self
                .detected
                .iter()
                .filter(|item| selected.contains(&item.app.id.as_str()))
                .map(|item| item.app.clone())
                .collect(),
        })
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppOverview {
    pub app_version: String,
    pub platform: PlatformCapabilities,
    pub scan_tools: Vec<String>,
    pub scan_issue_count: usize,
    pub apps: Vec<ScanApp>,
}

pub fn overview() -> Result<AppOverview, AppError> {
    let detected = detect_scope()?;
    Ok(overview_from_loaded(
        &detected.loaded,
        detected.summary_apps(),
    ))
}

pub fn overview_from_loaded(loaded: &LoadedScope, apps: Vec<ScanApp>) -> AppOverview {
    AppOverview {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        platform: capabilities(),
        scan_tools: loaded.scan_tools.clone(),
        scan_issue_count: loaded.issues.len(),
        apps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_disk_rules::AppRootKind;
    use std::collections::HashSet;

    #[test]
    fn built_in_scope_is_curated_and_resolves() {
        let loaded = load_builtin_scope().unwrap();

        assert!(
            loaded.issues.is_empty(),
            "built-in scope issues: {:?}",
            loaded.issues
        );
        assert_eq!(loaded.scan_target_count, 39);
        assert_eq!(
            loaded.scan_tools,
            vec![
                "Codex",
                "Qoder",
                "WorkBuddy",
                "CodeBuddy",
                "Trae CN",
                "Trae",
                "豆包",
                "Claude Code",
                "Gemini CLI",
                "GitHub Copilot",
                "Kiro",
                "Kimi Code",
                "DeepSeek Harness",
                "通义灵码",
                "Qwen Code",
                "千问",
                "iFlow CLI",
                "MiniMax Code",
                "ZCode",
                "JoyCode",
                "文心快码",
                "Cursor",
                "Windsurf",
                "Zed",
                "Devin",
                "Antigravity"
            ]
        );

        let deepseek = loaded
            .scope
            .apps
            .iter()
            .find(|app| app.id == "deepseek-harness")
            .expect("deepseek harness app");
        assert!(
            deepseek
                .bundle_ids
                .iter()
                .any(|bundle_id| bundle_id == "com.deepseek.dsh")
        );
        assert!(
            deepseek
                .roots
                .iter()
                .any(|root| root.display_path == "~/.dsh")
        );
        assert!(deepseek.roots.iter().any(|root| {
            root.display_path == "~/Library/Application Support/@deepseek-ai/dsh-desktop"
        }));

        let mut app_ids = HashSet::new();
        let mut root_ids = HashSet::new();
        for app in &loaded.scope.apps {
            assert!(app_ids.insert(app.id.as_str()), "duplicate app: {}", app.id);
            assert!(app.enabled);
            assert!(
                !app.roots.is_empty() || !app.bundle_ids.is_empty() || !app.app_names.is_empty()
            );
            for root in &app.roots {
                assert!(
                    root_ids.insert(root.id.as_str()),
                    "duplicate root: {}",
                    root.id
                );
                assert!(!root.display_path.is_empty());
                if root.kind == AppRootKind::Cache {
                    assert!(root.purpose.is_some());
                }
            }
        }

        assert_eq!(loaded.scope.apps.len(), 26);
        assert!(loaded.scope.apps.iter().all(|app| !app.roots.is_empty()
            || !app.bundle_ids.is_empty()
            || !app.app_names.is_empty()));
    }

    fn detected_for(loaded: LoadedScope) -> DetectedScope {
        let detected = loaded
            .scope
            .apps
            .iter()
            .map(|app| DetectedApp {
                app: app.clone(),
                confidence: crate::detect::ScanAppConfidence::Curated,
                icon_data_url: None,
            })
            .collect();
        let scope = loaded.scope.clone();
        DetectedScope {
            loaded,
            detected,
            scope,
        }
    }

    #[test]
    fn overview_matches_builtin_scope() {
        let loaded = load_builtin_scope().unwrap();
        let apps = vec![ScanApp {
            id: "codex".to_string(),
            name: "Codex".to_string(),
            icon_data_url: None,
            confidence: crate::detect::ScanAppConfidence::Curated,
        }];
        let overview = overview_from_loaded(&loaded, apps.clone());

        assert_eq!(overview.scan_issue_count, loaded.issues.len());
        assert_eq!(overview.scan_tools, loaded.scan_tools);
        assert_eq!(overview.apps, apps);
        assert!(!overview.app_version.is_empty());
    }

    #[test]
    fn merge_keeps_detected_extra_roots_for_curated_apps() {
        fn app(id: &str, root_ids: &[&str]) -> ResolvedApp {
            ResolvedApp {
                id: id.to_string(),
                name: id.to_string(),
                category: id.to_string(),
                enabled: true,
                bundle_ids: Vec::new(),
                app_names: Vec::new(),
                roots: root_ids
                    .iter()
                    .map(|root_id| agent_disk_rules::ResolvedAppRoot {
                        id: format!("{id}:{root_id}"),
                        app_id: id.to_string(),
                        kind: AppRootKind::Data,
                        purpose: None,
                        path: std::path::PathBuf::from(format!("/data/{id}/{root_id}")),
                        display_path: format!("~/{id}/{root_id}"),
                    })
                    .collect(),
            }
        }

        let loaded = ResolvedScope {
            apps: vec![app("codex", &["dotdir"]), app("unused", &["dotdir"])],
        };
        let detected = vec![
            DetectedApp {
                app: app("codex", &["dotdir", "app-support-name"]),
                confidence: crate::detect::ScanAppConfidence::Curated,
                icon_data_url: None,
            },
            DetectedApp {
                app: app("bundle:demo", &["app-support"]),
                confidence: crate::detect::ScanAppConfidence::Detected,
                icon_data_url: None,
            },
        ];

        let merged = merge_detected_scope(&loaded, &detected);

        let ids: Vec<&str> = merged.apps.iter().map(|app| app.id.as_str()).collect();
        assert_eq!(ids, vec!["codex", "unused", "bundle:demo"]);
        assert_eq!(merged.apps[0].roots.len(), 2);
        assert!(
            merged.apps[0]
                .roots
                .iter()
                .any(|root| root.id == "codex:app-support-name")
        );
        assert_eq!(merged.apps[1].roots.len(), 1);
        assert_eq!(merged.apps[2].roots[0].id, "bundle:demo:app-support");
    }

    #[test]
    fn select_filters_detected_scope_and_rejects_invalid_selection() {
        let detected_scope = detected_for(load_builtin_scope().unwrap());

        let scope = detected_scope
            .select(&[
                "workbuddy".to_string(),
                "doubao".to_string(),
                "workbuddy".to_string(),
            ])
            .unwrap();
        let ids: Vec<&str> = scope.apps.iter().map(|app| app.id.as_str()).collect();
        assert_eq!(ids, vec!["workbuddy", "doubao"]);
        assert_eq!(scope.apps.len(), 2);

        let empty = detected_scope.select(&[]).unwrap_err();
        assert_eq!(empty.code, crate::ErrorCode::InvalidSelection);
        let unknown = detected_scope
            .select(&["unknown-app".to_string()])
            .unwrap_err();
        assert_eq!(unknown.code, crate::ErrorCode::InvalidSelection);
    }
}
