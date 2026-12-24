//! 清理计划生成与执行。
//!
//! 安全边界：
//! - 只接受当前扫描报告中的 target id（根节点即应用根与启发式分类生成的可清理目标 id），不接受任意绝对路径。
//! - 计划生成与执行前都会对照当前应用数据根与启发式分类重新发现的目标，复检目标仍位于对应可清理目录内、保护边界、符号链接与文件状态。
//! - 执行只允许移入系统废纸篓，不包含永久删除。

use agent_disk_core::{
    EntryKind, FsPort, RetainedItem, RetainedKind, ScanGroup, ScanReport, ScanTreeNode,
    ScanTreeNodeKind, TargetStatus, locate_retained_item,
    measure_retained_usage as measure_path_usage,
};
use agent_disk_policy::{is_protected_path, normalize_lexically};
use agent_disk_rules::{DeleteMode, ResolvedAppRoot, ResolvedRule, RiskLevel};
use chrono::Utc;
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Component, Path, PathBuf},
};
use thiserror::Error;
use uuid::Uuid;

/// 当前内置扫描范围与当前文件系统上重新发现的上下文。
#[derive(Debug, Clone, Copy)]
pub struct CleanupScope<'a> {
    pub rules: &'a [ResolvedRule],
    pub roots: &'a [ResolvedAppRoot],
    pub retained: &'a [RetainedItem],
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupPlan {
    pub plan_id: String,
    pub scan_id: String,
    pub created_at: String,
    pub items: Vec<CleanupPlanItem>,
    pub total_allocated_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupPlanItem {
    /// 当前扫描报告中唯一的节点 ID；根节点即应用根与启发式分类生成的可清理目标 id。
    pub target_id: String,
    pub rule_id: String,
    pub name: String,
    pub path: String,
    pub risk: RiskLevel,
    pub delete_mode: DeleteMode,
    pub expected_allocated_bytes: u64,
    pub expected_file_count: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupResult {
    pub plan_id: String,
    pub moved: Vec<CleanupResultItem>,
    pub failed: Vec<CleanupFailure>,
    pub total_moved_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupResultItem {
    pub rule_id: String,
    pub name: String,
    pub path: String,
    pub trashed_path: String,
    pub allocated_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupFailure {
    pub rule_id: String,
    pub name: String,
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashCapability {
    pub supported: bool,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashedItem {
    pub original_path: PathBuf,
    pub trashed_path: PathBuf,
}

#[derive(Debug, Error)]
pub enum TrashError {
    #[error("system trash is unavailable: {0}")]
    Unavailable(String),
    #[error("failed to move item to trash: {source}")]
    MoveFailed {
        #[source]
        source: io::Error,
    },
}

/// 回收站端口：只允许探测能力与移入废纸篓，不提供永久删除。
pub trait TrashPort {
    fn capability(&self) -> TrashCapability;
    fn move_to_trash(&self, path: &Path) -> Result<TrashedItem, TrashError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PlanError {
    #[error("no rules were selected for cleanup")]
    EmptySelection,
    #[error("scan '{scan_id}' is cancelled or incomplete and cannot be used for cleanup")]
    ScanIncomplete { scan_id: String },
    #[error("rule '{rule_id}' is not part of the current built-in scope")]
    UnknownRule { rule_id: String },
    #[error("target '{target_id}' is not present in the current scan report")]
    UnknownTarget { target_id: String },
    #[error(
        "retained target '{target_id}' is no longer classified as retained by the current built-in scope"
    )]
    RetainedNotInScope { target_id: String },
    #[error("retained target '{target_id}' no longer matches the scanned location: {path}")]
    RetainedChanged { target_id: String, path: String },
    #[error("rule '{rule_id}' overlaps with selected rule '{covered_by}'")]
    OverlappingSelection { rule_id: String, covered_by: String },
    #[error("rule '{rule_id}' is disabled or protected and cannot be planned for cleanup")]
    RuleNotEligible { rule_id: String },
    #[error("rule '{rule_id}' uses permanent deletion, which is not supported")]
    PermanentDeleteNotAllowed { rule_id: String },
    #[error("rule '{rule_id}' points to a protected location: {path}")]
    ProtectedPath { rule_id: String, path: String },
    #[error("rule '{rule_id}' is not present in scan '{scan_id}'")]
    RuleNotInReport { scan_id: String, rule_id: String },
    #[error("rule '{rule_id}' was not scanned successfully and cannot be planned for cleanup")]
    RuleNotScanned { rule_id: String },
    #[error("rule '{rule_id}' path no longer exists: {path}")]
    MissingPath { rule_id: String, path: String },
    #[error("rule '{rule_id}' path is now a symlink and cannot be planned for cleanup: {path}")]
    SymlinkRejected { rule_id: String, path: String },
    #[error("rule '{rule_id}' path no longer resolves to the scanned location: {path}")]
    PathChanged { rule_id: String, path: String },
    #[error("failed to inspect rule '{rule_id}' path '{path}': {message}")]
    InspectFailed {
        rule_id: String,
        path: String,
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ExecuteError {
    #[error(transparent)]
    Validation(#[from] PlanError),
    #[error("system trash is unavailable: {0}")]
    TrashUnavailable(String),
}

/// 基于一次完整扫描报告生成清理计划。
///
/// 只接受当前扫描报告中的节点 target id、可清理规则 id 或保留项 id，不接受任意绝对路径；
/// 每个目标都会重新对照当前应用数据根、启发式分类与保留项发现结果、路径保护边界、符号链接和文件系统状态进行复检。
pub fn build_plan(
    report: &ScanReport,
    scope: &CleanupScope<'_>,
    selected_target_ids: &[String],
    home: Option<&Path>,
    fs: &dyn FsPort,
) -> Result<CleanupPlan, PlanError> {
    if report.cancelled {
        return Err(PlanError::ScanIncomplete {
            scan_id: report.scan_id.clone(),
        });
    }

    let mut seen = HashSet::new();
    let selected: Vec<&String> = selected_target_ids
        .iter()
        .filter(|target_id| seen.insert((*target_id).clone()))
        .collect();
    if selected.is_empty() {
        return Err(PlanError::EmptySelection);
    }

    let index = index_tree_nodes(report);
    let mut pending = Vec::with_capacity(selected.len());
    for target_id in &selected {
        pending.push(resolve_pending_target(
            report, scope, target_id, home, &index,
        )?);
    }

    for (position, target) in pending.iter().enumerate() {
        if let Some(other) = pending[..position].iter().find(|other| {
            target.actual_path.starts_with(&other.actual_path)
                || other.actual_path.starts_with(&target.actual_path)
        }) {
            return Err(PlanError::OverlappingSelection {
                rule_id: target.target_id.clone(),
                covered_by: other.target_id.clone(),
            });
        }
    }

    let mut items = Vec::with_capacity(pending.len());
    for target in pending {
        if target.retained {
            let item = report
                .retained
                .iter()
                .find(|item| item.id == target.target_id)
                .ok_or_else(|| PlanError::UnknownTarget {
                    target_id: target.target_id.clone(),
                })?;
            let (root, _) = locate_retained_item(scope.roots, item).ok_or_else(|| {
                PlanError::RetainedChanged {
                    target_id: item.id.clone(),
                    path: item.path.clone(),
                }
            })?;
            validate_root_path(&item.id, &root.path, &root.display_path, fs)?;
            validate_retained_filesystem(item, &target.actual_path, home, fs)?;
            let (expected_allocated_bytes, expected_file_count) =
                measure_retained_usage(item, &target.actual_path, fs)?;
            items.push(CleanupPlanItem {
                target_id: item.id.clone(),
                rule_id: item.id.clone(),
                name: item.name.clone(),
                path: item.path.clone(),
                risk: RiskLevel::Review,
                delete_mode: DeleteMode::Trash,
                expected_allocated_bytes,
                expected_file_count,
            });
            continue;
        }

        let Some(&(group, node)) = index.get(target.target_id.as_str()) else {
            return Err(PlanError::UnknownTarget {
                target_id: target.target_id,
            });
        };
        let rule = scope
            .rules
            .iter()
            .find(|rule| rule.id == group.rule_id)
            .ok_or_else(|| PlanError::UnknownRule {
                rule_id: group.rule_id.clone(),
            })?;
        validate_root(rule, fs)?;
        validate_target_filesystem(rule, node, &target.actual_path, home, fs)?;

        let name = if node.path == rule.display_path {
            rule.name.clone()
        } else {
            node.name.clone()
        };
        items.push(CleanupPlanItem {
            target_id: node.id.clone(),
            rule_id: rule.id.clone(),
            name,
            path: node.path.clone(),
            risk: rule.risk,
            delete_mode: rule.delete_mode,
            expected_allocated_bytes: node.allocated_bytes,
            expected_file_count: node.file_count,
        });
    }

    let total_allocated_bytes = items
        .iter()
        .map(|item| item.expected_allocated_bytes)
        .fold(0u64, u64::saturating_add);

    Ok(CleanupPlan {
        plan_id: Uuid::new_v4().to_string(),
        scan_id: report.scan_id.clone(),
        created_at: Utc::now().to_rfc3339(),
        items,
        total_allocated_bytes,
    })
}

/// 执行清理计划：先对所有目标重新校验，再逐项移入系统废纸篓。
///
/// 任意校验失败都会在移动任何文件之前中止；移动失败会逐项返回，不会静默吞掉。
pub fn execute_plan(
    plan: &CleanupPlan,
    report: &ScanReport,
    scope: &CleanupScope<'_>,
    home: Option<&Path>,
    fs: &dyn FsPort,
    trash: &dyn TrashPort,
) -> Result<CleanupResult, ExecuteError> {
    if plan.items.is_empty() {
        return Err(ExecuteError::Validation(PlanError::EmptySelection));
    }
    if report.cancelled || report.scan_id != plan.scan_id {
        return Err(ExecuteError::Validation(PlanError::ScanIncomplete {
            scan_id: plan.scan_id.clone(),
        }));
    }

    let index = index_tree_nodes(report);
    let mut seen = HashSet::new();
    let mut validated: Vec<(&CleanupPlanItem, PathBuf)> = Vec::with_capacity(plan.items.len());
    for item in &plan.items {
        if !seen.insert(item.target_id.as_str()) {
            continue;
        }
        if let Some(&(group, node)) = index.get(item.target_id.as_str()) {
            let rule = scope
                .rules
                .iter()
                .find(|rule| rule.id == item.rule_id)
                .ok_or_else(|| {
                    ExecuteError::Validation(PlanError::UnknownRule {
                        rule_id: item.rule_id.clone(),
                    })
                })?;
            validate_eligibility(&rule.id, rule)?;
            ensure_not_protected(rule, home)?;
            if group.rule_id != rule.id || node.path != item.path {
                return Err(ExecuteError::Validation(PlanError::PathChanged {
                    rule_id: rule.id.clone(),
                    path: item.path.clone(),
                }));
            }
            validate_root(rule, fs)?;
            let actual_path = resolve_target_path(rule, group, node)?;
            validate_target_filesystem(rule, node, &actual_path, home, fs)?;
            validated.push((item, actual_path));
            continue;
        }

        let Some(retained) = report
            .retained
            .iter()
            .find(|retained| retained.id == item.target_id)
        else {
            return Err(ExecuteError::Validation(PlanError::UnknownTarget {
                target_id: item.target_id.clone(),
            }));
        };
        let actual_path = validate_retained_plan_item(item, retained, scope, home, fs)?;
        validated.push((item, actual_path));
    }

    for (position, (left_item, left_path)) in validated.iter().enumerate() {
        if let Some((right_item, _)) = validated[..position].iter().find(|(_, right_path)| {
            left_path.starts_with(right_path) || right_path.starts_with(left_path)
        }) {
            return Err(ExecuteError::Validation(PlanError::OverlappingSelection {
                rule_id: left_item.target_id.clone(),
                covered_by: right_item.target_id.clone(),
            }));
        }
    }

    let capability = trash.capability();
    if !capability.supported {
        return Err(ExecuteError::TrashUnavailable(
            capability
                .detail
                .unwrap_or_else(|| "system trash is unavailable".to_string()),
        ));
    }

    let mut moved = Vec::new();
    let mut failed = Vec::new();
    let mut total_moved_bytes = 0u64;
    for (item, actual_path) in validated {
        match trash.move_to_trash(&actual_path) {
            Ok(trashed) => {
                total_moved_bytes = total_moved_bytes.saturating_add(item.expected_allocated_bytes);
                moved.push(CleanupResultItem {
                    rule_id: item.rule_id.clone(),
                    name: item.name.clone(),
                    path: item.path.clone(),
                    trashed_path: trashed.trashed_path.display().to_string(),
                    allocated_bytes: item.expected_allocated_bytes,
                });
            }
            Err(error) => failed.push(CleanupFailure {
                rule_id: item.rule_id.clone(),
                name: item.name.clone(),
                path: item.path.clone(),
                message: error.to_string(),
            }),
        }
    }

    Ok(CleanupResult {
        plan_id: plan.plan_id.clone(),
        moved,
        failed,
        total_moved_bytes,
    })
}

struct PendingTarget {
    target_id: String,
    actual_path: PathBuf,
    retained: bool,
}

fn index_tree_nodes(report: &ScanReport) -> HashMap<&str, (&ScanGroup, &ScanTreeNode)> {
    fn visit<'a>(
        group: &'a ScanGroup,
        node: &'a ScanTreeNode,
        index: &mut HashMap<&'a str, (&'a ScanGroup, &'a ScanTreeNode)>,
    ) {
        index.insert(node.id.as_str(), (group, node));
        for child in &node.children {
            visit(group, child, index);
        }
    }

    let mut index = HashMap::new();
    for group in &report.groups {
        visit(group, &group.tree, &mut index);
    }
    index
}

fn resolve_pending_target(
    report: &ScanReport,
    scope: &CleanupScope<'_>,
    target_id: &str,
    home: Option<&Path>,
    index: &HashMap<&str, (&ScanGroup, &ScanTreeNode)>,
) -> Result<PendingTarget, PlanError> {
    if let Some(rule) = scope.rules.iter().find(|rule| rule.id == target_id) {
        validate_eligibility(&rule.id, rule)?;
        ensure_not_protected(rule, home)?;
        let target = report
            .targets
            .iter()
            .find(|target| target.rule_id == rule.id)
            .ok_or_else(|| PlanError::RuleNotInReport {
                scan_id: report.scan_id.clone(),
                rule_id: rule.id.clone(),
            })?;
        if target.status != TargetStatus::Scanned {
            return Err(PlanError::RuleNotScanned {
                rule_id: rule.id.clone(),
            });
        }
        let group = report
            .groups
            .iter()
            .find(|group| group.rule_id == rule.id)
            .ok_or_else(|| PlanError::RuleNotScanned {
                rule_id: rule.id.clone(),
            })?;
        if group.tree.id != rule.id {
            return Err(PlanError::PathChanged {
                rule_id: rule.id.clone(),
                path: group.path.clone(),
            });
        }
        let actual_path = resolve_target_path(rule, group, &group.tree)?;
        return Ok(PendingTarget {
            target_id: group.tree.id.clone(),
            actual_path,
            retained: false,
        });
    }

    let Some(&(group, node)) = index.get(target_id) else {
        return resolve_retained_pending(report, scope, target_id, home);
    };
    let rule = scope
        .rules
        .iter()
        .find(|rule| rule.id == group.rule_id)
        .ok_or_else(|| PlanError::UnknownRule {
            rule_id: group.rule_id.clone(),
        })?;
    validate_eligibility(&rule.id, rule)?;
    ensure_not_protected(rule, home)?;
    let target = report
        .targets
        .iter()
        .find(|target| target.rule_id == rule.id)
        .ok_or_else(|| PlanError::RuleNotInReport {
            scan_id: report.scan_id.clone(),
            rule_id: rule.id.clone(),
        })?;
    if target.status != TargetStatus::Scanned {
        return Err(PlanError::RuleNotScanned {
            rule_id: rule.id.clone(),
        });
    }
    let actual_path = resolve_target_path(rule, group, node)?;
    Ok(PendingTarget {
        target_id: node.id.clone(),
        actual_path,
        retained: false,
    })
}

fn resolve_retained_pending(
    report: &ScanReport,
    scope: &CleanupScope<'_>,
    target_id: &str,
    home: Option<&Path>,
) -> Result<PendingTarget, PlanError> {
    let item = report
        .retained
        .iter()
        .find(|item| item.id == target_id)
        .ok_or_else(|| PlanError::UnknownRule {
            rule_id: target_id.to_string(),
        })?;
    validate_fresh_retained(item, scope.retained)?;
    if item.kind == RetainedKind::Symlink {
        return Err(PlanError::SymlinkRejected {
            rule_id: item.id.clone(),
            path: item.path.clone(),
        });
    }
    let (root, actual_path) =
        locate_retained_item(scope.roots, item).ok_or_else(|| PlanError::RetainedChanged {
            target_id: item.id.clone(),
            path: item.path.clone(),
        })?;
    ensure_retained_not_protected(item, root, &actual_path, home)?;
    Ok(PendingTarget {
        target_id: item.id.clone(),
        actual_path,
        retained: true,
    })
}

fn validate_fresh_retained(item: &RetainedItem, current: &[RetainedItem]) -> Result<(), PlanError> {
    let fresh = current
        .iter()
        .find(|fresh| fresh.id == item.id)
        .ok_or_else(|| PlanError::RetainedNotInScope {
            target_id: item.id.clone(),
        })?;
    if fresh.path != item.path
        || fresh.root_path != item.root_path
        || fresh.kind != item.kind
        || fresh.name != item.name
    {
        return Err(PlanError::RetainedChanged {
            target_id: item.id.clone(),
            path: item.path.clone(),
        });
    }
    Ok(())
}

fn ensure_retained_not_protected(
    item: &RetainedItem,
    root: &ResolvedAppRoot,
    actual_path: &Path,
    home: Option<&Path>,
) -> Result<(), PlanError> {
    if let Some(home) = home {
        for path in [&root.path, actual_path] {
            if is_protected_path(&normalize_lexically(path), home) {
                return Err(PlanError::ProtectedPath {
                    rule_id: item.id.clone(),
                    path: item.path.clone(),
                });
            }
        }
    }
    Ok(())
}

fn resolve_target_path(
    rule: &ResolvedRule,
    group: &ScanGroup,
    node: &ScanTreeNode,
) -> Result<PathBuf, PlanError> {
    let changed = || PlanError::PathChanged {
        rule_id: rule.id.clone(),
        path: node.path.clone(),
    };
    if group.rule_id != rule.id || group.path != rule.display_path {
        return Err(changed());
    }
    if node.path == rule.display_path {
        return Ok(rule.path.clone());
    }
    let prefix = format!("{}/", rule.display_path);
    let Some(relative) = node.path.strip_prefix(&prefix) else {
        return Err(changed());
    };

    let mut path = rule.path.clone();
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(part) => path.push(part),
            _ => return Err(changed()),
        }
    }
    if path == rule.path || !path.starts_with(&rule.path) {
        return Err(changed());
    }
    Ok(path)
}

fn validate_eligibility(rule_id: &str, rule: &ResolvedRule) -> Result<(), PlanError> {
    if !rule.enabled || rule.risk == RiskLevel::Protected {
        return Err(PlanError::RuleNotEligible {
            rule_id: rule_id.to_string(),
        });
    }
    if rule.delete_mode != DeleteMode::Trash {
        return Err(PlanError::PermanentDeleteNotAllowed {
            rule_id: rule_id.to_string(),
        });
    }
    Ok(())
}

fn ensure_not_protected(rule: &ResolvedRule, home: Option<&Path>) -> Result<(), PlanError> {
    if let Some(home) = home
        && is_protected_path(&rule.path, home)
    {
        return Err(PlanError::ProtectedPath {
            rule_id: rule.id.clone(),
            path: rule.path.display().to_string(),
        });
    }
    Ok(())
}

fn validate_root(rule: &ResolvedRule, fs: &dyn FsPort) -> Result<(), PlanError> {
    validate_root_path(&rule.id, &rule.path, &rule.display_path, fs)
}

fn validate_root_path(
    rule_id: &str,
    path: &Path,
    display_path: &str,
    fs: &dyn FsPort,
) -> Result<(), PlanError> {
    let meta = match fs.symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(PlanError::MissingPath {
                rule_id: rule_id.to_string(),
                path: display_path.to_string(),
            });
        }
        Err(error) => {
            return Err(PlanError::InspectFailed {
                rule_id: rule_id.to_string(),
                path: display_path.to_string(),
                message: error.to_string(),
            });
        }
    };

    if meta.kind == EntryKind::Symlink {
        return Err(PlanError::SymlinkRejected {
            rule_id: rule_id.to_string(),
            path: display_path.to_string(),
        });
    }

    if meta.kind != EntryKind::Directory && meta.kind != EntryKind::File {
        return Err(PlanError::PathChanged {
            rule_id: rule_id.to_string(),
            path: display_path.to_string(),
        });
    }

    match fs.canonicalize(path) {
        Ok(resolved) if same_location(&resolved, path) => Ok(()),
        _ => Err(PlanError::PathChanged {
            rule_id: rule_id.to_string(),
            path: display_path.to_string(),
        }),
    }
}

/// 规范化结果与预期路径指向同一位置；大小写不敏感卷上 canonicalize 会归一化大小写。
fn same_location(resolved: &Path, expected: &Path) -> bool {
    resolved == expected
        || resolved
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&expected.as_os_str().to_string_lossy())
}

fn validate_target_filesystem(
    rule: &ResolvedRule,
    node: &ScanTreeNode,
    actual_path: &Path,
    home: Option<&Path>,
    fs: &dyn FsPort,
) -> Result<(), PlanError> {
    let display_path = node.path.clone();
    if let Some(home) = home
        && is_protected_path(&normalize_lexically(actual_path), home)
    {
        return Err(PlanError::ProtectedPath {
            rule_id: rule.id.clone(),
            path: display_path,
        });
    }

    let meta = match fs.symlink_metadata(actual_path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(PlanError::MissingPath {
                rule_id: rule.id.clone(),
                path: display_path,
            });
        }
        Err(error) => {
            return Err(PlanError::InspectFailed {
                rule_id: rule.id.clone(),
                path: display_path,
                message: error.to_string(),
            });
        }
    };

    if meta.kind == EntryKind::Symlink {
        return Err(PlanError::SymlinkRejected {
            rule_id: rule.id.clone(),
            path: display_path,
        });
    }
    let expected_kind = match node.kind {
        ScanTreeNodeKind::Directory => EntryKind::Directory,
        ScanTreeNodeKind::File => EntryKind::File,
        ScanTreeNodeKind::Symlink => {
            return Err(PlanError::SymlinkRejected {
                rule_id: rule.id.clone(),
                path: display_path,
            });
        }
    };
    if meta.kind != expected_kind {
        return Err(PlanError::PathChanged {
            rule_id: rule.id.clone(),
            path: display_path,
        });
    }

    match fs.canonicalize(actual_path) {
        Ok(resolved) if same_location(&resolved, actual_path) => {
            if let Some(home) = home
                && is_protected_path(&resolved, home)
            {
                return Err(PlanError::ProtectedPath {
                    rule_id: rule.id.clone(),
                    path: display_path,
                });
            }
            Ok(())
        }
        _ => Err(PlanError::PathChanged {
            rule_id: rule.id.clone(),
            path: display_path,
        }),
    }
}

fn validate_retained_plan_item(
    item: &CleanupPlanItem,
    retained: &RetainedItem,
    scope: &CleanupScope<'_>,
    home: Option<&Path>,
    fs: &dyn FsPort,
) -> Result<PathBuf, PlanError> {
    if item.rule_id != retained.id || item.path != retained.path {
        return Err(PlanError::PathChanged {
            rule_id: item.target_id.clone(),
            path: item.path.clone(),
        });
    }
    if item.delete_mode != DeleteMode::Trash {
        return Err(PlanError::PermanentDeleteNotAllowed {
            rule_id: item.target_id.clone(),
        });
    }
    if retained.kind == RetainedKind::Symlink {
        return Err(PlanError::SymlinkRejected {
            rule_id: retained.id.clone(),
            path: retained.path.clone(),
        });
    }
    validate_fresh_retained(retained, scope.retained)?;
    let (root, actual_path) =
        locate_retained_item(scope.roots, retained).ok_or_else(|| PlanError::RetainedChanged {
            target_id: retained.id.clone(),
            path: retained.path.clone(),
        })?;
    ensure_retained_not_protected(retained, root, &actual_path, home)?;
    validate_root_path(&retained.id, &root.path, &root.display_path, fs)?;
    validate_retained_filesystem(retained, &actual_path, home, fs)?;
    Ok(actual_path)
}

fn validate_retained_filesystem(
    item: &RetainedItem,
    actual_path: &Path,
    home: Option<&Path>,
    fs: &dyn FsPort,
) -> Result<(), PlanError> {
    let display_path = item.path.clone();
    if let Some(home) = home
        && is_protected_path(&normalize_lexically(actual_path), home)
    {
        return Err(PlanError::ProtectedPath {
            rule_id: item.id.clone(),
            path: display_path,
        });
    }

    let meta = match fs.symlink_metadata(actual_path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(PlanError::MissingPath {
                rule_id: item.id.clone(),
                path: display_path,
            });
        }
        Err(error) => {
            return Err(PlanError::InspectFailed {
                rule_id: item.id.clone(),
                path: display_path,
                message: error.to_string(),
            });
        }
    };

    if meta.kind == EntryKind::Symlink {
        return Err(PlanError::SymlinkRejected {
            rule_id: item.id.clone(),
            path: display_path,
        });
    }
    let expected_kind = match item.kind {
        RetainedKind::Directory => EntryKind::Directory,
        RetainedKind::File => EntryKind::File,
        RetainedKind::Symlink => {
            return Err(PlanError::SymlinkRejected {
                rule_id: item.id.clone(),
                path: display_path,
            });
        }
    };
    if meta.kind != expected_kind {
        return Err(PlanError::PathChanged {
            rule_id: item.id.clone(),
            path: display_path,
        });
    }

    match fs.canonicalize(actual_path) {
        Ok(resolved) if same_location(&resolved, actual_path) => {
            if let Some(home) = home
                && is_protected_path(&resolved, home)
            {
                return Err(PlanError::ProtectedPath {
                    rule_id: item.id.clone(),
                    path: display_path,
                });
            }
            Ok(())
        }
        _ => Err(PlanError::PathChanged {
            rule_id: item.id.clone(),
            path: display_path,
        }),
    }
}

