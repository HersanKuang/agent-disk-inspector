use crate::error::AppError;
use agent_disk_cleanup::{CleanupPlan, CleanupResult};
use agent_disk_platform::app_config_dir;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
};

/// 与 apps/desktop/src-tauri/tauri.conf.json 的 identifier 保持一致。
const APP_IDENTIFIER: &str = "com.hersan.agentdiskinspector";
const HISTORY_FILE_NAME: &str = "cleanup-history.jsonl";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanupHistoryItemStatus {
    Moved,
    Failed,
}

/// 清理批次中的单项结果；不保存路径，只保留展示所需的名称、大小与结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupHistoryItem {
    pub name: String,
    /// 已移入废纸篓的项目为其实际大小；失败项目为清理计划中的预计大小。
    pub bytes: u64,
    pub status: CleanupHistoryItemStatus,
    /// 仅失败项携带原因；已移入废纸篓的项目为 null。
    pub message: Option<String>,
}

/// 一次已执行清理的本地记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupHistoryEntry {
    /// 对应的清理计划 id，全局唯一。
    pub id: String,
    pub finished_at: String,
    pub moved_count: u64,
    pub failed_count: u64,
    pub total_moved_bytes: u64,
    pub items: Vec<CleanupHistoryItem>,
}

impl CleanupHistoryEntry {
    /// 由已执行的清理计划与结果生成历史记录；不保存任何绝对路径。
    pub fn from_result(plan: &CleanupPlan, result: &CleanupResult, finished_at: String) -> Self {
        let mut items = Vec::with_capacity(result.moved.len() + result.failed.len());
        for moved in &result.moved {
            items.push(CleanupHistoryItem {
                name: moved.name.clone(),
                bytes: moved.allocated_bytes,
                status: CleanupHistoryItemStatus::Moved,
                message: None,
            });
        }
        for failed in &result.failed {
            let bytes = plan
                .items
                .iter()
                .find(|item| item.rule_id == failed.rule_id && item.path == failed.path)
                .map(|item| item.expected_allocated_bytes)
                .unwrap_or(0);
            items.push(CleanupHistoryItem {
                name: failed.name.clone(),
                bytes,
                status: CleanupHistoryItemStatus::Failed,
                message: Some(failed.message.clone()),
            });
        }
        Self {
            id: result.plan_id.clone(),
            finished_at,
            moved_count: result.moved.len() as u64,
            failed_count: result.failed.len() as u64,
            total_moved_bytes: result.total_moved_bytes,
            items,
        }
    }
}

/// 本地清理记录：以 JSON Lines 追加保存在应用配置目录，位于扫描范围之外。
#[derive(Debug, Clone)]
pub struct CleanupHistoryStore {
    path: Option<PathBuf>,
    lock: Arc<Mutex<()>>,
}

impl Default for CleanupHistoryStore {
    fn default() -> Self {
        Self {
            path: app_config_dir(APP_IDENTIFIER).map(|directory| directory.join(HISTORY_FILE_NAME)),
            lock: Arc::new(Mutex::new(())),
        }
    }
}

