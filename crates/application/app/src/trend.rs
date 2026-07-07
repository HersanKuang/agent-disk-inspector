use crate::error::AppError;
use agent_disk_core::ScanReport;
use agent_disk_platform::app_config_dir;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
};

/// 与 apps/desktop/src-tauri/tauri.conf.json 的 identifier 保持一致。
const APP_IDENTIFIER: &str = "com.hersan.agentdiskinspector";
const TREND_FILE_NAME: &str = "scan-trends.jsonl";
/// 趋势列表最多返回最近若干条摘要，避免记录文件无限增长时影响读取与展示。
const MAX_TREND_ENTRIES: usize = 100;

/// 单个应用在一次扫描中的占用摘要；只保存应用 id 与字节数，不保存路径或文件名。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanTrendApp {
    pub app_id: String,
    pub bytes: u64,
}

/// 一次已完成扫描的本地趋势摘要。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanTrendEntry {
    /// 对应的扫描会话 id。
    pub id: String,
    pub finished_at: String,
    /// 可清理项与建议保留项的实际占用之和。
    pub total_bytes: u64,
    pub cleanable_bytes: u64,
    pub retained_bytes: u64,
    pub apps: Vec<ScanTrendApp>,
}

impl ScanTrendEntry {
    /// 由扫描报告生成趋势摘要；只汇总应用 id 与字节数，不保留任何路径信息。
    pub fn from_report(report: &ScanReport) -> Self {
        let mut app_bytes: BTreeMap<String, u64> = BTreeMap::new();
        let mut cleanable_bytes = 0u64;

        for group in &report.groups {
            let bytes = group.tree.allocated_bytes;
            cleanable_bytes = cleanable_bytes.saturating_add(bytes);
            let entry = app_bytes.entry(group.app_id.clone()).or_insert(0);
            *entry = entry.saturating_add(bytes);
        }

        let mut retained_bytes = 0u64;
        for item in &report.retained {
            retained_bytes = retained_bytes.saturating_add(item.allocated_bytes);
            let entry = app_bytes.entry(item.app_id.clone()).or_insert(0);
            *entry = entry.saturating_add(item.allocated_bytes);
        }

        let mut apps: Vec<ScanTrendApp> = app_bytes
            .into_iter()
            .map(|(app_id, bytes)| ScanTrendApp { app_id, bytes })
            .collect();
        apps.sort_by(|left, right| {
            right
                .bytes
                .cmp(&left.bytes)
                .then_with(|| left.app_id.cmp(&right.app_id))
        });

        Self {
            id: report.scan_id.clone(),
            finished_at: report.finished_at.clone(),
            total_bytes: cleanable_bytes.saturating_add(retained_bytes),
            cleanable_bytes,
            retained_bytes,
            apps,
        }
    }
}

/// 本地扫描趋势：以 JSON Lines 追加保存在应用配置目录，位于扫描范围之外。
#[derive(Debug, Clone)]
pub struct ScanTrendStore {
    path: Option<PathBuf>,
    lock: Arc<Mutex<()>>,
}

impl Default for ScanTrendStore {
    fn default() -> Self {
        Self {
            path: app_config_dir(APP_IDENTIFIER).map(|directory| directory.join(TREND_FILE_NAME)),
            lock: Arc::new(Mutex::new(())),
        }
    }
}

impl ScanTrendStore {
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

    /// 记录一次已完成的扫描；已取消的部分结果不写入趋势，返回 false。
    pub fn record_report(&self, report: &ScanReport) -> Result<bool, AppError> {
        if report.cancelled {
            return Ok(false);
        }
        let entry = ScanTrendEntry::from_report(report);
        self.append(&entry)?;
        Ok(true)
    }

