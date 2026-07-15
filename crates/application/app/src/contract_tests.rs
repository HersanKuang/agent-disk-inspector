use crate::{
    AppError, AppOverview, CleanupHistoryEntry, CleanupHistoryItem, CleanupHistoryItemStatus,
    ErrorCode, ScanApp, ScanAppConfidence, ScanTrendApp, ScanTrendEntry,
};
use agent_disk_cleanup::{
    CleanupFailure, CleanupPlan, CleanupPlanItem, CleanupResult, CleanupResultItem,
};
use agent_disk_core::{
    RetainedItem, RetainedKind, ScanGroup, ScanIssue, ScanProgress, ScanReport, ScanTarget,
    ScanTreeNode, ScanTreeNodeKind, TargetStatus,
};
use agent_disk_platform::PlatformCapabilities;
use agent_disk_rules::{DeleteMode, RiskLevel};
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn keys(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .expect("contract payload must be a JSON object")
        .keys()
        .cloned()
        .collect()
}

fn expected(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

fn sample_tree() -> ScanTreeNode {
    ScanTreeNode {
        id: "cache".to_string(),
        name: "Cache".to_string(),
        path: "~/Library/Caches/demo".to_string(),
        kind: ScanTreeNodeKind::Directory,
        allocated_bytes: 4096,
        logical_bytes: 10,
        file_count: 1,
        children: Vec::new(),
    }
}

fn sample_group() -> ScanGroup {
    ScanGroup {
        id: "cache".to_string(),
        rule_id: "cache".to_string(),
        app_id: "demo".to_string(),
        name: "Cache".to_string(),
        category: "Demo".to_string(),
        path: "~/Library/Caches/demo".to_string(),
        logical_bytes: 10,
        allocated_bytes: 4096,
        file_count: 1,
        directory_count: 1,
        symlink_count: 0,
        risk: RiskLevel::Safe,
        default_selected: true,
        delete_mode: DeleteMode::Trash,
        modified_at: None,
        tree: sample_tree(),
    }
}

fn sample_report() -> ScanReport {
    ScanReport {
        scan_id: "scan-1".to_string(),
        started_at: "2026-01-01T00:00:00Z".to_string(),
        finished_at: "2026-01-01T00:00:01Z".to_string(),
        duration_ms: 1000,
        retained_finished_at: "2026-01-01T00:00:02Z".to_string(),
        retained_duration_ms: 250,
        cancelled: false,
        total_logical_bytes: 10,
        total_allocated_bytes: 4096,
        total_files: 1,
        total_directories: 1,
        rule_count: 1,
        matched_group_count: 1,
        groups: vec![sample_group()],
        issues: vec![ScanIssue {
            rule_id: Some("cache".to_string()),
            path: None,
            message: "sample".to_string(),
        }],
        targets: vec![ScanTarget {
            rule_id: "cache".to_string(),
            name: "Cache".to_string(),
            category: "Demo".to_string(),
            path: "~/Library/Caches/demo".to_string(),
            status: TargetStatus::Scanned,
        }],
        retained: vec![RetainedItem {
            id: "demo:app-support:sessions".to_string(),
            app_id: "demo".to_string(),
            category: "Demo".to_string(),
            root_path: "~/Library/Application Support/Demo".to_string(),
            name: "sessions".to_string(),
            path: "~/Library/Application Support/Demo/sessions".to_string(),
            purpose: "会话数据".to_string(),
            kind: RetainedKind::Directory,
            allocated_bytes: 4096,
            file_count: 3,
        }],
        issues_suppressed: 0,
    }
}

#[test]
fn scan_report_contract_keys_are_stable() {
    let value = serde_json::to_value(sample_report()).unwrap();
    assert_eq!(
        keys(&value),
        expected(&[
            "scanId",
            "startedAt",
            "finishedAt",
            "durationMs",
            "retainedFinishedAt",
            "retainedDurationMs",
            "cancelled",
            "totalLogicalBytes",
            "totalAllocatedBytes",
            "totalFiles",
            "totalDirectories",
            "ruleCount",
            "matchedGroupCount",
            "groups",
            "issues",
            "targets",
            "retained",
            "issuesSuppressed",
        ])
    );
    assert_eq!(
        keys(&value["retained"][0]),
        expected(&[
            "id",
            "appId",
            "category",
            "rootPath",
            "name",
            "path",
            "purpose",
            "kind",
            "allocatedBytes",
            "fileCount",
        ])
    );
    assert_eq!(value["retained"][0]["kind"], json!("directory"));

    assert_eq!(
        keys(&value["groups"][0]),
        expected(&[
            "id",
            "ruleId",
            "appId",
            "name",
            "category",
            "path",
            "logicalBytes",
            "allocatedBytes",
            "fileCount",
            "directoryCount",
            "symlinkCount",
            "risk",
            "defaultSelected",
            "deleteMode",
            "modifiedAt",
            "tree",
        ])
    );
    assert_eq!(
        keys(&value["groups"][0]["tree"]),
        expected(&[
            "id",
            "name",
            "path",
            "kind",
            "allocatedBytes",
            "logicalBytes",
            "fileCount",
            "children",
        ])
    );
    assert_eq!(value["groups"][0]["tree"]["kind"], json!("directory"));
    assert_eq!(
        keys(&value["issues"][0]),
        expected(&["ruleId", "path", "message"])
    );
    assert_eq!(
        keys(&value["targets"][0]),
        expected(&["ruleId", "name", "category", "path", "status"])
    );
    assert_eq!(value["groups"][0]["risk"], json!("safe"));
    assert_eq!(value["groups"][0]["deleteMode"], json!("trash"));
    assert_eq!(value["targets"][0]["status"], json!("scanned"));
}

#[test]
fn scan_progress_contract_keys_are_stable() {
    let value = serde_json::to_value(ScanProgress {
        scan_id: "scan-1".to_string(),
        current_rule_id: Some("cache".to_string()),
        current_rule_name: Some("Cache".to_string()),
        completed_rules: 1,
        total_rules: 2,
        files_seen: 3,
        bytes_seen: 4,
    })
    .unwrap();

    assert_eq!(
        keys(&value),
        expected(&[
            "scanId",
            "currentRuleId",
            "currentRuleName",
            "completedRules",
            "totalRules",
            "filesSeen",
            "bytesSeen",
        ])
    );
}

#[test]
fn target_status_contract_values_are_stable() {
    let values = [
        TargetStatus::Scanned,
        TargetStatus::Missing,
        TargetStatus::SkippedSymlink,
        TargetStatus::SkippedOverlap,
        TargetStatus::Cancelled,
        TargetStatus::Error,
    ]
    .iter()
    .map(|status| serde_json::to_value(status).unwrap())
    .collect::<Vec<_>>();

    assert_eq!(
        values,
        vec![
            json!("scanned"),
            json!("missing"),
            json!("skipped_symlink"),
            json!("skipped_overlap"),
            json!("cancelled"),
            json!("error"),
        ]
    );
}

#[test]
fn cleanup_contract_keys_are_stable() {
    let plan = serde_json::to_value(CleanupPlan {
        plan_id: "plan-1".to_string(),
        scan_id: "scan-1".to_string(),
        created_at: "2026-01-01T00:00:02Z".to_string(),
        items: vec![CleanupPlanItem {
            target_id: "cache".to_string(),
            rule_id: "cache".to_string(),
            name: "Cache".to_string(),
            path: "~/Library/Caches/demo".to_string(),
            risk: RiskLevel::Safe,
            delete_mode: DeleteMode::Trash,
            expected_allocated_bytes: 4096,
            expected_file_count: 1,
        }],
        total_allocated_bytes: 4096,
    })
    .unwrap();
    assert_eq!(
        keys(&plan),
        expected(&[
            "planId",
            "scanId",
            "createdAt",
            "items",
            "totalAllocatedBytes",
        ])
    );
    assert_eq!(
        keys(&plan["items"][0]),
        expected(&[
            "targetId",
            "ruleId",
            "name",
            "path",
            "risk",
            "deleteMode",
            "expectedAllocatedBytes",
            "expectedFileCount",
        ])
    );
    assert_eq!(plan["items"][0]["deleteMode"], json!("trash"));

    let result = serde_json::to_value(CleanupResult {
        plan_id: "plan-1".to_string(),
        moved: vec![CleanupResultItem {
            rule_id: "cache".to_string(),
            name: "Cache".to_string(),
            path: "~/Library/Caches/demo".to_string(),
            trashed_path: "/Users/example/.Trash/demo".to_string(),
            allocated_bytes: 4096,
        }],
        failed: vec![CleanupFailure {
            rule_id: "other".to_string(),
            name: "Other".to_string(),
            path: "~/Library/Caches/other".to_string(),
            message: "denied".to_string(),
        }],
        total_moved_bytes: 4096,
    })
    .unwrap();
    assert_eq!(
        keys(&result),
        expected(&["planId", "moved", "failed", "totalMovedBytes"])
    );
    assert_eq!(
        keys(&result["moved"][0]),
        expected(&["ruleId", "name", "path", "trashedPath", "allocatedBytes",])
    );
    assert_eq!(
        keys(&result["failed"][0]),
        expected(&["ruleId", "name", "path", "message"])
    );
}

#[test]
fn cleanup_history_contract_keys_are_stable() {
    let entry = serde_json::to_value(CleanupHistoryEntry {
        id: "plan-1".to_string(),
        finished_at: "2026-01-01T00:00:02Z".to_string(),
        moved_count: 1,
        failed_count: 1,
        total_moved_bytes: 4096,
        items: vec![
            CleanupHistoryItem {
                name: "Cache".to_string(),
                bytes: 4096,
                status: CleanupHistoryItemStatus::Moved,
                message: None,
            },
            CleanupHistoryItem {
                name: "Other".to_string(),
                bytes: 8192,
                status: CleanupHistoryItemStatus::Failed,
                message: Some("denied".to_string()),
            },
        ],
    })
    .unwrap();

    assert_eq!(
        keys(&entry),
        expected(&[
            "id",
            "finishedAt",
            "movedCount",
            "failedCount",
            "totalMovedBytes",
            "items",
        ])
    );
    assert_eq!(
        keys(&entry["items"][0]),
        expected(&["name", "bytes", "status", "message"])
    );
    assert_eq!(entry["items"][0]["status"], json!("moved"));
    assert_eq!(entry["items"][1]["status"], json!("failed"));
    assert_eq!(entry["items"][0]["message"], json!(null));
    assert_eq!(entry["items"][1]["message"], json!("denied"));
}

#[test]
fn scan_trend_contract_keys_are_stable() {
    let entry = serde_json::to_value(ScanTrendEntry {
        id: "scan-1".to_string(),
        finished_at: "2026-01-01T00:00:02Z".to_string(),
        total_bytes: 6144,
        cleanable_bytes: 4096,
        retained_bytes: 2048,
        apps: vec![ScanTrendApp {
            app_id: "demo".to_string(),
            bytes: 6144,
        }],
    })
    .unwrap();

    assert_eq!(
        keys(&entry),
        expected(&[
            "id",
            "finishedAt",
            "totalBytes",
            "cleanableBytes",
            "retainedBytes",
            "apps",
        ])
    );
    assert_eq!(keys(&entry["apps"][0]), expected(&["appId", "bytes"]));
}

#[test]
fn overview_and_platform_contract_keys_are_stable() {
    let overview = serde_json::to_value(AppOverview {
        app_version: "0.1.0".to_string(),
        platform: PlatformCapabilities {
            os: "macos".to_string(),
            arch: "aarch64".to_string(),
            supports_trash: true,
        },
        scan_tools: vec!["Demo".to_string()],
        scan_issue_count: 0,
        apps: vec![ScanApp {
            id: "demo".to_string(),
            name: "Demo".to_string(),
            icon_data_url: Some("data:image/png;base64,AA==".to_string()),
            confidence: ScanAppConfidence::Curated,
        }],
    })
    .unwrap();

    assert_eq!(
        keys(&overview),
        expected(&[
            "appVersion",
            "platform",
            "scanTools",
            "scanIssueCount",
            "apps",
        ])
    );
    assert_eq!(
        keys(&overview["platform"]),
        expected(&["os", "arch", "supportsTrash"])
    );
    assert_eq!(
        keys(&overview["apps"][0]),
        expected(&["id", "name", "iconDataUrl", "confidence"])
    );
    assert_eq!(overview["apps"][0]["confidence"], json!("curated"));
}

#[test]
fn app_error_contract_keys_and_codes_are_stable() {
    let error = AppError::scan_not_found("scan-1");
    let value = serde_json::to_value(&error).unwrap();

    assert_eq!(keys(&value), expected(&["code", "message", "detail"]));
    assert_eq!(value["code"], json!("scan_not_found"));

    let codes = [
        ErrorCode::RulesLoad,
        ErrorCode::InvalidSelection,
        ErrorCode::ScanNotFound,
        ErrorCode::ScanTaskFailed,
        ErrorCode::CleanupRejected,
        ErrorCode::CleanupNotFound,
        ErrorCode::CleanupFailed,
        ErrorCode::HistoryUnavailable,
        ErrorCode::TrendUnavailable,
        ErrorCode::RevealRejected,
        ErrorCode::RevealFailed,
        ErrorCode::Internal,
    ]
    .iter()
    .map(|code| serde_json::to_value(code).unwrap())
    .collect::<Vec<_>>();
    assert_eq!(
        codes,
        vec![
            json!("rules_load"),
            json!("invalid_selection"),
            json!("scan_not_found"),
            json!("scan_task_failed"),
            json!("cleanup_rejected"),
            json!("cleanup_not_found"),
            json!("cleanup_failed"),
            json!("history_unavailable"),
            json!("trend_unavailable"),
            json!("reveal_rejected"),
            json!("reveal_failed"),
            json!("internal"),
        ]
    );
}