impl CleanupHistoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// 测试或受控场景下指定记录文件路径。
    pub fn with_path(path: PathBuf) -> Self {
        Self {
            path: Some(path),
            lock: Arc::new(Mutex::new(())),
        }
    }

    /// 记录一次已执行的清理；调用方决定写记录失败时如何提示，不会影响已完成的移入操作。
    pub fn record(&self, plan: &CleanupPlan, result: &CleanupResult) -> Result<(), AppError> {
        let entry = CleanupHistoryEntry::from_result(plan, result, Utc::now().to_rfc3339());
        self.append(&entry)
    }

    /// 追加一条记录，只追加不修改已有内容。
    pub fn append(&self, entry: &CleanupHistoryEntry) -> Result<(), AppError> {
        let Some(path) = self.path.as_ref() else {
            return Err(AppError::history_unavailable(
                "cleanup history directory is unavailable",
            ));
        };
        let _guard = self
            .lock
            .lock()
            .map_err(|_| AppError::history_unavailable("cleanup history lock was poisoned"))?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                AppError::history_unavailable(format!(
                    "failed to create history directory: {error}"
                ))
            })?;
        }
        let line = serde_json::to_string(entry).map_err(|error| {
            AppError::history_unavailable(format!("failed to serialize history entry: {error}"))
        })?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|error| {
                AppError::history_unavailable(format!("failed to open history file: {error}"))
            })?;
        writeln!(file, "{line}").map_err(|error| {
            AppError::history_unavailable(format!("failed to append history entry: {error}"))
        })?;
        file.flush().map_err(|error| {
            AppError::history_unavailable(format!("failed to flush history file: {error}"))
        })?;
        Ok(())
    }

    /// 读取全部记录，按完成时间倒序返回；文件不存在视为暂无记录，损坏的行会被跳过。
    pub fn list(&self) -> Result<Vec<CleanupHistoryEntry>, AppError> {
        let Some(path) = self.path.as_ref() else {
            return Ok(Vec::new());
        };
        let _guard = self
            .lock
            .lock()
            .map_err(|_| AppError::history_unavailable("cleanup history lock was poisoned"))?;
        let contents = match fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(AppError::history_unavailable(format!(
                    "failed to read history file: {error}"
                )));
            }
        };
        let mut entries: Vec<CleanupHistoryEntry> = contents
            .lines()
            .filter(|line| !line.trim().is_empty())
            .filter_map(|line| serde_json::from_str::<CleanupHistoryEntry>(line).ok())
            .collect();
        entries.reverse();
        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_disk_cleanup::{CleanupFailure, CleanupPlanItem, CleanupResultItem};
    use agent_disk_rules::{DeleteMode, RiskLevel};

    fn sample_plan() -> CleanupPlan {
        CleanupPlan {
            plan_id: "plan-1".to_string(),
            scan_id: "scan-1".to_string(),
            created_at: "2026-01-01T00:00:00Z".to_string(),
            items: vec![
                CleanupPlanItem {
                    target_id: "cache".to_string(),
                    rule_id: "cache".to_string(),
                    name: "Cache".to_string(),
                    path: "/data/cache".to_string(),
                    risk: RiskLevel::Safe,
                    delete_mode: DeleteMode::Trash,
                    expected_allocated_bytes: 4096,
                    expected_file_count: 1,
                },
                CleanupPlanItem {
                    target_id: "other".to_string(),
                    rule_id: "other".to_string(),
                    name: "Other".to_string(),
                    path: "/data/other".to_string(),
                    risk: RiskLevel::Review,
                    delete_mode: DeleteMode::Trash,
                    expected_allocated_bytes: 8192,
                    expected_file_count: 2,
                },
            ],
            total_allocated_bytes: 12288,
        }
    }

    fn sample_entry(id: &str, finished_at: &str) -> CleanupHistoryEntry {
        CleanupHistoryEntry {
            id: id.to_string(),
            finished_at: finished_at.to_string(),
            moved_count: 1,
            failed_count: 0,
            total_moved_bytes: 4096,
            items: vec![CleanupHistoryItem {
                name: "Cache".to_string(),
                bytes: 4096,
                status: CleanupHistoryItemStatus::Moved,
                message: None,
            }],
        }
    }

    #[test]
    fn builds_entry_from_plan_and_result_without_paths() {
        let plan = sample_plan();
        let result = CleanupResult {
            plan_id: "plan-1".to_string(),
            moved: vec![CleanupResultItem {
                rule_id: "cache".to_string(),
                name: "Cache".to_string(),
                path: "/data/cache".to_string(),
                trashed_path: "/trash/cache".to_string(),
                allocated_bytes: 4096,
            }],
            failed: vec![CleanupFailure {
                rule_id: "other".to_string(),
                name: "Other".to_string(),
                path: "/data/other".to_string(),
                message: "denied".to_string(),
            }],
            total_moved_bytes: 4096,
        };

        let entry = CleanupHistoryEntry::from_result(&plan, &result, "now".to_string());

        assert_eq!(entry.id, "plan-1");
        assert_eq!(entry.finished_at, "now");
        assert_eq!(entry.moved_count, 1);
        assert_eq!(entry.failed_count, 1);
        assert_eq!(entry.total_moved_bytes, 4096);
        assert_eq!(entry.items.len(), 2);
        assert_eq!(entry.items[0].status, CleanupHistoryItemStatus::Moved);
        assert_eq!(entry.items[0].message, None);
        assert_eq!(entry.items[1].status, CleanupHistoryItemStatus::Failed);
        assert_eq!(entry.items[1].bytes, 8192);
        assert_eq!(entry.items[1].message.as_deref(), Some("denied"));

        let serialized = serde_json::to_string(&entry).unwrap();
        assert!(!serialized.contains("/data/"));
        assert!(!serialized.contains("/trash/"));
    }

    #[test]
    fn appends_and_lists_entries_newest_first() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("nested/cleanup-history.jsonl");
        let store = CleanupHistoryStore::with_path(path.clone());

        assert!(store.list().unwrap().is_empty());
        store
            .append(&sample_entry("plan-1", "2026-12-23T06:00:00Z"))
            .unwrap();
        store
            .append(&sample_entry("plan-2", "2026-12-23T07:00:00Z"))
            .unwrap();

        let entries = store.list().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, "plan-2");
        assert_eq!(entries[1].id, "plan-1");
        assert!(path.is_file());
    }

    #[test]
    fn record_uses_plan_id_and_current_timestamp() {
        let temp = tempfile::tempdir().unwrap();
        let store = CleanupHistoryStore::with_path(temp.path().join("history.jsonl"));
        let plan = sample_plan();
        let result = CleanupResult {
            plan_id: "plan-1".to_string(),
            moved: vec![CleanupResultItem {
                rule_id: "cache".to_string(),
                name: "Cache".to_string(),
                path: "/data/cache".to_string(),
                trashed_path: "/trash/cache".to_string(),
                allocated_bytes: 4096,
            }],
            failed: Vec::new(),
            total_moved_bytes: 4096,
        };

        store.record(&plan, &result).unwrap();

        let entries = store.list().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "plan-1");
        assert!(!entries[0].finished_at.is_empty());
        assert_eq!(entries[0].moved_count, 1);
        assert_eq!(entries[0].failed_count, 0);
    }

    #[test]
    fn skips_malformed_lines_and_keeps_valid_entries() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("history.jsonl");
        let valid = serde_json::to_string(&sample_entry("plan-1", "t1")).unwrap();
        fs::write(&path, format!("{valid}\nnot-json\n\n")).unwrap();
        let store = CleanupHistoryStore::with_path(path);

        let entries = store.list().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "plan-1");
    }
}