    /// 追加一条趋势摘要，只追加不修改已有内容。
    pub fn append(&self, entry: &ScanTrendEntry) -> Result<(), AppError> {
        let Some(path) = self.path.as_ref() else {
            return Err(AppError::trend_unavailable(
                "scan trend directory is unavailable",
            ));
        };
        let _guard = self
            .lock
            .lock()
            .map_err(|_| AppError::trend_unavailable("scan trend lock was poisoned"))?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                AppError::trend_unavailable(format!(
                    "failed to create scan trend directory: {error}"
                ))
            })?;
        }
        let line = serde_json::to_string(entry).map_err(|error| {
            AppError::trend_unavailable(format!("failed to serialize scan trend entry: {error}"))
        })?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|error| {
                AppError::trend_unavailable(format!("failed to open scan trend file: {error}"))
            })?;
        writeln!(file, "{line}").map_err(|error| {
            AppError::trend_unavailable(format!("failed to append scan trend entry: {error}"))
        })?;
        file.flush().map_err(|error| {
            AppError::trend_unavailable(format!("failed to flush scan trend file: {error}"))
        })?;
        Ok(())
    }

    /// 按时间顺序（旧到新）读取最近最多 100 条趋势摘要；文件不存在视为暂无记录，损坏行会被跳过。
    pub fn list(&self) -> Result<Vec<ScanTrendEntry>, AppError> {
        let Some(path) = self.path.as_ref() else {
            return Ok(Vec::new());
        };
        let _guard = self
            .lock
            .lock()
            .map_err(|_| AppError::trend_unavailable("scan trend lock was poisoned"))?;
        let contents = match fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(AppError::trend_unavailable(format!(
                    "failed to read scan trend file: {error}"
                )));
            }
        };
        let entries: Vec<ScanTrendEntry> = contents
            .lines()
            .filter(|line| !line.trim().is_empty())
            .filter_map(|line| serde_json::from_str::<ScanTrendEntry>(line).ok())
            .collect();
        if entries.len() <= MAX_TREND_ENTRIES {
            return Ok(entries);
        }
        Ok(entries[entries.len() - MAX_TREND_ENTRIES..].to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_disk_core::{RetainedItem, RetainedKind, ScanGroup, ScanTreeNode, ScanTreeNodeKind};
    use agent_disk_rules::{DeleteMode, RiskLevel};

    fn tree(id: &str, allocated_bytes: u64) -> ScanTreeNode {
        ScanTreeNode {
            id: id.to_string(),
            name: id.to_string(),
            path: format!("/data/{id}"),
            kind: ScanTreeNodeKind::Directory,
            allocated_bytes,
            logical_bytes: allocated_bytes,
            file_count: 1,
            children: Vec::new(),
        }
    }

    fn group(id: &str, app_id: &str, allocated_bytes: u64) -> ScanGroup {
        ScanGroup {
            id: id.to_string(),
            rule_id: id.to_string(),
            app_id: app_id.to_string(),
            name: id.to_string(),
            category: "Demo".to_string(),
            path: format!("/data/{id}"),
            logical_bytes: allocated_bytes,
            allocated_bytes,
            file_count: 1,
            directory_count: 1,
            symlink_count: 0,
            risk: RiskLevel::Safe,
            default_selected: true,
            delete_mode: DeleteMode::Trash,
            modified_at: None,
            tree: tree(id, allocated_bytes),
        }
    }

    fn retained(id: &str, app_id: &str, allocated_bytes: u64) -> RetainedItem {
        RetainedItem {
            id: id.to_string(),
            app_id: app_id.to_string(),
            category: "Demo".to_string(),
            root_path: "/data/root".to_string(),
            name: id.to_string(),
            path: format!("/data/root/{id}"),
            purpose: "会话数据".to_string(),
            kind: RetainedKind::Directory,
            allocated_bytes,
            file_count: 1,
        }
    }

    fn report(scan_id: &str, finished_at: &str, cancelled: bool) -> ScanReport {
        ScanReport {
            scan_id: scan_id.to_string(),
            started_at: "2026-01-01T00:00:00Z".to_string(),
            finished_at: finished_at.to_string(),
            duration_ms: 1000,
            retained_finished_at: finished_at.to_string(),
            retained_duration_ms: 250,
            cancelled,
            total_logical_bytes: 0,
            total_allocated_bytes: 12288,
            total_files: 0,
            total_directories: 0,
            rule_count: 2,
            matched_group_count: 2,
            groups: vec![
                group("cache-a", "codex", 4096),
                group("cache-b", "doubao", 8192),
            ],
            issues: Vec::new(),
            targets: Vec::new(),
            retained: vec![retained("sessions", "codex", 2048)],
            issues_suppressed: 0,
        }
    }

    fn entry(id: &str, finished_at: &str) -> ScanTrendEntry {
        ScanTrendEntry {
            id: id.to_string(),
            finished_at: finished_at.to_string(),
            total_bytes: 6144,
            cleanable_bytes: 4096,
            retained_bytes: 2048,
            apps: vec![ScanTrendApp {
                app_id: "codex".to_string(),
                bytes: 6144,
            }],
        }
    }

    #[test]
    fn builds_entry_from_report_without_paths() {
        let entry = ScanTrendEntry::from_report(&report("scan-1", "t1", false));

        assert_eq!(entry.id, "scan-1");
        assert_eq!(entry.finished_at, "t1");
        assert_eq!(entry.cleanable_bytes, 12288);
        assert_eq!(entry.retained_bytes, 2048);
        assert_eq!(entry.total_bytes, 14336);
        assert_eq!(
            entry.apps,
            vec![
                ScanTrendApp {
                    app_id: "doubao".to_string(),
                    bytes: 8192,
                },
                ScanTrendApp {
                    app_id: "codex".to_string(),
                    bytes: 6144,
                },
            ]
        );

        let serialized = serde_json::to_string(&entry).unwrap();
        assert!(!serialized.contains("/data/"));
    }

    #[test]
    fn cancelled_reports_are_not_recorded() {
        let temp = tempfile::tempdir().unwrap();
        let store = ScanTrendStore::with_path(temp.path().join("trends.jsonl"));

        let recorded = store
            .record_report(&report("scan-cancelled", "t1", true))
            .unwrap();

        assert!(!recorded);
        assert!(store.list().unwrap().is_empty());
    }

    #[test]
    fn records_and_lists_entries_in_chronological_order() {
        let temp = tempfile::tempdir().unwrap();
        let store = ScanTrendStore::with_path(temp.path().join("nested/scan-trends.jsonl"));

        assert!(store.list().unwrap().is_empty());
        assert!(store.record_report(&report("scan-1", "t1", false)).unwrap());
        store.append(&entry("scan-2", "t2")).unwrap();

        let entries = store.list().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, "scan-1");
        assert_eq!(entries[1].id, "scan-2");
    }

    #[test]
    fn skips_malformed_lines_and_keeps_valid_entries() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("scan-trends.jsonl");
        let valid = serde_json::to_string(&entry("scan-1", "t1")).unwrap();
        fs::write(&path, format!("{valid}\nnot-json\n\n")).unwrap();
        let store = ScanTrendStore::with_path(path);

        let entries = store.list().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "scan-1");
    }

    #[test]
    fn returns_only_latest_entries_when_limit_exceeded() {
        let temp = tempfile::tempdir().unwrap();
        let store = ScanTrendStore::with_path(temp.path().join("scan-trends.jsonl"));
        for index in 0..(MAX_TREND_ENTRIES + 3) {
            store.append(&entry(&format!("scan-{index}"), "t")).unwrap();
        }

        let entries = store.list().unwrap();
        assert_eq!(entries.len(), MAX_TREND_ENTRIES);
        assert_eq!(entries[0].id, "scan-3");
        assert_eq!(
            entries[entries.len() - 1].id,
            format!("scan-{}", MAX_TREND_ENTRIES + 2)
        );
    }
}