fn measure_retained_usage(
    item: &RetainedItem,
    actual_path: &Path,
    fs: &dyn FsPort,
) -> Result<(u64, u64), PlanError> {
    let usage = measure_path_usage(actual_path, item.kind, fs, None)
        .map_err(|error| PlanError::InspectFailed {
            rule_id: item.id.clone(),
            path: item.path.clone(),
            message: error.to_string(),
        })?
        .ok_or_else(|| PlanError::InspectFailed {
            rule_id: item.id.clone(),
            path: item.path.clone(),
            message: "retained item measurement was cancelled".to_string(),
        })?;
    Ok((usage.allocated_bytes, usage.file_count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_disk_core::{
        EntryMeta, ScanGroup, ScanIssue, ScanTarget, ScanTreeNode, ScanTreeNodeKind,
    };
    use agent_disk_rules::AppRootKind;
    use std::{cell::RefCell, collections::HashMap};

    #[derive(Default)]
    struct FakeFs {
        entries: HashMap<PathBuf, EntryMeta>,
        canonical: HashMap<PathBuf, PathBuf>,
        children: HashMap<PathBuf, Vec<PathBuf>>,
    }

    impl FakeFs {
        fn child(&mut self, parent: &str, child: &str) {
            self.children
                .entry(PathBuf::from(parent))
                .or_default()
                .push(PathBuf::from(child));
        }

        fn dir(&mut self, path: &str) {
            self.entries.insert(
                PathBuf::from(path),
                EntryMeta {
                    kind: EntryKind::Directory,
                    len: 0,
                    allocated_bytes: 0,
                    modified: None,
                    nlink: 1,
                    file_id: None,
                },
            );
        }

        fn symlink(&mut self, path: &str) {
            self.entries.insert(
                PathBuf::from(path),
                EntryMeta {
                    kind: EntryKind::Symlink,
                    len: 0,
                    allocated_bytes: 0,
                    modified: None,
                    nlink: 1,
                    file_id: None,
                },
            );
        }

        fn file(&mut self, path: &str) {
            self.entries.insert(
                PathBuf::from(path),
                EntryMeta {
                    kind: EntryKind::File,
                    len: 1024,
                    allocated_bytes: 4096,
                    modified: None,
                    nlink: 1,
                    file_id: None,
                },
            );
        }
    }

    impl FsPort for FakeFs {
        fn symlink_metadata(&self, path: &Path) -> io::Result<EntryMeta> {
            self.entries.get(path).cloned().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("missing {}", path.display()),
                )
            })
        }

        fn read_dir(&self, path: &Path) -> io::Result<Vec<PathBuf>> {
            Ok(self.children.get(path).cloned().unwrap_or_default())
        }

        fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
            Ok(self
                .canonical
                .get(path)
                .cloned()
                .unwrap_or_else(|| path.to_path_buf()))
        }

        fn read_prefix(&self, _path: &Path, _max_bytes: usize) -> io::Result<Vec<u8>> {
            Ok(Vec::new())
        }
    }

    struct FakeTrash {
        supported: bool,
        fail_paths: HashSet<PathBuf>,
        moved: RefCell<Vec<PathBuf>>,
    }

    impl FakeTrash {
        fn supported() -> Self {
            Self {
                supported: true,
                fail_paths: HashSet::new(),
                moved: RefCell::new(Vec::new()),
            }
        }

        fn fail_on(mut self, path: &str) -> Self {
            self.fail_paths.insert(PathBuf::from(path));
            self
        }
    }

    impl TrashPort for FakeTrash {
        fn capability(&self) -> TrashCapability {
            TrashCapability {
                supported: self.supported,
                detail: if self.supported {
                    None
                } else {
                    Some("trash disabled".to_string())
                },
            }
        }

        fn move_to_trash(&self, path: &Path) -> Result<TrashedItem, TrashError> {
            if self.fail_paths.contains(path) {
                return Err(TrashError::MoveFailed {
                    source: io::Error::new(io::ErrorKind::PermissionDenied, "denied"),
                });
            }
            self.moved.borrow_mut().push(path.to_path_buf());
            Ok(TrashedItem {
                original_path: path.to_path_buf(),
                trashed_path: PathBuf::from("/trash").join(
                    path.file_name()
                        .unwrap_or_else(|| std::ffi::OsStr::new("item")),
                ),
            })
        }
    }

    fn rule(id: &str, path: &str) -> ResolvedRule {
        ResolvedRule {
            id: id.to_string(),
            app_id: "test".to_string(),
            name: id.to_string(),
            category: "test".to_string(),
            path: PathBuf::from(path),
            display_path: path.to_string(),
            risk: RiskLevel::Safe,
            enabled: true,
            default_selected: true,
            delete_mode: DeleteMode::Trash,
        }
    }

    fn report(scan_id: &str, rules: &[&ResolvedRule]) -> ScanReport {
        let groups = rules
            .iter()
            .map(|rule| ScanGroup {
                id: rule.id.clone(),
                rule_id: rule.id.clone(),
                app_id: rule.app_id.clone(),
                name: rule.name.clone(),
                category: rule.category.clone(),
                path: rule.display_path.clone(),
                logical_bytes: 100,
                allocated_bytes: 4096,
                file_count: 3,
                directory_count: 1,
                symlink_count: 0,
                risk: rule.risk,
                default_selected: rule.default_selected,
                delete_mode: rule.delete_mode,
                modified_at: None,
                tree: ScanTreeNode {
                    id: rule.id.clone(),
                    name: rule.name.clone(),
                    path: rule.display_path.clone(),
                    kind: ScanTreeNodeKind::Directory,
                    allocated_bytes: 4096,
                    logical_bytes: 100,
                    file_count: 3,
                    children: Vec::new(),
                },
            })
            .collect::<Vec<_>>();
        let targets = rules
            .iter()
            .map(|rule| ScanTarget {
                rule_id: rule.id.clone(),
                name: rule.name.clone(),
                category: rule.category.clone(),
                path: rule.display_path.clone(),
                status: TargetStatus::Scanned,
            })
            .collect::<Vec<_>>();
        ScanReport {
            scan_id: scan_id.to_string(),
            started_at: "2026-01-01T00:00:00Z".to_string(),
            finished_at: "2026-01-01T00:00:01Z".to_string(),
            duration_ms: 1000,
            retained_finished_at: "2026-01-01T00:00:02Z".to_string(),
            retained_duration_ms: 250,
            cancelled: false,
            total_logical_bytes: 100,
            total_allocated_bytes: 4096,
            total_files: 3,
            total_directories: 1,
            rule_count: rules.len(),
            matched_group_count: groups.len(),
            groups,
            issues: Vec::<ScanIssue>::new(),
            targets,
            retained: Vec::new(),
            issues_suppressed: 0,
        }
    }

    fn rules_scope(rules: &[ResolvedRule]) -> CleanupScope<'_> {
        CleanupScope {
            rules,
            roots: &[],
            retained: &[],
        }
    }

    fn retained_root() -> ResolvedAppRoot {
        ResolvedAppRoot {
            id: "demo:data".to_string(),
            app_id: "demo".to_string(),
            kind: AppRootKind::Data,
            purpose: None,
            path: PathBuf::from("/data/demo"),
            display_path: "/data/demo".to_string(),
        }
    }

    fn retained_item(relative: &str, kind: RetainedKind) -> RetainedItem {
        let root = retained_root();
        let name = relative.split('/').next_back().unwrap_or(relative);
        RetainedItem {
            id: format!("{}:{}", root.id, relative),
            app_id: "demo".to_string(),
            category: "Demo".to_string(),
            root_path: root.display_path.clone(),
            name: name.to_string(),
            path: format!("{}/{}", root.display_path, relative),
            purpose: "会话数据".to_string(),
            kind,
            allocated_bytes: 0,
            file_count: 0,
        }
    }

    #[test]
    fn builds_plan_for_scanned_trash_rule() {
        let rule = rule("cache", "/data/cache");
        let mut fs = FakeFs::default();
        fs.dir("/data/cache");
        let report = report("scan-1", &[&rule]);

        let plan = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache".to_string()],
            None,
            &fs,
        )
        .unwrap();

        assert!(!plan.plan_id.is_empty());
        assert_eq!(plan.scan_id, "scan-1");
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].rule_id, "cache");
        assert_eq!(plan.items[0].delete_mode, DeleteMode::Trash);
        assert_eq!(plan.items[0].expected_allocated_bytes, 4096);
        assert_eq!(plan.items[0].expected_file_count, 3);
        assert_eq!(plan.total_allocated_bytes, 4096);
    }

    #[test]
    fn builds_and_executes_plan_for_file_rule() {
        let rule = rule("update.zip", "/data/update.zip");
        let mut fs = FakeFs::default();
        fs.file("/data/update.zip");
        let mut report = report("scan-1", &[&rule]);
        report.groups[0].tree.kind = ScanTreeNodeKind::File;
        let plan = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["update.zip".to_string()],
            None,
            &fs,
        )
        .unwrap();
        assert_eq!(plan.items[0].path, "/data/update.zip");
        assert_eq!(plan.items[0].expected_allocated_bytes, 4096);
        let trash = FakeTrash::supported();

        let result = execute_plan(
            &plan,
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            None,
            &fs,
            &trash,
        )
        .unwrap();

        assert_eq!(result.moved.len(), 1);
        assert_eq!(
            trash.moved.borrow().as_slice(),
            &[PathBuf::from("/data/update.zip")]
        );
    }

    #[test]
    fn deduplicates_selected_rule_ids() {
        let rule = rule("cache", "/data/cache");
        let mut fs = FakeFs::default();
        fs.dir("/data/cache");
        let report = report("scan-1", &[&rule]);

        let plan = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache".to_string(), "cache".to_string()],
            None,
            &fs,
        )
        .unwrap();

        assert_eq!(plan.items.len(), 1);
    }

    #[test]
    fn rejects_overlapping_selection() {
        let parent = rule("parent", "/data/cache");
        let child = rule("child", "/data/cache/sub");
        let report = report("scan-1", &[&parent, &child]);

        let error = build_plan(
            &report,
            &rules_scope(&[parent.clone(), child.clone()]),
            &["parent".to_string(), "child".to_string()],
            None,
            &FakeFs::default(),
        )
        .unwrap_err();

        assert!(matches!(error, PlanError::OverlappingSelection { .. }));
    }

    #[test]
    fn rejects_empty_selection() {
        let rule = rule("cache", "/data/cache");
        let report = report("scan-1", &[&rule]);
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &[],
            None,
            &FakeFs::default(),
        )
        .unwrap_err();
        assert_eq!(error, PlanError::EmptySelection);
    }

    #[test]
    fn rejects_cancelled_scan() {
        let rule = rule("cache", "/data/cache");
        let mut report = report("scan-1", &[&rule]);
        report.cancelled = true;
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache".to_string()],
            None,
            &FakeFs::default(),
        )
        .unwrap_err();
        assert_eq!(
            error,
            PlanError::ScanIncomplete {
                scan_id: "scan-1".to_string()
            }
        );
    }

    #[test]
    fn rejects_unknown_rule() {
        let rule = rule("cache", "/data/cache");
        let report = report("scan-1", &[&rule]);
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["other".to_string()],
            None,
            &FakeFs::default(),
        )
        .unwrap_err();
        assert_eq!(
            error,
            PlanError::UnknownRule {
                rule_id: "other".to_string()
            }
        );
    }

    #[test]
    fn rejects_rule_missing_from_report() {
        let rule = rule("cache", "/data/cache");
        let report = report("scan-1", &[]);
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache".to_string()],
            None,
            &FakeFs::default(),
        )
        .unwrap_err();
        assert_eq!(
            error,
            PlanError::RuleNotInReport {
                scan_id: "scan-1".to_string(),
                rule_id: "cache".to_string()
            }
        );
    }

    #[test]
    fn rejects_rule_that_was_not_scanned() {
        let rule = rule("cache", "/data/cache");
        let mut report = report("scan-1", &[&rule]);
        report.targets[0].status = TargetStatus::Missing;
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache".to_string()],
            None,
            &FakeFs::default(),
        )
        .unwrap_err();
        assert_eq!(
            error,
            PlanError::RuleNotScanned {
                rule_id: "cache".to_string()
            }
        );
    }

    #[test]
    fn rejects_protected_path() {
        let rule = rule("caches", "/Users/example/Library/Caches");
        let mut fs = FakeFs::default();
        fs.dir("/Users/example/Library/Caches");
        let report = report("scan-1", &[&rule]);
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["caches".to_string()],
            Some(Path::new("/Users/example")),
            &fs,
        )
        .unwrap_err();
        assert!(matches!(error, PlanError::ProtectedPath { .. }));
    }

    #[test]
    fn rejects_disabled_or_protected_rule() {
        let mut disabled = rule("cache", "/data/cache");
        disabled.enabled = false;
        let report = report("scan-1", &[]);
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&disabled)),
            &["cache".to_string()],
            None,
            &FakeFs::default(),
        )
        .unwrap_err();
        assert_eq!(
            error,
            PlanError::RuleNotEligible {
                rule_id: "cache".to_string()
            }
        );

        let mut protected = rule("cache", "/data/cache");
        protected.risk = RiskLevel::Protected;
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&protected)),
            &["cache".to_string()],
            None,
            &FakeFs::default(),
        )
        .unwrap_err();
        assert_eq!(
            error,
            PlanError::RuleNotEligible {
                rule_id: "cache".to_string()
            }
        );
    }

    #[test]
    fn rejects_permanent_delete_mode() {
        let mut rule = rule("cache", "/data/cache");
        rule.delete_mode = DeleteMode::Permanent;
        let report = report("scan-1", &[&rule]);
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache".to_string()],
            None,
            &FakeFs::default(),
        )
        .unwrap_err();
        assert_eq!(
            error,
            PlanError::PermanentDeleteNotAllowed {
                rule_id: "cache".to_string()
            }
        );
    }

    #[test]
    fn rejects_missing_path() {
        let rule = rule("cache", "/data/cache");
        let report = report("scan-1", &[&rule]);
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache".to_string()],
            None,
            &FakeFs::default(),
        )
        .unwrap_err();
        assert!(matches!(error, PlanError::MissingPath { .. }));
    }

    #[test]
    fn rejects_symlink_swap() {
        let rule = rule("cache", "/data/cache");
        let mut fs = FakeFs::default();
        fs.symlink("/data/cache");
        let report = report("scan-1", &[&rule]);
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache".to_string()],
            None,
            &fs,
        )
        .unwrap_err();
        assert_eq!(
            error,
            PlanError::SymlinkRejected {
                rule_id: "cache".to_string(),
                path: "/data/cache".to_string()
            }
        );
    }

    #[test]
    fn rejects_canonical_path_change() {
        let rule = rule("cache", "/data/cache");
        let mut fs = FakeFs::default();
        fs.dir("/data/cache");
        fs.canonical.insert(
            PathBuf::from("/data/cache"),
            PathBuf::from("/data/elsewhere"),
        );
        let report = report("scan-1", &[&rule]);
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache".to_string()],
            None,
            &fs,
        )
        .unwrap_err();
        assert_eq!(
            error,
            PlanError::PathChanged {
                rule_id: "cache".to_string(),
                path: "/data/cache".to_string()
            }
        );
    }

    #[test]
    fn accepts_case_normalized_canonical_path() {
        let rule = rule("cache", "/data/Cache");
        let mut fs = FakeFs::default();
        fs.dir("/data/Cache");
        fs.canonical
            .insert(PathBuf::from("/data/Cache"), PathBuf::from("/data/cache"));
        let report = report("scan-1", &[&rule]);
        let plan = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache".to_string()],
            None,
            &fs,
        )
        .unwrap();
        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].path, "/data/Cache");
    }

    #[test]
    fn executes_plan_and_moves_items_to_trash() {
        let rule = rule("cache", "/data/cache");
        let mut fs = FakeFs::default();
        fs.dir("/data/cache");
        let report = report("scan-1", &[&rule]);
        let plan = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache".to_string()],
            None,
            &fs,
        )
        .unwrap();
        let trash = FakeTrash::supported();

        let result = execute_plan(
            &plan,
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            None,
            &fs,
            &trash,
        )
        .unwrap();

        assert_eq!(result.plan_id, plan.plan_id);
        assert_eq!(result.moved.len(), 1);
        assert_eq!(result.failed.len(), 0);
        assert_eq!(result.total_moved_bytes, 4096);
        assert_eq!(result.moved[0].rule_id, "cache");
        assert!(result.moved[0].trashed_path.contains("cache"));
        assert_eq!(
            trash.moved.borrow().as_slice(),
            &[PathBuf::from("/data/cache")]
        );
    }

    #[test]
    fn revalidates_before_moving_any_item() {
        let first = rule("first", "/data/first");
        let second = rule("second", "/data/second");
        let mut fs = FakeFs::default();
        fs.dir("/data/first");
        fs.dir("/data/second");
        let report = report("scan-1", &[&first, &second]);
        let plan = build_plan(
            &report,
            &rules_scope(&[first.clone(), second.clone()]),
            &["first".to_string(), "second".to_string()],
            None,
            &fs,
        )
        .unwrap();

        fs.symlink("/data/second");
        let trash = FakeTrash::supported();
        let error = execute_plan(
            &plan,
            &report,
            &rules_scope(&[first.clone(), second.clone()]),
            None,
            &fs,
            &trash,
        )
        .unwrap_err();

        assert!(matches!(
            error,
            ExecuteError::Validation(PlanError::SymlinkRejected { .. })
        ));
        assert!(trash.moved.borrow().is_empty());
    }

    #[test]
    fn reports_partial_failures_without_hiding_them() {
        let first = rule("first", "/data/first");
        let second = rule("second", "/data/second");
        let mut fs = FakeFs::default();
        fs.dir("/data/first");
        fs.dir("/data/second");
        let report = report("scan-1", &[&first, &second]);
        let plan = build_plan(
            &report,
            &rules_scope(&[first.clone(), second.clone()]),
            &["first".to_string(), "second".to_string()],
            None,
            &fs,
        )
        .unwrap();
        let trash = FakeTrash::supported().fail_on("/data/second");

        let result = execute_plan(
            &plan,
            &report,
            &rules_scope(&[first.clone(), second.clone()]),
            None,
            &fs,
            &trash,
        )
        .unwrap();

        assert_eq!(result.moved.len(), 1);
        assert_eq!(result.moved[0].rule_id, "first");
        assert_eq!(result.failed.len(), 1);
        assert_eq!(result.failed[0].rule_id, "second");
        assert!(result.failed[0].message.contains("denied"));
        assert_eq!(result.total_moved_bytes, 4096);
    }

    #[test]
    fn rejects_when_trash_is_unavailable() {
        let rule = rule("cache", "/data/cache");
        let mut fs = FakeFs::default();
        fs.dir("/data/cache");
        let report = report("scan-1", &[&rule]);
        let plan = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache".to_string()],
            None,
            &fs,
        )
        .unwrap();
        let trash = FakeTrash {
            supported: false,
            fail_paths: HashSet::new(),
            moved: RefCell::new(Vec::new()),
        };

        let error = execute_plan(
            &plan,
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            None,
            &fs,
            &trash,
        )
        .unwrap_err();

        assert!(matches!(error, ExecuteError::TrashUnavailable(_)));
    }

    fn report_with_children(rule: &ResolvedRule) -> ScanReport {
        let mut report = report("scan-1", &[rule]);
        report.groups[0].tree.children = vec![
            ScanTreeNode {
                id: "cache#2".to_string(),
                name: "nested".to_string(),
                path: "/data/cache/nested".to_string(),
                kind: ScanTreeNodeKind::Directory,
                allocated_bytes: 8192,
                logical_bytes: 2048,
                file_count: 2,
                children: vec![ScanTreeNode {
                    id: "cache#3".to_string(),
                    name: "inner.bin".to_string(),
                    path: "/data/cache/nested/inner.bin".to_string(),
                    kind: ScanTreeNodeKind::File,
                    allocated_bytes: 4096,
                    logical_bytes: 1024,
                    file_count: 1,
                    children: Vec::new(),
                }],
            },
            ScanTreeNode {
                id: "cache#1".to_string(),
                name: "big.bin".to_string(),
                path: "/data/cache/big.bin".to_string(),
                kind: ScanTreeNodeKind::File,
                allocated_bytes: 4096,
                logical_bytes: 1024,
                file_count: 1,
                children: Vec::new(),
            },
        ];
        report
    }

    #[test]
    fn builds_plan_for_child_file_and_directory_targets() {
        let rule = rule("cache", "/data/cache");
        let mut fs = FakeFs::default();
        fs.dir("/data/cache");
        fs.dir("/data/cache/nested");
        fs.file("/data/cache/nested/inner.bin");
        fs.file("/data/cache/big.bin");
        let report = report_with_children(&rule);

        let plan = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache#1".to_string(), "cache#2".to_string()],
            None,
            &fs,
        )
        .unwrap();

        assert_eq!(plan.items.len(), 2);
        assert_eq!(plan.items[0].target_id, "cache#1");
        assert_eq!(plan.items[0].rule_id, "cache");
        assert_eq!(plan.items[0].name, "big.bin");
        assert_eq!(plan.items[0].path, "/data/cache/big.bin");
        assert_eq!(plan.items[0].expected_allocated_bytes, 4096);
        assert_eq!(plan.items[0].expected_file_count, 1);
        assert_eq!(plan.items[1].target_id, "cache#2");
        assert_eq!(plan.items[1].name, "nested");
        assert_eq!(plan.items[1].expected_file_count, 2);
        assert_eq!(plan.total_allocated_bytes, 12288);
    }

    #[test]
    fn rejects_unknown_target_id() {
        let rule = rule("cache", "/data/cache");
        let report = report_with_children(&rule);
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache#999".to_string()],
            None,
            &FakeFs::default(),
        )
        .unwrap_err();

        assert_eq!(
            error,
            PlanError::UnknownRule {
                rule_id: "cache#999".to_string()
            }
        );
    }

    #[test]
    fn rejects_overlapping_child_targets() {
        let rule = rule("cache", "/data/cache");
        let report = report_with_children(&rule);
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache#2".to_string(), "cache#3".to_string()],
            None,
            &FakeFs::default(),
        )
        .unwrap_err();

        assert!(matches!(error, PlanError::OverlappingSelection { .. }));
    }

    #[test]
    fn rejects_child_target_swapped_to_symlink() {
        let rule = rule("cache", "/data/cache");
        let mut fs = FakeFs::default();
        fs.dir("/data/cache");
        fs.symlink("/data/cache/nested");
        let report = report_with_children(&rule);
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache#2".to_string()],
            None,
            &fs,
        )
        .unwrap_err();

        assert_eq!(
            error,
            PlanError::SymlinkRejected {
                rule_id: "cache".to_string(),
                path: "/data/cache/nested".to_string()
            }
        );
    }

    #[test]
    fn rejects_child_target_outside_rule_root() {
        let rule = rule("cache", "/data/cache");
        let mut report = report_with_children(&rule);
        report.groups[0].tree.children[1].path = "/data/cache/../elsewhere".to_string();
        let error = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache#1".to_string()],
            None,
            &FakeFs::default(),
        )
        .unwrap_err();

        assert!(matches!(error, PlanError::PathChanged { .. }));
    }

    #[test]
    fn executes_child_target_and_leaves_siblings_in_place() {
        let rule = rule("cache", "/data/cache");
        let mut fs = FakeFs::default();
        fs.dir("/data/cache");
        fs.dir("/data/cache/nested");
        fs.file("/data/cache/nested/inner.bin");
        fs.file("/data/cache/big.bin");
        let report = report_with_children(&rule);
        let plan = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache#1".to_string()],
            None,
            &fs,
        )
        .unwrap();
        let trash = FakeTrash::supported();

        let result = execute_plan(
            &plan,
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            None,
            &fs,
            &trash,
        )
        .unwrap();

        assert_eq!(result.moved.len(), 1);
        assert_eq!(result.moved[0].path, "/data/cache/big.bin");
        assert_eq!(result.moved[0].name, "big.bin");
        assert_eq!(result.total_moved_bytes, 4096);
        assert_eq!(
            trash.moved.borrow().as_slice(),
            &[PathBuf::from("/data/cache/big.bin")]
        );
        assert!(!trash.moved.borrow().contains(&PathBuf::from("/data/cache")));
    }

    #[test]
    fn execute_rejects_tampered_target_id_before_moving() {
        let rule = rule("cache", "/data/cache");
        let mut fs = FakeFs::default();
        fs.dir("/data/cache");
        fs.dir("/data/cache/nested");
        fs.file("/data/cache/big.bin");
        let report = report_with_children(&rule);
        let mut plan = build_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache#1".to_string()],
            None,
            &fs,
        )
        .unwrap();
        plan.items[0].target_id = "cache#999".to_string();
        let trash = FakeTrash::supported();

        let error = execute_plan(
            &plan,
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            None,
            &fs,
            &trash,
        )
        .unwrap_err();

        assert!(matches!(
            error,
            ExecuteError::Validation(PlanError::UnknownTarget { .. })
        ));
        assert!(trash.moved.borrow().is_empty());
    }

    #[test]
    fn execute_rejects_report_from_another_scan() {
        let rule = rule("cache", "/data/cache");
        let mut fs = FakeFs::default();
        fs.dir("/data/cache");
        fs.dir("/data/cache/nested");
        fs.file("/data/cache/big.bin");
        let original_report = report_with_children(&rule);
        let plan = build_plan(
            &original_report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache#1".to_string()],
            None,
            &fs,
        )
        .unwrap();
        let other_report = report("scan-2", &[&rule]);
        let trash = FakeTrash::supported();

        let error = execute_plan(
            &plan,
            &other_report,
            &rules_scope(std::slice::from_ref(&rule)),
            None,
            &fs,
            &trash,
        )
        .unwrap_err();

        assert!(matches!(
            error,
            ExecuteError::Validation(PlanError::ScanIncomplete { .. })
        ));
        assert!(trash.moved.borrow().is_empty());
    }

    fn retained_report(items: &[RetainedItem]) -> ScanReport {
        let mut report = report("scan-1", &[]);
        report.retained = items.to_vec();
        report
    }

    #[test]
    fn builds_and_executes_plan_for_retained_directory() {
        let root = retained_root();
        let item = retained_item("sessions", RetainedKind::Directory);
        let mut fs = FakeFs::default();
        fs.dir("/data/demo");
        fs.dir("/data/demo/sessions");
        fs.file("/data/demo/sessions/keep.bin");
        fs.child("/data/demo/sessions", "/data/demo/sessions/keep.bin");
        let report = retained_report(std::slice::from_ref(&item));
        let roots = [root];
        let retained = [item];
        let scope = CleanupScope {
            rules: &[],
            roots: &roots,
            retained: &retained,
        };

        let plan = build_plan(
            &report,
            &scope,
            &["demo:data:sessions".to_string()],
            None,
            &fs,
        )
        .unwrap();

        assert_eq!(plan.items.len(), 1);
        assert_eq!(plan.items[0].target_id, "demo:data:sessions");
        assert_eq!(plan.items[0].rule_id, "demo:data:sessions");
        assert_eq!(plan.items[0].name, "sessions");
        assert_eq!(plan.items[0].path, "/data/demo/sessions");
        assert_eq!(plan.items[0].risk, RiskLevel::Review);
        assert_eq!(plan.items[0].delete_mode, DeleteMode::Trash);
        assert_eq!(plan.items[0].expected_allocated_bytes, 4096);
        assert_eq!(plan.items[0].expected_file_count, 1);
        assert_eq!(plan.total_allocated_bytes, 4096);

        let trash = FakeTrash::supported();
        let result = execute_plan(&plan, &report, &scope, None, &fs, &trash).unwrap();
        assert_eq!(result.moved.len(), 1);
        assert_eq!(result.failed.len(), 0);
        assert_eq!(result.total_moved_bytes, 4096);
        assert_eq!(
            trash.moved.borrow().as_slice(),
            &[PathBuf::from("/data/demo/sessions")]
        );
    }

    #[test]
    fn builds_plan_for_retained_file() {
        let root = retained_root();
        let item = retained_item("config.json", RetainedKind::File);
        let mut fs = FakeFs::default();
        fs.dir("/data/demo");
        fs.file("/data/demo/config.json");
        let report = retained_report(std::slice::from_ref(&item));
        let roots = [root];
        let retained = [item];
        let scope = CleanupScope {
            rules: &[],
            roots: &roots,
            retained: &retained,
        };

        let plan = build_plan(
            &report,
            &scope,
            &["demo:data:config.json".to_string()],
            None,
            &fs,
        )
        .unwrap();

        assert_eq!(plan.items[0].expected_allocated_bytes, 4096);
        assert_eq!(plan.items[0].expected_file_count, 1);
        assert_eq!(plan.items[0].risk, RiskLevel::Review);
    }

    #[test]
    fn rejects_retained_no_longer_in_current_scope() {
        let root = retained_root();
        let item = retained_item("sessions", RetainedKind::Directory);
        let mut fs = FakeFs::default();
        fs.dir("/data/demo");
        fs.dir("/data/demo/sessions");
        let report = retained_report(std::slice::from_ref(&item));
        let roots = [root];
        let scope = CleanupScope {
            rules: &[],
            roots: &roots,
            retained: &[],
        };

        let error = build_plan(
            &report,
            &scope,
            &["demo:data:sessions".to_string()],
            None,
            &fs,
        )
        .unwrap_err();

        assert_eq!(
            error,
            PlanError::RetainedNotInScope {
                target_id: "demo:data:sessions".to_string()
            }
        );
    }

    #[test]
    fn rejects_retained_symlink_target() {
        let root = retained_root();
        let item = retained_item("link", RetainedKind::Symlink);
        let report = retained_report(std::slice::from_ref(&item));
        let roots = [root];
        let retained = [item];
        let scope = CleanupScope {
            rules: &[],
            roots: &roots,
            retained: &retained,
        };

        let error = build_plan(
            &report,
            &scope,
            &["demo:data:link".to_string()],
            None,
            &FakeFs::default(),
        )
        .unwrap_err();

        assert!(matches!(error, PlanError::SymlinkRejected { .. }));
    }

    #[test]
    fn rejects_overlapping_retained_selection() {
        let root = retained_root();
        let container = retained_item("Default", RetainedKind::Directory);
        let cookie = retained_item("Default/Cookies", RetainedKind::Directory);
        let mut fs = FakeFs::default();
        fs.dir("/data/demo");
        fs.dir("/data/demo/Default");
        fs.dir("/data/demo/Default/Cookies");
        let report = retained_report(&[container.clone(), cookie.clone()]);
        let roots = [root];
        let retained = [container, cookie];
        let scope = CleanupScope {
            rules: &[],
            roots: &roots,
            retained: &retained,
        };

        let error = build_plan(
            &report,
            &scope,
            &[
                "demo:data:Default".to_string(),
                "demo:data:Default/Cookies".to_string(),
            ],
            None,
            &fs,
        )
        .unwrap_err();

        assert!(matches!(error, PlanError::OverlappingSelection { .. }));
    }

    #[test]
    fn execute_revalidates_retained_target_before_moving() {
        let root = retained_root();
        let item = retained_item("sessions", RetainedKind::Directory);
        let mut fs = FakeFs::default();
        fs.dir("/data/demo");
        fs.dir("/data/demo/sessions");
        let report = retained_report(std::slice::from_ref(&item));
        let roots = [root];
        let retained = [item];
        let scope = CleanupScope {
            rules: &[],
            roots: &roots,
            retained: &retained,
        };
        let plan = build_plan(
            &report,
            &scope,
            &["demo:data:sessions".to_string()],
            None,
            &fs,
        )
        .unwrap();

        fs.symlink("/data/demo/sessions");
        let trash = FakeTrash::supported();
        let error = execute_plan(&plan, &report, &scope, None, &fs, &trash).unwrap_err();

        assert!(matches!(
            error,
            ExecuteError::Validation(PlanError::SymlinkRejected { .. })
        ));
        assert!(trash.moved.borrow().is_empty());
    }

    #[test]
    fn execute_rejects_tampered_retained_plan_item() {
        let root = retained_root();
        let item = retained_item("sessions", RetainedKind::Directory);
        let mut fs = FakeFs::default();
        fs.dir("/data/demo");
        fs.dir("/data/demo/sessions");
        let report = retained_report(std::slice::from_ref(&item));
        let roots = [root];
        let retained = [item];
        let scope = CleanupScope {
            rules: &[],
            roots: &roots,
            retained: &retained,
        };
        let mut plan = build_plan(
            &report,
            &scope,
            &["demo:data:sessions".to_string()],
            None,
            &fs,
        )
        .unwrap();
        plan.items[0].path = "/data/demo/elsewhere".to_string();
        let trash = FakeTrash::supported();

        let error = execute_plan(&plan, &report, &scope, None, &fs, &trash).unwrap_err();

        assert!(matches!(
            error,
            ExecuteError::Validation(PlanError::PathChanged { .. })
        ));
        assert!(trash.moved.borrow().is_empty());
    }
}
