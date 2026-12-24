use agent_disk_rules::{
    AppRootKind, Classification, ClassifyInput, DeleteMode, ResolvedApp, ResolvedAppRoot,
    ResolvedRule, ResolvedScope, RiskLevel, classify_entry, looks_like_chromium_container,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Component, Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

/// 单次扫描最多保留的问题条数，避免异常目录产生无界报告。
pub const MAX_ISSUES: usize = 100;
const MAGIC_HEAD_BYTES: usize = 16;
const ROOT_CACHE_DEFAULT_PURPOSE: &str = "应用缓存";
const MAX_DISCOVERY_DEPTH: usize = 12;
const MAX_DISCOVERY_ENTRIES: usize = 50_000;
const MAX_RECORDED_RETAINED_DEPTH: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Directory,
    Symlink,
    Other,
}

/// Unix 下的 `(dev, ino)`，用于硬链接去重。
pub type FileId = (u64, u64);

/// 扫描器只需要的文件元数据快照，不包含文件内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryMeta {
    pub kind: EntryKind,
    pub len: u64,
    pub allocated_bytes: u64,
    pub modified: Option<SystemTime>,
    pub nlink: u64,
    pub file_id: Option<FileId>,
}

/// 文件系统只读端口：只允许读取元数据、目录项与有限文件头，不提供任何写操作。
pub trait FsPort: Sync {
    fn symlink_metadata(&self, path: &Path) -> io::Result<EntryMeta>;
    fn read_dir(&self, path: &Path) -> io::Result<Vec<PathBuf>>;
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf>;
    /// 只读读取文件开头若干字节，用于辨识文件格式；不读取完整文件。
    fn read_prefix(&self, path: &Path, max_bytes: usize) -> io::Result<Vec<u8>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanTreeNodeKind {
    Directory,
    File,
    Symlink,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanTreeNode {
    /// 扫描报告内唯一的节点 ID；根节点使用可清理目标 id（由应用数据根与启发式分类生成）。
    pub id: String,
    pub name: String,
    pub path: String,
    pub kind: ScanTreeNodeKind,
    pub allocated_bytes: u64,
    pub logical_bytes: u64,
    pub file_count: u64,
    pub children: Vec<ScanTreeNode>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanGroup {
    pub id: String,
    pub rule_id: String,
    pub app_id: String,
    pub name: String,
    pub category: String,
    pub path: String,
    pub logical_bytes: u64,
    pub allocated_bytes: u64,
    pub file_count: u64,
    pub directory_count: u64,
    pub symlink_count: u64,
    pub risk: RiskLevel,
    pub default_selected: bool,
    pub delete_mode: DeleteMode,
    pub modified_at: Option<String>,
    pub tree: ScanTreeNode,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanIssue {
    pub rule_id: Option<String>,
    pub path: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RetainedKind {
    Directory,
    File,
    Symlink,
}

/// 建议保留项：展示用途与保留原因，并由用户显式勾选后作为清理目标。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetainedItem {
    /// 扫描报告内唯一的保留项 ID，由应用数据根 ID 与相对路径拼接而成。
    pub id: String,
    pub app_id: String,
    pub category: String,
    pub root_path: String,
    pub name: String,
    pub path: String,
    pub purpose: String,
    pub kind: RetainedKind,
    /// 只读统计的磁盘占用字节数；符号链接不跟随，记为 0。
    pub allocated_bytes: u64,
    /// 只读统计的文件数；符号链接不跟随，记为 0。
    pub file_count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetainedUsage {
    pub allocated_bytes: u64,
    pub file_count: u64,
}

/// 只读统计保留项目录或文件的大小与文件数；符号链接不跟随，硬链接去重。
pub fn measure_retained_usage(
    path: &Path,
    kind: RetainedKind,
    fs: &dyn FsPort,
    cancel: Option<&AtomicBool>,
) -> io::Result<Option<RetainedUsage>> {
    if is_cancelled(cancel) {
        return Ok(None);
    }
    let meta = fs.symlink_metadata(path)?;
    match kind {
        RetainedKind::Symlink => Ok(Some(RetainedUsage {
            allocated_bytes: 0,
            file_count: 0,
        })),
        RetainedKind::File => Ok(Some(RetainedUsage {
            allocated_bytes: meta.allocated_bytes,
            file_count: 1,
        })),
        RetainedKind::Directory => {
            if meta.kind != EntryKind::Directory {
                return Ok(Some(RetainedUsage {
                    allocated_bytes: 0,
                    file_count: 0,
                }));
            }
            let mut allocated_bytes = 0u64;
            let mut file_count = 0u64;
            let mut hardlinks = HashSet::new();
            let mut stack = vec![path.to_path_buf()];
            while let Some(directory) = stack.pop() {
                if is_cancelled(cancel) {
                    return Ok(None);
                }
                let children = match fs.read_dir(&directory) {
                    Ok(children) => children,
                    Err(error) if directory.as_path() == path => return Err(error),
                    Err(_) => continue,
                };
                for child in children {
                    if is_cancelled(cancel) {
                        return Ok(None);
                    }
                    let Ok(child_meta) = fs.symlink_metadata(&child) else {
                        continue;
                    };
                    match child_meta.kind {
                        EntryKind::Directory => stack.push(child),
                        EntryKind::File => {
                            if is_duplicate_hardlink(&child_meta, &mut hardlinks) {
                                continue;
                            }
                            file_count = file_count.saturating_add(1);
                            allocated_bytes =
                                allocated_bytes.saturating_add(child_meta.allocated_bytes);
                        }
                        EntryKind::Symlink | EntryKind::Other => {}
                    }
                }
            }
            Ok(Some(RetainedUsage {
                allocated_bytes,
                file_count,
            }))
        }
    }
}

fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

/// 根据内置应用数据根解析保留项的真实路径，并校验报告内 ID 与显示路径一致。
pub fn locate_retained_item<'a>(
    roots: &'a [ResolvedAppRoot],
    item: &RetainedItem,
) -> Option<(&'a ResolvedAppRoot, PathBuf)> {
    for root in roots {
        if item.id == root.id
            && item.root_path == root.display_path
            && item.path == root.display_path
        {
            return Some((root, root.path.clone()));
        }
        let prefix = format!("{}:", root.id);
        let Some(relative) = item.id.strip_prefix(&prefix) else {
            continue;
        };
        if item.root_path != root.display_path
            || item.path != format!("{}/{}", root.display_path, relative)
        {
            continue;
        }
        let Some(path) = resolve_relative_under_root(root, relative) else {
            continue;
        };
        return Some((root, path));
    }
    None
}

/// 解析应用数据根内显示路径对应的真实路径；不接受越出根目录或含相对跳转的路径。
pub fn resolve_display_under_root(root: &ResolvedAppRoot, display_path: &str) -> Option<PathBuf> {
    if display_path == root.display_path {
        return Some(root.path.clone());
    }
    let prefix = format!("{}/", root.display_path);
    let relative = display_path.strip_prefix(&prefix)?;
    resolve_relative_under_root(root, relative)
}

fn resolve_relative_under_root(root: &ResolvedAppRoot, relative: &str) -> Option<PathBuf> {
    if relative.is_empty() {
        return None;
    }
    let mut path = root.path.clone();
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(part) => path.push(part),
            _ => return None,
        }
    }
    if path == root.path || !path.starts_with(&root.path) {
        return None;
    }
    Some(path)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetStatus {
    Scanned,
    Missing,
    SkippedSymlink,
    SkippedOverlap,
    Cancelled,
    Error,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanTarget {
    pub rule_id: String,
    pub name: String,
    pub category: String,
    pub path: String,
    pub status: TargetStatus,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanReport {
    pub scan_id: String,
    pub started_at: String,
    pub finished_at: String,
    pub duration_ms: u64,
    /// 建议保留项只读统计的完成时间，独立于可清理目标扫描。
    pub retained_finished_at: String,
    /// 建议保留项只读统计的独立用时，不含可清理目标扫描。
    pub retained_duration_ms: u64,
    pub cancelled: bool,
    pub total_logical_bytes: u64,
    pub total_allocated_bytes: u64,
    pub total_files: u64,
    pub total_directories: u64,
    pub rule_count: usize,
    pub matched_group_count: usize,
    pub groups: Vec<ScanGroup>,
    pub issues: Vec<ScanIssue>,
    pub targets: Vec<ScanTarget>,
    pub retained: Vec<RetainedItem>,
    pub issues_suppressed: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub scan_id: String,
    pub current_rule_id: Option<String>,
    pub current_rule_name: Option<String>,
    pub completed_rules: usize,
    pub total_rules: usize,
    pub files_seen: u64,
    pub bytes_seen: u64,
}

#[derive(Debug, Clone)]
struct TreeFile {
    name: String,
    path: PathBuf,
    allocated_bytes: u64,
    logical_bytes: u64,
}

struct TreeDir {
    name: String,
    allocated_bytes: u64,
    logical_bytes: u64,
    file_count: u64,
    child_dirs: Vec<PathBuf>,
    files: Vec<TreeFile>,
    symlinks: Vec<PathBuf>,
}

impl TreeDir {
    fn new(name: String) -> Self {
        Self {
            name,
            allocated_bytes: 0,
            logical_bytes: 0,
            file_count: 0,
            child_dirs: Vec::new(),
            files: Vec::new(),
            symlinks: Vec::new(),
        }
    }
}

struct TreeBuilder {
    root: PathBuf,
    root_id: String,
    root_display: String,
    dirs: HashMap<PathBuf, TreeDir>,
}

impl TreeBuilder {
    fn new(rule: &ResolvedRule) -> Self {
        let mut dirs = HashMap::new();
        dirs.insert(rule.path.clone(), TreeDir::new(rule.name.clone()));
        Self {
            root: rule.path.clone(),
            root_id: rule.id.clone(),
            root_display: rule.display_path.clone(),
            dirs,
        }
    }

    fn register_dir(&mut self, path: &Path) {
        if !self.dirs.contains_key(path) {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            self.dirs.insert(path.to_path_buf(), TreeDir::new(name));
        }
        if path == self.root {
            return;
        }
        let Some(parent) = path.parent() else {
            return;
        };
        if let Some(parent_dir) = self.dirs.get_mut(parent)
            && !parent_dir.child_dirs.iter().any(|child| child == path)
        {
            parent_dir.child_dirs.push(path.to_path_buf());
        }
    }

    fn add_file(&mut self, path: &Path, meta: &EntryMeta) {
        if !path.starts_with(&self.root) {
            return;
        }
        if let Some(parent) = path.parent()
            && let Some(parent_dir) = self.dirs.get_mut(parent)
        {
            parent_dir.files.push(TreeFile {
                name: path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string()),
                path: path.to_path_buf(),
                allocated_bytes: meta.allocated_bytes,
                logical_bytes: meta.len,
            });
        }

        for ancestor in path.ancestors().skip(1) {
            if !ancestor.starts_with(&self.root) {
                break;
            }
            if let Some(dir) = self.dirs.get_mut(ancestor) {
                dir.allocated_bytes = dir.allocated_bytes.saturating_add(meta.allocated_bytes);
                dir.logical_bytes = dir.logical_bytes.saturating_add(meta.len);
                dir.file_count += 1;
            }
            if ancestor == self.root {
                break;
            }
        }
    }

    fn add_symlink(&mut self, path: &Path) {
        if !path.starts_with(&self.root) {
            return;
        }
        if let Some(parent) = path.parent()
            && let Some(parent_dir) = self.dirs.get_mut(parent)
        {
            parent_dir.symlinks.push(path.to_path_buf());
        }
    }

    fn finish(self) -> ScanTreeNode {
        let mut next_id = 1u64;
        self.build_node(&self.root, &mut next_id)
    }

    fn build_node(&self, path: &Path, next_id: &mut u64) -> ScanTreeNode {
        let Some(dir) = self.dirs.get(path) else {
            let id = if path == self.root {
                self.root_id.clone()
            } else {
                self.take_node_id(next_id)
            };
            return ScanTreeNode {
                id,
                name: path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string()),
                path: self.display_path(path),
                kind: ScanTreeNodeKind::Directory,
                allocated_bytes: 0,
                logical_bytes: 0,
                file_count: 0,
                children: Vec::new(),
            };
        };

        let mut children = Vec::new();
        for child_path in &dir.child_dirs {
            if self.dirs.contains_key(child_path) {
                children.push(self.build_node(child_path, next_id));
            }
        }
        for file in &dir.files {
            children.push(ScanTreeNode {
                id: self.take_node_id(next_id),
                name: file.name.clone(),
                path: self.display_path(&file.path),
                kind: ScanTreeNodeKind::File,
                allocated_bytes: file.allocated_bytes,
                logical_bytes: file.logical_bytes,
                file_count: 1,
                children: Vec::new(),
            });
        }
        for symlink_path in &dir.symlinks {
            children.push(ScanTreeNode {
                id: self.take_node_id(next_id),
                name: symlink_path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| symlink_path.display().to_string()),
                path: self.display_path(symlink_path),
                kind: ScanTreeNodeKind::Symlink,
                allocated_bytes: 0,
                logical_bytes: 0,
                file_count: 0,
                children: Vec::new(),
            });
        }
        children.sort_by(|left, right| {
            right
                .allocated_bytes
                .cmp(&left.allocated_bytes)
                .then_with(|| left.name.cmp(&right.name))
        });

        let id = if path == self.root {
            self.root_id.clone()
        } else {
            self.take_node_id(next_id)
        };
        ScanTreeNode {
            id,
            name: dir.name.clone(),
            path: self.display_path(path),
            kind: ScanTreeNodeKind::Directory,
            allocated_bytes: dir.allocated_bytes,
            logical_bytes: dir.logical_bytes,
            file_count: dir.file_count,
            children,
        }
    }

    fn take_node_id(&self, next_id: &mut u64) -> String {
        let id = format!("{}#{}", self.root_id, *next_id);
        *next_id += 1;
        id
    }

    fn display_path(&self, path: &Path) -> String {
        if path == self.root {
            return self.root_display.clone();
        }
        match path.strip_prefix(&self.root) {
            Ok(relative) => format!("{}/{}", self.root_display, relative.display()),
            Err(_) => path.display().to_string(),
        }
    }
}

#[derive(Default)]
struct IssueCollector {
    issues: Vec<ScanIssue>,
    suppressed: usize,
}

impl IssueCollector {
    fn push(&mut self, rule_id: Option<&str>, path: Option<String>, message: impl Into<String>) {
        if self.issues.len() < MAX_ISSUES {
            self.issues.push(ScanIssue {
                rule_id: rule_id.map(str::to_string),
                path,
                message: message.into(),
            });
        } else {
            self.suppressed += 1;
        }
    }
}

pub fn scan_rules<F>(
    scan_id: &str,
    rules: &[ResolvedRule],
    fs: &dyn FsPort,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> ScanReport
where
    F: FnMut(ScanProgress),
{
    let started = Instant::now();
    let started_at = Utc::now();
    let enabled_rules: Vec<&ResolvedRule> = rules.iter().filter(|rule| rule.enabled).collect();
    let total_rules = enabled_rules.len();

    let mut ordered = enabled_rules.clone();
    ordered.sort_by_key(|rule| rule.path.as_os_str().len());

    let mut accepted: Vec<&ResolvedRule> = Vec::new();
    let mut overlap_ids: HashSet<String> = HashSet::new();
    let mut issues = IssueCollector::default();
    for rule in ordered {
        if let Some(parent) = accepted
            .iter()
            .find(|parent| rule.path.starts_with(&parent.path))
        {
            overlap_ids.insert(rule.id.clone());
            issues.push(
                Some(&rule.id),
                Some(rule.display_path.clone()),
                format!(
                    "overlapping rule skipped; path is already covered by '{}'",
                    parent.id
                ),
            );
            continue;
        }
        accepted.push(rule);
    }

    let mut groups: Vec<ScanGroup> = Vec::new();
    let mut hardlinks: HashSet<FileId> = HashSet::new();
    let mut outcomes: HashMap<String, TargetStatus> = HashMap::new();
    let mut total_logical_bytes = 0u64;
    let mut total_allocated_bytes = 0u64;
    let mut total_files = 0u64;
    let mut total_directories = 0u64;
    let mut files_seen = 0u64;
    let mut bytes_seen = 0u64;
    let mut processed_rules = 0usize;
    let mut cancelled = false;

    for rule in &accepted {
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }

        on_progress(ScanProgress {
            scan_id: scan_id.to_string(),
            current_rule_id: Some(rule.id.clone()),
            current_rule_name: Some(rule.name.clone()),
            completed_rules: processed_rules,
            total_rules,
            files_seen,
            bytes_seen,
        });

        let root_meta = match fs.symlink_metadata(&rule.path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                outcomes.insert(rule.id.clone(), TargetStatus::Missing);
                processed_rules += 1;
                continue;
            }
            Err(error) => {
                outcomes.insert(rule.id.clone(), TargetStatus::Error);
                issues.push(
                    Some(&rule.id),
                    Some(rule.display_path.clone()),
                    format!("failed to inspect scan root: {error}"),
                );
                processed_rules += 1;
                continue;
            }
        };

        if root_meta.kind == EntryKind::Symlink {
            outcomes.insert(rule.id.clone(), TargetStatus::SkippedSymlink);
            issues.push(
                Some(&rule.id),
                Some(rule.display_path.clone()),
                "symlink roots are not followed or scanned",
            );
            processed_rules += 1;
            continue;
        }

        if root_meta.kind == EntryKind::Other {
            outcomes.insert(rule.id.clone(), TargetStatus::Error);
            issues.push(
                Some(&rule.id),
                Some(rule.display_path.clone()),
                "unsupported scan root entry type",
            );
            processed_rules += 1;
            continue;
        }

        let root_kind = root_meta.kind;
        let root_modified = root_meta.modified;
        let mut logical_bytes = 0u64;
        let mut allocated_bytes = 0u64;
        let mut file_count = 0u64;
        let mut directory_count = 0u64;
        let mut symlink_count = 0u64;
        let mut tree_builder = TreeBuilder::new(rule);
        let mut cancelled_rule = false;

        if root_kind == EntryKind::File {
            file_count = 1;
            files_seen += 1;
            logical_bytes = root_meta.len;
            allocated_bytes = root_meta.allocated_bytes;
            bytes_seen = bytes_seen.saturating_add(root_meta.allocated_bytes);
        } else {
            let mut pending: Vec<(PathBuf, EntryMeta)> = vec![(rule.path.clone(), root_meta)];
            while let Some((path, meta)) = pending.pop() {
                if cancel.load(Ordering::Relaxed) {
                    cancelled = true;
                    cancelled_rule = true;
                    break;
                }

                match meta.kind {
                    EntryKind::Symlink => {
                        symlink_count += 1;
                        tree_builder.add_symlink(&path);
                    }
                    EntryKind::Directory => {
                        directory_count += 1;
                        tree_builder.register_dir(&path);
                        match fs.read_dir(&path) {
                            Ok(children) => {
                                for child in children.into_iter().rev() {
                                    if cancel.load(Ordering::Relaxed) {
                                        cancelled = true;
                                        cancelled_rule = true;
                                        break;
                                    }
                                    match fs.symlink_metadata(&child) {
                                        Ok(child_meta) => pending.push((child, child_meta)),
                                        Err(error) => issues.push(
                                            Some(&rule.id),
                                            Some(child.display().to_string()),
                                            error.to_string(),
                                        ),
                                    }
                                }
                            }
                            Err(error) => issues.push(
                                Some(&rule.id),
                                Some(path.display().to_string()),
                                error.to_string(),
                            ),
                        }
                    }
                    EntryKind::File => {
                        if is_duplicate_hardlink(&meta, &mut hardlinks) {
                            continue;
                        }
                        file_count += 1;
                        files_seen += 1;
                        logical_bytes = logical_bytes.saturating_add(meta.len);
                        allocated_bytes = allocated_bytes.saturating_add(meta.allocated_bytes);
                        bytes_seen = bytes_seen.saturating_add(meta.allocated_bytes);
                        tree_builder.add_file(&path, &meta);
                    }
                    EntryKind::Other => {}
                }
            }
        }

        if file_count > 0 || directory_count > 0 {
            let tree = if root_kind == EntryKind::File {
                ScanTreeNode {
                    id: rule.id.clone(),
                    name: rule.name.clone(),
                    path: rule.display_path.clone(),
                    kind: ScanTreeNodeKind::File,
                    allocated_bytes,
                    logical_bytes,
                    file_count,
                    children: Vec::new(),
                }
            } else {
                tree_builder.finish()
            };
            let group = ScanGroup {
                id: rule.id.clone(),
                rule_id: rule.id.clone(),
                app_id: rule.app_id.clone(),
                name: rule.name.clone(),
                category: rule.category.clone(),
                path: rule.display_path.clone(),
                logical_bytes,
                allocated_bytes,
                file_count,
                directory_count,
                symlink_count,
                risk: rule.risk,
                default_selected: rule.default_selected,
                delete_mode: rule.delete_mode,
                modified_at: modified_at(root_modified),
                tree,
            };
            total_logical_bytes = total_logical_bytes.saturating_add(group.logical_bytes);
            total_allocated_bytes = total_allocated_bytes.saturating_add(group.allocated_bytes);
            total_files = total_files.saturating_add(group.file_count);
            total_directories = total_directories.saturating_add(group.directory_count);
            groups.push(group);
            outcomes.insert(rule.id.clone(), TargetStatus::Scanned);
        } else if cancelled_rule {
            outcomes.insert(rule.id.clone(), TargetStatus::Cancelled);
        } else {
            outcomes.insert(rule.id.clone(), TargetStatus::Scanned);
        }

        processed_rules += 1;
        if cancelled_rule {
            break;
        }
    }

    if cancelled {
        issues.push(None, None, "scan cancelled before all rules completed");
    }

    let targets = enabled_rules
        .iter()
        .map(|rule| {
            let status = if let Some(status) = outcomes.get(&rule.id) {
                *status
            } else if overlap_ids.contains(&rule.id) {
                TargetStatus::SkippedOverlap
            } else {
                TargetStatus::Cancelled
            };
            ScanTarget {
                rule_id: rule.id.clone(),
                name: rule.name.clone(),
                category: rule.category.clone(),
                path: rule.display_path.clone(),
                status,
            }
        })
        .collect();

    groups.sort_by(|left, right| {
        right
            .allocated_bytes
            .cmp(&left.allocated_bytes)
            .then_with(|| left.path.cmp(&right.path))
    });

    let finished_at = Utc::now();
    let duration_ms = started.elapsed().as_millis().try_into().unwrap_or(u64::MAX);

    on_progress(ScanProgress {
        scan_id: scan_id.to_string(),
        current_rule_id: None,
        current_rule_name: None,
        completed_rules: processed_rules,
        total_rules,
        files_seen,
        bytes_seen,
    });

    ScanReport {
        scan_id: scan_id.to_string(),
        started_at: started_at.to_rfc3339(),
        finished_at: finished_at.to_rfc3339(),
        duration_ms,
        retained_finished_at: finished_at.to_rfc3339(),
        retained_duration_ms: 0,
        cancelled,
        total_logical_bytes,
        total_allocated_bytes,
        total_files,
        total_directories,
        rule_count: total_rules,
        matched_group_count: groups.len(),
        groups,
        issues_suppressed: issues.suppressed,
        issues: issues.issues,
        targets,
        retained: Vec::new(),
    }
}

#[derive(Debug, Clone, Default)]
pub struct Discovery {
    pub rules: Vec<ResolvedRule>,
    pub retained: Vec<RetainedItem>,
    pub issues: Vec<ScanIssue>,
}

#[derive(Debug, Clone, Copy)]
struct DiscoveryLimits {
    max_depth: usize,
    max_entries: usize,
    max_recorded_retained_depth: usize,
}

#[derive(Debug, Clone, Copy, Default)]
struct TraversalContext {
    chromium_profile: bool,
    unknown_depth_under_chromium: usize,
}

const DEFAULT_DISCOVERY_LIMITS: DiscoveryLimits = DiscoveryLimits {
    max_depth: MAX_DISCOVERY_DEPTH,
    max_entries: MAX_DISCOVERY_ENTRIES,
    max_recorded_retained_depth: MAX_RECORDED_RETAINED_DEPTH,
};

struct DiscoveryBudget {
    remaining: usize,
    exhausted: bool,
}

impl DiscoveryBudget {
    fn new(limit: usize) -> Self {
        Self {
            remaining: limit,
            exhausted: false,
        }
    }

    fn consume(&mut self) -> bool {
        if self.remaining == 0 {
            self.exhausted = true;
            return false;
        }
        self.remaining -= 1;
        true
    }
}

/// 按内置应用数据根与启发式分类，在当前文件系统上递归发现可清理目标与保留项。
///
/// 不跟随符号链接，不进入高置信度的保留目录内部（如会话、项目、插件、运行时依赖），
/// 但会继续遍历容器目录以发现更深层的缓存、日志与临时文件。
pub fn discover_cleanable(scope: &ResolvedScope, fs: &dyn FsPort) -> Discovery {
    discover_cleanable_with_limits(scope, fs, DEFAULT_DISCOVERY_LIMITS)
}

fn discover_cleanable_with_limits(
    scope: &ResolvedScope,
    fs: &dyn FsPort,
    limits: DiscoveryLimits,
) -> Discovery {
    let mut discovery = Discovery::default();
    let mut seen_ids = HashSet::new();

    for app in scope.apps.iter().filter(|app| app.enabled) {
        for root in &app.roots {
            let mut budget = DiscoveryBudget::new(limits.max_entries);
            discover_root(
                app,
                root,
                fs,
                &mut discovery,
                &mut seen_ids,
                limits,
                &mut budget,
            );
            if budget.exhausted {
                discovery.issues.push(ScanIssue {
                    rule_id: Some(root.id.clone()),
                    path: Some(root.display_path.clone()),
                    message: format!(
                        "discovery entry budget exhausted after {} entries; deeper entries were not scanned",
                        limits.max_entries
                    ),
                });
            }
        }
    }

    discovery
}

fn discover_root(
    app: &ResolvedApp,
    root: &ResolvedAppRoot,
    fs: &dyn FsPort,
    discovery: &mut Discovery,
    seen_ids: &mut HashSet<String>,
    limits: DiscoveryLimits,
    budget: &mut DiscoveryBudget,
) {
    let meta = match fs.symlink_metadata(&root.path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return,
        Err(error) => {
            discovery.issues.push(ScanIssue {
                rule_id: Some(root.id.clone()),
                path: Some(root.display_path.clone()),
                message: format!("failed to inspect scan root: {error}"),
            });
            return;
        }
    };

    if meta.kind == EntryKind::Symlink {
        discovery.issues.push(ScanIssue {
            rule_id: Some(root.id.clone()),
            path: Some(root.display_path.clone()),
            message: "symlink roots are not followed or scanned".to_string(),
        });
        return;
    }
    if meta.kind != EntryKind::Directory {
        discovery.issues.push(ScanIssue {
            rule_id: Some(root.id.clone()),
            path: Some(root.display_path.clone()),
            message: "unsupported scan root entry type".to_string(),
        });
        return;
    }

    match root.kind {
        AppRootKind::Cache => {
            // 部分缓存根下混有 Chromium/User 配置容器，整根默认勾选会连带删除配置与凭据；
            // 检测到这类容器时降级为递归分类，只把内部缓存/日志作为可清理目标。
            if let Ok(children) = fs.read_dir(&root.path)
                && cache_root_needs_recursive_classification(&children)
            {
                inspect_root_children(
                    app,
                    root,
                    fs,
                    discovery,
                    seen_ids,
                    sorted_children(children),
                    limits,
                    budget,
                );
                return;
            }
            let purpose = root
                .purpose
                .as_deref()
                .unwrap_or(ROOT_CACHE_DEFAULT_PURPOSE);
            push_discovered_rule(
                discovery,
                seen_ids,
                app,
                &root.path,
                &root.display_path,
                root.id.clone(),
                format!("{} {}", app.name, purpose),
                RiskLevel::Safe,
                true,
                DeleteMode::Trash,
            );
        }
        AppRootKind::CliData => {
            push_retained(
                discovery,
                app,
                root,
                &basename(&root.path),
                "",
                "命令行数据目录".to_string(),
                RetainedKind::Directory,
            );
        }
        AppRootKind::CliResidue => {
            push_discovered_rule(
                discovery,
                seen_ids,
                app,
                &root.path,
                &root.display_path,
                root.id.clone(),
                format!("{} 残留数据（未检测到应用）", app.name),
                RiskLevel::Review,
                false,
                DeleteMode::Trash,
            );
        }
        AppRootKind::Data => {
            let children = match fs.read_dir(&root.path) {
                Ok(children) => sorted_children(children),
                Err(error) => {
                    discovery.issues.push(ScanIssue {
                        rule_id: Some(root.id.clone()),
                        path: Some(root.display_path.clone()),
                        message: error.to_string(),
                    });
                    return;
                }
            };
            inspect_root_children(app, root, fs, discovery, seen_ids, children, limits, budget);
        }
    }
}

fn cache_root_needs_recursive_classification(children: &[PathBuf]) -> bool {
    let names = child_names(children);
    if names.iter().any(|name| {
        let compact: String = name
            .chars()
            .filter(|character| character.is_ascii_alphanumeric())
            .map(|character| character.to_ascii_lowercase())
            .collect();
        matches!(
            compact.as_str(),
            "default" | "user" | "partitions" | "profiles"
        ) || compact.starts_with("profile")
    }) {
        return true;
    }
    looks_like_chromium_container(&names)
}

#[allow(clippy::too_many_arguments)]
fn inspect_root_children(
    app: &ResolvedApp,
    root: &ResolvedAppRoot,
    fs: &dyn FsPort,
    discovery: &mut Discovery,
    seen_ids: &mut HashSet<String>,
    children: Vec<PathBuf>,
    limits: DiscoveryLimits,
    budget: &mut DiscoveryBudget,
) {
    let root_name = basename(&root.path);
    let root_context = TraversalContext {
        chromium_profile: looks_like_chromium_container(&child_names(&children)),
        unknown_depth_under_chromium: 0,
    };
    for child in children {
        inspect_entry(
            app,
            root,
            fs,
            discovery,
            seen_ids,
            &child,
            "",
            &root_name,
            1,
            true,
            root_context,
            limits,
            budget,
        );
        if budget.exhausted {
            break;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn inspect_entry(
    app: &ResolvedApp,
    root: &ResolvedAppRoot,
    fs: &dyn FsPort,
    discovery: &mut Discovery,
    seen_ids: &mut HashSet<String>,
    path: &Path,
    parent_relative: &str,
    parent_name: &str,
    depth: usize,
    record_retained: bool,
    context: TraversalContext,
    limits: DiscoveryLimits,
    budget: &mut DiscoveryBudget,
) {
    if !budget.consume() {
        return;
    }
    let Some(name) = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
    else {
        return;
    };
    let relative = if parent_relative.is_empty() {
        name.clone()
    } else {
        format!("{parent_relative}/{name}")
    };
    let display_path = format!("{}/{}", root.display_path, relative);

    let meta = match fs.symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return,
        Err(error) => {
            discovery.issues.push(ScanIssue {
                rule_id: Some(root.id.clone()),
                path: Some(display_path),
                message: error.to_string(),
            });
            return;
        }
    };

    if meta.kind == EntryKind::Symlink {
        push_retained(
            discovery,
            app,
            root,
            &name,
            &relative,
            "符号链接（不跟随）".to_string(),
            RetainedKind::Symlink,
        );
        return;
    }
    if meta.kind != EntryKind::Directory && meta.kind != EntryKind::File {
        return;
    }

    let is_file = meta.kind == EntryKind::File;
    let magic = if is_file {
        fs.read_prefix(path, MAGIC_HEAD_BYTES).ok()
    } else {
        None
    };

    match classify_entry(&ClassifyInput {
        name: &name,
        is_file,
        magic: magic.as_deref(),
        inside_chromium_profile: context.chromium_profile,
    }) {
        Classification::Cleanable(matched) => {
            let group_id = format!("{}:{}", root.id, relative);
            let qualify_parent = parent_relative.contains('/') || parent_name == "Default";
            let group_name = if qualify_parent {
                format!("{} {}（{}）", app.name, matched.purpose, parent_name)
            } else {
                format!("{} {}", app.name, matched.purpose)
            };
            push_discovered_rule(
                discovery,
                seen_ids,
                app,
                path,
                &display_path,
                group_id,
                group_name,
                matched.risk,
                matched.default_selected,
                DeleteMode::Trash,
            );
        }
        Classification::Retained(mut matched) => {
            let allowed_traverse = !is_file
                && matched.traverse
                && depth < limits.max_depth
                && !(matched.category == "unknown"
                    && context.chromium_profile
                    && context.unknown_depth_under_chromium > 0);
            let mut children = Vec::new();
            if allowed_traverse {
                match fs.read_dir(path) {
                    Ok(read_children) => children = sorted_children(read_children),
                    Err(error) => {
                        discovery.issues.push(ScanIssue {
                            rule_id: Some(root.id.clone()),
                            path: Some(display_path),
                            message: error.to_string(),
                        });
                        return;
                    }
                }
                if matches!(matched.category, "unknown" | "user-storage" | "container")
                    && looks_like_chromium_container(&child_names(&children))
                {
                    matched.category = "container";
                    matched.purpose = "Chromium 配置与缓存容器".to_string();
                }
            }

            let should_record = record_retained
                || name.starts_with('.')
                || (matched.significant
                    && depth <= limits.max_recorded_retained_depth
                    && !(matches!(matched.category, "container" | "user-storage") && depth > 1));
            if should_record {
                let kind = if is_file {
                    RetainedKind::File
                } else {
                    RetainedKind::Directory
                };
                push_retained(
                    discovery,
                    app,
                    root,
                    &name,
                    &relative,
                    matched.purpose.clone(),
                    kind,
                );
            }

            if allowed_traverse {
                let child_context = if matched.purpose == "Chromium 配置与缓存容器" {
                    TraversalContext {
                        chromium_profile: true,
                        unknown_depth_under_chromium: 0,
                    }
                } else if matched.category == "unknown" && context.chromium_profile {
                    TraversalContext {
                        chromium_profile: true,
                        unknown_depth_under_chromium: context.unknown_depth_under_chromium + 1,
                    }
                } else if matched.category == "container" && context.chromium_profile {
                    TraversalContext {
                        chromium_profile: true,
                        unknown_depth_under_chromium: 0,
                    }
                } else {
                    TraversalContext::default()
                };
                for child in children {
                    inspect_entry(
                        app,
                        root,
                        fs,
                        discovery,
                        seen_ids,
                        &child,
                        &relative,
                        &name,
                        depth + 1,
                        false,
                        child_context,
                        limits,
                        budget,
                    );
                    if budget.exhausted {
                        break;
                    }
                }
            }
        }
    }
}

fn child_names(children: &[PathBuf]) -> Vec<String> {
    children
        .iter()
        .filter_map(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn push_discovered_rule(
    discovery: &mut Discovery,
    seen_ids: &mut HashSet<String>,
    app: &ResolvedApp,
    path: &Path,
    display_path: &str,
    id: String,
    name: String,
    risk: RiskLevel,
    default_selected: bool,
    delete_mode: DeleteMode,
) {
    if !seen_ids.insert(id.clone()) {
        return;
    }
    discovery.rules.push(ResolvedRule {
        id,
        app_id: app.id.clone(),
        name,
        category: app.category.clone(),
        path: path.to_path_buf(),
        display_path: display_path.to_string(),
        risk,
        enabled: true,
        default_selected,
        delete_mode,
    });
}

fn push_retained(
    discovery: &mut Discovery,
    app: &ResolvedApp,
    root: &ResolvedAppRoot,
    name: &str,
    relative: &str,
    purpose: String,
    kind: RetainedKind,
) {
    let (id, path) = if relative.is_empty() {
        (root.id.clone(), root.display_path.clone())
    } else {
        (
            format!("{}:{}", root.id, relative),
            format!("{}/{}", root.display_path, relative),
        )
    };
    discovery.retained.push(RetainedItem {
        id,
        app_id: app.id.clone(),
        category: app.category.clone(),
        root_path: root.display_path.clone(),
        name: name.to_string(),
        path,
        purpose,
        kind,
        allocated_bytes: 0,
        file_count: 0,
    });
}

fn sorted_children(mut children: Vec<PathBuf>) -> Vec<PathBuf> {
    children.sort_by(|left, right| left.file_name().cmp(&right.file_name()));
    children
}

fn basename(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

enum RetainedOutcome {
    Measured(RetainedUsage),
    Issue(ScanIssue),
}

fn emit_progress<F>(callback: &Mutex<F>, progress: ScanProgress)
where
    F: FnMut(ScanProgress),
{
    let mut callback = match callback.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    callback(progress);
}

fn push_scan_issue(report: &mut ScanReport, issue: ScanIssue) {
    if report.issues.len() < MAX_ISSUES {
        report.issues.push(issue);
    } else {
        report.issues_suppressed += 1;
    }
}

/// 按内置扫描范围执行一次完整扫描。
///
/// 先发现可清理目标与保留项，再并行执行可清理目录统计与建议保留项大小统计；
/// 建议保留项使用有限数量的工作线程分片统计，两阶段都只读访问文件系统。
pub fn scan_scope<F>(
    scan_id: &str,
    scope: &ResolvedScope,
    fs: &dyn FsPort,
    cancel: &AtomicBool,
    on_progress: F,
) -> ScanReport
where
    F: FnMut(ScanProgress) + Send,
{
    let Discovery {
        rules,
        mut retained,
        issues: discovery_issues,
    } = discover_cleanable(scope, fs);
    let roots: Vec<ResolvedAppRoot> = scope
        .apps
        .iter()
        .filter(|app| app.enabled)
        .flat_map(|app| app.roots.iter().cloned())
        .collect();
    let pending_indices: Vec<usize> = retained
        .iter()
        .enumerate()
        .filter(|(_, item)| item.kind != RetainedKind::Symlink)
        .map(|(index, _)| index)
        .collect();
    let pending_total = pending_indices.len();
    let outcomes: Vec<Mutex<Option<RetainedOutcome>>> =
        retained.iter().map(|_| Mutex::new(None)).collect();

    let progress_lock = Mutex::new(on_progress);
    let progress_base: Mutex<Option<ScanProgress>> = Mutex::new(None);
    let retained_progress_started = AtomicBool::new(false);
    let completed = AtomicUsize::new(0);
    let last_progress_emit = Mutex::new(Instant::now());
    let next_index = AtomicUsize::new(0);
    let measurement_cancelled = AtomicBool::new(false);
    let retained_end: Mutex<Option<Instant>> = Mutex::new(None);

    let emit_retained_progress = |completed_count: usize, force: bool| {
        if !force {
            if !retained_progress_started.load(Ordering::Relaxed) {
                return;
            }
            let now = Instant::now();
            let mut last = match last_progress_emit.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            if now.saturating_duration_since(*last) < Duration::from_millis(120) {
                return;
            }
            *last = now;
        }
        let base = match progress_base.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        };
        let base = base.unwrap_or_else(|| ScanProgress {
            scan_id: scan_id.to_string(),
            current_rule_id: None,
            current_rule_name: None,
            completed_rules: 0,
            total_rules: 0,
            files_seen: 0,
            bytes_seen: 0,
        });
        emit_progress(
            &progress_lock,
            ScanProgress {
                scan_id: scan_id.to_string(),
                current_rule_id: None,
                current_rule_name: Some(format!("建议保留项（{completed_count}/{pending_total}）")),
                completed_rules: base.completed_rules,
                total_rules: base.total_rules,
                files_seen: base.files_seen,
                bytes_seen: base.bytes_seen,
            },
        );
    };

    // 保留项统计主要是元数据遍历，按有限并发跑在独立目录上；与可清理目录扫描同时进行，
    // 整体耗时从两者串行相加变为近似取较大者。
    let worker_count = if pending_total == 0 {
        0
    } else {
        thread::available_parallelism()
            .map(|count| count.get().min(4))
            .unwrap_or(2)
            .min(pending_total)
    };
    let retained_started = Instant::now();
    let mut report = thread::scope(|scope| {
        let mut workers = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let handle = scope.spawn(|| {
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        measurement_cancelled.store(true, Ordering::Relaxed);
                        break;
                    }
                    let position = next_index.fetch_add(1, Ordering::Relaxed);
                    let Some(&item_index) = pending_indices.get(position) else {
                        break;
                    };
                    let item = &retained[item_index];
                    let outcome = match locate_retained_item(&roots, item) {
                        Some((_, actual_path)) => {
                            match measure_retained_usage(&actual_path, item.kind, fs, Some(cancel))
                            {
                                Ok(Some(usage)) => Some(RetainedOutcome::Measured(usage)),
                                Ok(None) => {
                                    measurement_cancelled.store(true, Ordering::Relaxed);
                                    break;
                                }
                                Err(error) => Some(RetainedOutcome::Issue(ScanIssue {
                                    rule_id: None,
                                    path: Some(item.path.clone()),
                                    message: format!("failed to measure retained item: {error}"),
                                })),
                            }
                        }
                        None => None,
                    };
                    if let Some(outcome) = outcome
                        && let Ok(mut slot) = outcomes[item_index].lock()
                    {
                        *slot = Some(outcome);
                    }
                    let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                    emit_retained_progress(done, false);
                }
                let finished = Instant::now();
                let mut end = match retained_end.lock() {
                    Ok(guard) => guard,
                    Err(poisoned) => poisoned.into_inner(),
                };
                *end = Some(match *end {
                    Some(previous) => previous.max(finished),
                    None => finished,
                });
            });
            workers.push(handle);
        }

        let report = scan_rules(scan_id, &rules, fs, cancel, |progress| {
            if let Ok(mut base) = progress_base.lock() {
                *base = Some(progress.clone());
            }
            emit_progress(&progress_lock, progress);
        });
        if !report.cancelled && pending_total > 0 && !cancel.load(Ordering::Relaxed) {
            emit_retained_progress(0, true);
            if let Ok(mut last) = last_progress_emit.lock() {
                *last = Instant::now();
            }
            retained_progress_started.store(true, Ordering::Relaxed);
        }
        for worker in workers {
            if worker.join().is_err() {
                measurement_cancelled.store(true, Ordering::Relaxed);
            }
        }
        report
    });

    for issue in discovery_issues {
        push_scan_issue(&mut report, issue);
    }
    for (index, slot) in outcomes.into_iter().enumerate() {
        let Some(outcome) = slot.into_inner().ok().flatten() else {
            continue;
        };
        match outcome {
            RetainedOutcome::Measured(usage) => {
                if let Some(item) = retained.get_mut(index) {
                    item.allocated_bytes = usage.allocated_bytes;
                    item.file_count = usage.file_count;
                }
            }
            RetainedOutcome::Issue(issue) => push_scan_issue(&mut report, issue),
        }
    }
    report.retained = retained;
    if measurement_cancelled.load(Ordering::Relaxed) {
        report.cancelled = true;
    }
    let retained_finished = retained_end
        .lock()
        .ok()
        .and_then(|guard| *guard)
        .unwrap_or(retained_started);
    report.retained_finished_at = Utc::now().to_rfc3339();
    report.retained_duration_ms = retained_finished
        .saturating_duration_since(retained_started)
        .as_millis()
        .try_into()
        .unwrap_or(u64::MAX);
    report
}

fn modified_at(modified: Option<SystemTime>) -> Option<String> {
    modified
        .map(DateTime::<Utc>::from)
        .map(|date| date.to_rfc3339())
}

fn is_duplicate_hardlink(meta: &EntryMeta, seen: &mut HashSet<FileId>) -> bool {
    if meta.nlink <= 1 {
        return false;
    }
    let Some(file_id) = meta.file_id else {
        return false;
    };
    !seen.insert(file_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_disk_rules::ResolvedRule;

    #[derive(Default)]
    struct FakeFs {
        entries: HashMap<PathBuf, EntryMeta>,
        children: HashMap<PathBuf, Vec<PathBuf>>,
        canonical: HashMap<PathBuf, PathBuf>,
        unreadable: HashSet<PathBuf>,
        contents: HashMap<PathBuf, Vec<u8>>,
    }

    impl FakeFs {
        fn dir(&mut self, path: &str) {
            self.entries
                .insert(PathBuf::from(path), meta(EntryKind::Directory, 0, 0, None));
        }

        fn file(&mut self, path: &str, len: u64, allocated: u64) {
            self.entries.insert(
                PathBuf::from(path),
                meta(EntryKind::File, len, allocated, None),
            );
        }

        fn file_with_content(&mut self, path: &str, content: &[u8]) {
            self.file(path, content.len() as u64, 4096);
            self.contents.insert(PathBuf::from(path), content.to_vec());
        }

        fn symlink(&mut self, path: &str) {
            self.entries
                .insert(PathBuf::from(path), meta(EntryKind::Symlink, 0, 0, None));
        }

        fn hardlink(&mut self, path: &str, file_id: FileId, len: u64, allocated: u64) {
            let mut entry = meta(EntryKind::File, len, allocated, Some(file_id));
            entry.nlink = 2;
            self.entries.insert(PathBuf::from(path), entry);
        }

        fn child(&mut self, parent: &str, child: &str) {
            self.children
                .entry(PathBuf::from(parent))
                .or_default()
                .push(PathBuf::from(child));
        }

        fn unreadable(&mut self, path: &str) {
            self.unreadable.insert(PathBuf::from(path));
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
            if self.unreadable.contains(path) {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"));
            }
            Ok(self.children.get(path).cloned().unwrap_or_default())
        }

        fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
            Ok(self
                .canonical
                .get(path)
                .cloned()
                .unwrap_or_else(|| path.to_path_buf()))
        }

        fn read_prefix(&self, path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
            let bytes = self.contents.get(path).cloned().unwrap_or_default();
            Ok(bytes.into_iter().take(max_bytes).collect())
        }
    }

    fn meta(kind: EntryKind, len: u64, allocated: u64, file_id: Option<FileId>) -> EntryMeta {
        EntryMeta {
            kind,
            len,
            allocated_bytes: allocated,
            modified: None,
            nlink: 1,
            file_id,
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

    #[test]
    fn scans_files_without_following_symlinks() {
        let mut fs = FakeFs::default();
        fs.dir("/cache");
        fs.dir("/cache/nested");
        fs.file("/cache/one.bin", 1024, 4096);
        fs.file("/cache/nested/two.bin", 2048, 4096);
        fs.symlink("/cache/link.bin");
        fs.child("/cache", "/cache/one.bin");
        fs.child("/cache", "/cache/link.bin");
        fs.child("/cache", "/cache/nested");
        fs.child("/cache/nested", "/cache/nested/two.bin");

        let rules = vec![rule("cache", "/cache")];
        let mut progress = Vec::new();
        let report = scan_rules("test-scan", &rules, &fs, &AtomicBool::new(false), |item| {
            progress.push(item);
        });

        assert_eq!(report.total_files, 2);
        assert_eq!(report.total_logical_bytes, 3072);
        assert_eq!(report.total_allocated_bytes, 8192);
        assert_eq!(report.groups.len(), 1);
        assert_eq!(report.groups[0].id, "cache");
        assert_eq!(report.groups[0].directory_count, 2);
        assert_eq!(report.groups[0].symlink_count, 1);
        let link = report.groups[0]
            .tree
            .children
            .iter()
            .find(|child| child.name == "link.bin")
            .expect("symlink node listed in scan tree");
        assert_eq!(link.kind, ScanTreeNodeKind::Symlink);
        assert_eq!(link.allocated_bytes, 0);
        assert_eq!(link.file_count, 0);
        assert_eq!(report.targets.len(), 1);
        assert_eq!(report.targets[0].status, TargetStatus::Scanned);
        assert!(report.issues.is_empty());
        assert_eq!(progress.len(), 2);
        assert_eq!(progress.last().unwrap().current_rule_id, None);
    }

    #[test]
    fn deduplicates_hardlinks_and_counts_unique_files() {
        let mut fs = FakeFs::default();
        fs.dir("/cache");
        fs.hardlink("/cache/a.bin", (1, 2), 100, 4096);
        fs.hardlink("/cache/b.bin", (1, 2), 100, 4096);
        fs.child("/cache", "/cache/a.bin");
        fs.child("/cache", "/cache/b.bin");

        let rules = vec![rule("cache", "/cache")];
        let report = scan_rules("hardlink", &rules, &fs, &AtomicBool::new(false), |_| {});

        assert_eq!(report.total_files, 1);
        assert_eq!(report.groups[0].file_count, 1);
        assert_eq!(report.total_logical_bytes, 100);
        assert_eq!(report.total_allocated_bytes, 4096);
    }

    #[test]
    fn skips_overlapping_child_rules_and_reports_target_status() {
        let mut fs = FakeFs::default();
        fs.dir("/cache");
        fs.dir("/cache/child");
        fs.file("/cache/child/file.bin", 10, 4096);
        fs.child("/cache", "/cache/child");
        fs.child("/cache/child", "/cache/child/file.bin");

        let rules = vec![rule("parent", "/cache"), rule("child", "/cache/child")];
        let report = scan_rules("overlap", &rules, &fs, &AtomicBool::new(false), |_| {});

        assert_eq!(report.groups.len(), 1);
        assert_eq!(report.groups[0].rule_id, "parent");
        assert_eq!(report.targets.len(), 2);
        assert_eq!(report.targets[0].status, TargetStatus::Scanned);
        assert_eq!(report.targets[1].status, TargetStatus::SkippedOverlap);
        assert!(
            report
                .issues
                .iter()
                .any(|issue| issue.rule_id.as_deref() == Some("child"))
        );
    }

    #[test]
    fn marks_missing_and_symlink_roots_explicitly() {
        let mut fs = FakeFs::default();
        fs.symlink("/link");

        let rules = vec![rule("missing", "/missing"), rule("link", "/link")];
        let report = scan_rules("status", &rules, &fs, &AtomicBool::new(false), |_| {});

        assert!(report.groups.is_empty());
        assert_eq!(report.targets[0].status, TargetStatus::Missing);
        assert_eq!(report.targets[1].status, TargetStatus::SkippedSymlink);
        assert_eq!(report.issues.len(), 1);
        assert_eq!(report.issues[0].rule_id.as_deref(), Some("link"));
    }

    #[test]
    fn cancelled_scan_returns_partial_report() {
        let mut fs = FakeFs::default();
        fs.dir("/a");
        fs.file("/a/file.bin", 10, 4096);
        fs.child("/a", "/a/file.bin");
        fs.dir("/b");
        fs.file("/b/file.bin", 20, 4096);
        fs.child("/b", "/b/file.bin");

        let cancel = AtomicBool::new(false);
        let rules = vec![rule("a", "/a"), rule("b", "/b")];
        let report = scan_rules("cancel", &rules, &fs, &cancel, |progress| {
            if progress.current_rule_id.as_deref() == Some("b") {
                cancel.store(true, Ordering::Relaxed);
            }
        });

        assert!(report.cancelled);
        assert_eq!(report.groups.len(), 1);
        assert_eq!(report.groups[0].rule_id, "a");
        assert_eq!(report.targets[0].status, TargetStatus::Scanned);
        assert_eq!(report.targets[1].status, TargetStatus::Cancelled);
        assert!(
            report
                .issues
                .iter()
                .any(|issue| issue.message.contains("cancelled"))
        );
    }

    #[test]
    fn already_cancelled_scan_marks_all_targets_cancelled() {
        let mut fs = FakeFs::default();
        fs.dir("/cache");
        fs.file("/cache/file.bin", 10, 4096);
        fs.child("/cache", "/cache/file.bin");

        let cancel = AtomicBool::new(true);
        let report = scan_rules("cancel", &[rule("cache", "/cache")], &fs, &cancel, |_| {});

        assert!(report.cancelled);
        assert!(report.groups.is_empty());
        assert_eq!(report.targets[0].status, TargetStatus::Cancelled);
    }

    #[test]
    fn caps_issues_and_reports_suppressed_count() {
        let mut fs = FakeFs::default();
        fs.dir("/cache");
        for index in 0..(MAX_ISSUES + 20) {
            let child = format!("/cache/child-{index}");
            fs.child("/cache", &child);
        }

        let rules = vec![rule("cache", "/cache")];
        let report = scan_rules("issues", &rules, &fs, &AtomicBool::new(false), |_| {});

        assert_eq!(report.issues.len(), MAX_ISSUES);
        assert_eq!(report.issues_suppressed, 20);
        assert_eq!(report.groups.len(), 1);
    }

    #[test]
    fn records_read_dir_errors_as_issues() {
        let mut fs = FakeFs::default();
        fs.dir("/cache");
        fs.unreadable("/cache");

        let rules = vec![rule("cache", "/cache")];
        let report = scan_rules("denied", &rules, &fs, &AtomicBool::new(false), |_| {});

        assert_eq!(report.groups.len(), 1);
        assert_eq!(report.groups[0].directory_count, 1);
        assert_eq!(report.issues.len(), 1);
        assert!(report.issues[0].message.contains("denied"));
    }

    fn find_node<'a>(node: &'a ScanTreeNode, name: &str) -> Option<&'a ScanTreeNode> {
        if node.name == name {
            return Some(node);
        }
        node.children
            .iter()
            .find_map(|child| find_node(child, name))
    }

    fn collect_ids<'a>(node: &'a ScanTreeNode, ids: &mut HashSet<&'a str>) {
        assert!(ids.insert(node.id.as_str()), "duplicate id: {}", node.id);
        for child in &node.children {
            collect_ids(child, ids);
        }
    }

    #[test]
    fn builds_complete_tree_matching_group_totals() {
        let mut fs = FakeFs::default();
        fs.dir("/cache");
        fs.dir("/cache/a");
        fs.dir("/cache/a/nested");
        fs.dir("/cache/a/nested/deeper");
        fs.file("/cache/a/nested/deeper/deep2.bin", 40, 4096);
        fs.file("/cache/a/nested/deep.bin", 100, 4096);
        fs.file("/cache/a/file1.bin", 200, 4096);
        fs.file("/cache/a/file2.bin", 50, 4096);
        fs.file("/cache/top.bin", 300, 4096);
        fs.child("/cache", "/cache/a");
        fs.child("/cache", "/cache/top.bin");
        fs.child("/cache/a", "/cache/a/nested");
        fs.child("/cache/a", "/cache/a/file1.bin");
        fs.child("/cache/a", "/cache/a/file2.bin");
        fs.child("/cache/a/nested", "/cache/a/nested/deeper");
        fs.child("/cache/a/nested", "/cache/a/nested/deep.bin");
        fs.child("/cache/a/nested/deeper", "/cache/a/nested/deeper/deep2.bin");
        for index in 0..12 {
            let path = format!("/cache/extra-{index}.bin");
            fs.file(&path, 10, 4096);
            fs.child("/cache", &path);
        }

        let report = scan_rules(
            "tree",
            &[rule("cache", "/cache")],
            &fs,
            &AtomicBool::new(false),
            |_| {},
        );
        let group = &report.groups[0];
        let tree = &group.tree;

        assert_eq!(tree.id, "cache");
        assert_eq!(tree.allocated_bytes, group.allocated_bytes);
        assert_eq!(tree.logical_bytes, group.logical_bytes);
        assert_eq!(tree.file_count, group.file_count);
        assert_eq!(tree.kind, ScanTreeNodeKind::Directory);
        assert_eq!(tree.children.len(), 14);
        assert_eq!(
            tree.children
                .iter()
                .map(|child| child.allocated_bytes)
                .sum::<u64>(),
            group.allocated_bytes
        );
        assert!(
            tree.children
                .iter()
                .any(|child| child.name == "extra-11.bin" && child.kind == ScanTreeNodeKind::File)
        );

        let deeper = find_node(tree, "deeper").expect("depth-3 directory should exist");
        assert_eq!(deeper.allocated_bytes, 4096);
        assert_eq!(deeper.children.len(), 1);
        assert_eq!(deeper.children[0].name, "deep2.bin");
        assert_eq!(deeper.children[0].kind, ScanTreeNodeKind::File);

        let nested = find_node(tree, "nested").expect("nested directory should exist");
        assert!(
            nested
                .children
                .iter()
                .any(|child| child.name == "deep.bin" && child.kind == ScanTreeNodeKind::File)
        );

        let mut ids = HashSet::new();
        collect_ids(tree, &mut ids);
        assert_eq!(ids.len() as u64, group.directory_count + group.file_count);
    }

    fn discovery_scope() -> ResolvedScope {
        use agent_disk_rules::{AppRootKind, ResolvedApp, ResolvedAppRoot};

        ResolvedScope {
            apps: vec![ResolvedApp {
                id: "demo".to_string(),
                name: "Demo".to_string(),
                category: "Demo".to_string(),
                enabled: true,
                bundle_ids: Vec::new(),
                app_names: Vec::new(),
                roots: vec![
                    ResolvedAppRoot {
                        id: "demo:data".to_string(),
                        app_id: "demo".to_string(),
                        kind: AppRootKind::Data,
                        purpose: None,
                        path: PathBuf::from("/data"),
                        display_path: "~/demo-data".to_string(),
                    },
                    ResolvedAppRoot {
                        id: "demo:caches".to_string(),
                        app_id: "demo".to_string(),
                        kind: AppRootKind::Cache,
                        purpose: Some("应用缓存".to_string()),
                        path: PathBuf::from("/caches"),
                        display_path: "~/Library/Caches/Demo".to_string(),
                    },
                ],
            }],
        }
    }

    #[test]
    fn discovers_cleanable_groups_and_retained_items_from_app_roots() {
        let mut fs = FakeFs::default();
        fs.dir("/data");
        fs.dir("/data/gecko_cache");
        fs.file("/data/gecko_cache/a.bin", 100, 4096);
        fs.dir("/data/sessions");
        fs.dir("/data/Default");
        fs.dir("/data/Default/Cache");
        fs.file("/data/Default/Cache/b.bin", 200, 4096);
        fs.dir("/data/Default/Cookies");
        fs.dir("/caches");
        fs.file("/caches/c.bin", 300, 4096);

        fs.child("/data", "/data/Default");
        fs.child("/data", "/data/gecko_cache");
        fs.child("/data", "/data/sessions");
        fs.child("/data/gecko_cache", "/data/gecko_cache/a.bin");
        fs.child("/data/Default", "/data/Default/Cache");
        fs.child("/data/Default", "/data/Default/Cookies");
        fs.child("/data/Default/Cache", "/data/Default/Cache/b.bin");
        fs.child("/caches", "/caches/c.bin");

        let scope = discovery_scope();
        let discovery = discover_cleanable(&scope, &fs);
        assert!(discovery.issues.is_empty(), "{:?}", discovery.issues);
        let ids: Vec<&str> = discovery
            .rules
            .iter()
            .map(|rule| rule.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec![
                "demo:data:Default/Cache",
                "demo:data:gecko_cache",
                "demo:caches"
            ]
        );
        assert_eq!(discovery.rules[0].name, "Demo 应用缓存（Default）");
        assert_eq!(discovery.rules[1].name, "Demo Web 资源缓存");
        assert_eq!(discovery.rules[2].name, "Demo 应用缓存");
        assert_eq!(discovery.rules[2].display_path, "~/Library/Caches/Demo");

        let retained: Vec<(&str, &str, RetainedKind)> = discovery
            .retained
            .iter()
            .map(|item| (item.name.as_str(), item.purpose.as_str(), item.kind))
            .collect();
        assert_eq!(
            retained,
            vec![
                (
                    "Default",
                    "Chromium 配置与缓存容器",
                    RetainedKind::Directory
                ),
                ("Cookies", "登录凭据与密钥", RetainedKind::Directory),
                ("sessions", "会话数据", RetainedKind::Directory),
            ]
        );
        assert_eq!(
            discovery
                .retained
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            vec![
                "demo:data:Default",
                "demo:data:Default/Cookies",
                "demo:data:sessions",
            ]
        );

        let report = scan_scope("scope-scan", &scope, &fs, &AtomicBool::new(false), |_| {});
        assert_eq!(report.groups.len(), 3);
        assert_eq!(report.total_files, 3);
        assert_eq!(report.total_logical_bytes, 600);
        assert_eq!(report.retained.len(), 3);
        let scan_finished =
            DateTime::parse_from_rfc3339(&report.finished_at).expect("scan finished timestamp");
        let retained_finished = DateTime::parse_from_rfc3339(&report.retained_finished_at)
            .expect("retained finished timestamp");
        assert!(
            retained_finished >= scan_finished,
            "建议保留项统计时间独立于可清理目标扫描"
        );
        let default_retained = report
            .retained
            .iter()
            .find(|item| item.name == "Default")
            .expect("Default retained item");
        assert_eq!(default_retained.allocated_bytes, 4096);
        assert_eq!(default_retained.file_count, 1);
        assert!(
            report
                .targets
                .iter()
                .all(|target| target.status == TargetStatus::Scanned)
        );
        assert!(
            report
                .groups
                .iter()
                .any(|group| group.name == "Demo Web 资源缓存"
                    && group.path == "~/demo-data/gecko_cache")
        );
        assert!(
            report
                .groups
                .iter()
                .any(|group| group.rule_id == "demo:data:Default/Cache")
        );
        assert!(
            report
                .retained
                .iter()
                .any(|item| item.name == "Cookies" && item.path == "~/demo-data/Default/Cookies"),
            "容器内部命中保留分类的敏感项需要展示"
        );
        assert!(
            !report
                .retained
                .iter()
                .any(|item| item.name == "gecko_cache"),
            "可清理项不应进入保留项列表"
        );
    }

    #[test]
    fn downgrades_cache_root_with_chromium_container_to_recursive_classification() {
        let mut fs = FakeFs::default();
        fs.dir("/caches");
        fs.dir("/caches/Default");
        fs.dir("/caches/Default/Cache");
        fs.file("/caches/Default/Cache/a.bin", 100, 4096);
        fs.dir("/caches/Default/Cookies");
        fs.file("/caches/Default/Preferences", 50, 4096);
        fs.dir("/caches/User");
        fs.dir("/caches/User/GPUCache");
        fs.file("/caches/User/GPUCache/b.bin", 200, 4096);

        fs.child("/caches", "/caches/Default");
        fs.child("/caches", "/caches/User");
        fs.child("/caches/Default", "/caches/Default/Cache");
        fs.child("/caches/Default", "/caches/Default/Cookies");
        fs.child("/caches/Default", "/caches/Default/Preferences");
        fs.child("/caches/Default/Cache", "/caches/Default/Cache/a.bin");
        fs.child("/caches/User", "/caches/User/GPUCache");
        fs.child("/caches/User/GPUCache", "/caches/User/GPUCache/b.bin");

        let scope = discovery_scope();
        let discovery = discover_cleanable(&scope, &fs);
        let ids: Vec<&str> = discovery
            .rules
            .iter()
            .map(|rule| rule.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec!["demo:caches:Default/Cache", "demo:caches:User/GPUCache"]
        );
        assert!(
            discovery
                .retained
                .iter()
                .any(|item| item.name == "Cookies" && item.purpose == "登录凭据与密钥")
        );
        assert!(
            discovery
                .retained
                .iter()
                .any(|item| item.name == "Preferences" && item.purpose == "用户配置")
        );
    }

    #[test]
    fn classifies_files_by_magic_and_download_directories() {
        let mut fs = FakeFs::default();
        fs.dir("/data");
        fs.dir("/data/sandbox_runtime");
        fs.dir("/data/sandbox_runtime/downloads");
        fs.dir("/data/downloads");
        fs.file_with_content("/data/update.zip", b"PK\x03\x04zip-data");
        fs.file_with_content("/data/backup.zip", b"PK\x03\x04zip-data");
        fs.file_with_content("/data/notes.txt", b"plain text");

        fs.child("/data", "/data/sandbox_runtime");
        fs.child("/data", "/data/downloads");
        fs.child("/data", "/data/update.zip");
        fs.child("/data", "/data/backup.zip");
        fs.child("/data", "/data/notes.txt");
        fs.child("/data/sandbox_runtime", "/data/sandbox_runtime/downloads");

        let scope = discovery_scope();
        let discovery = discover_cleanable(&scope, &fs);
        let ids: Vec<&str> = discovery
            .rules
            .iter()
            .map(|rule| rule.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec![
                "demo:data:downloads",
                "demo:data:sandbox_runtime/downloads",
                "demo:data:update.zip"
            ]
        );
        let zip_rule = discovery
            .rules
            .iter()
            .find(|rule| rule.id == "demo:data:update.zip")
            .expect("update.zip rule");
        assert_eq!(zip_rule.risk, RiskLevel::Regenerable);
        assert!(!zip_rule.default_selected);
        let download_rule = discovery
            .rules
            .iter()
            .find(|rule| rule.id == "demo:data:downloads")
            .expect("downloads rule");
        assert_eq!(download_rule.name, "Demo 下载缓存");
        assert_eq!(download_rule.risk, RiskLevel::Regenerable);

        let retained: Vec<(&str, &str)> = discovery
            .retained
            .iter()
            .map(|item| (item.name.as_str(), item.purpose.as_str()))
            .collect();
        assert!(retained.contains(&("backup.zip", "压缩包")));
        assert!(retained.contains(&("notes.txt", "未识别文件")));
        assert!(retained.contains(&("sandbox_runtime", "沙箱运行时")));
        assert!(retained.iter().all(|(name, _)| *name != "downloads"));
        assert!(
            discovery
                .retained
                .iter()
                .all(|item| item.root_path == "~/demo-data")
        );

        let report = scan_scope("magic-scan", &scope, &fs, &AtomicBool::new(false), |_| {});
        assert_eq!(report.groups.len(), 3);
        let file_group = report
            .groups
            .iter()
            .find(|group| group.rule_id == "demo:data:update.zip")
            .expect("update.zip group");
        assert_eq!(file_group.tree.kind, ScanTreeNodeKind::File);
        assert_eq!(file_group.name, "Demo 更新包副本");
    }

    #[test]
    fn retains_symlink_children_without_following_them() {
        let mut fs = FakeFs::default();
        fs.dir("/data");
        fs.dir("/data/gecko_cache");
        fs.symlink("/data/linked_cache");
        fs.child("/data", "/data/gecko_cache");
        fs.child("/data", "/data/linked_cache");

        let scope = discovery_scope();
        let discovery = discover_cleanable(&scope, &fs);
        assert_eq!(discovery.rules.len(), 1);
        let retained = discovery
            .retained
            .iter()
            .find(|item| item.name == "linked_cache")
            .expect("symlink retained");
        assert_eq!(retained.kind, RetainedKind::Symlink);
        assert_eq!(retained.purpose, "符号链接（不跟随）");
    }

    #[test]
    fn retains_hidden_entries_and_nested_symlinks() {
        let mut fs = FakeFs::default();
        fs.dir("/data");
        fs.dir("/data/User");
        fs.file("/data/User/.DS_Store", 10, 4096);
        fs.dir("/data/User/.hidden_state");
        fs.file("/data/User/.hidden_state/secret.bin", 20, 4096);
        fs.symlink("/data/User/alias");
        fs.child("/data", "/data/User");
        fs.child("/data/User", "/data/User/.DS_Store");
        fs.child("/data/User", "/data/User/.hidden_state");
        fs.child(
            "/data/User/.hidden_state",
            "/data/User/.hidden_state/secret.bin",
        );
        fs.child("/data/User", "/data/User/alias");

        let scope = discovery_scope();
        let discovery = discover_cleanable(&scope, &fs);
        assert!(discovery.rules.is_empty());

        let retained: Vec<(&str, &str, RetainedKind)> = discovery
            .retained
            .iter()
            .map(|item| (item.name.as_str(), item.purpose.as_str(), item.kind))
            .collect();
        assert!(retained.contains(&(".DS_Store", "未识别文件", RetainedKind::File)));
        assert!(retained.contains(&(".hidden_state", "未识别目录", RetainedKind::Directory)));
        assert!(retained.contains(&("alias", "符号链接（不跟随）", RetainedKind::Symlink)));
        assert!(
            discovery
                .retained
                .iter()
                .all(|item| item.name != "secret.bin")
        );
    }

    #[test]
    fn discovers_deep_nested_cache_directories_but_prunes_retained_sinks() {
        let mut fs = FakeFs::default();
        fs.dir("/data");
        fs.dir("/data/User");
        fs.dir("/data/User/globalStorage");
        fs.dir("/data/User/globalStorage/.mcp_gallery_cache");
        fs.file(
            "/data/User/globalStorage/.mcp_gallery_cache/x.bin",
            10,
            4096,
        );
        fs.dir("/data/WebStorage");
        fs.dir("/data/WebStorage/9");
        fs.dir("/data/WebStorage/9/CacheStorage");
        fs.file("/data/WebStorage/9/CacheStorage/y.bin", 20, 4096);
        fs.dir("/data/sessions");
        fs.dir("/data/sessions/nested");
        fs.dir("/data/sessions/nested/Cache");
        fs.dir("/data/node_modules");
        fs.dir("/data/node_modules/pkg");
        fs.dir("/data/node_modules/pkg/Cache");
        fs.dir("/data/sdk_storage");
        fs.dir("/data/sdk_storage/hash");
        fs.dir("/data/sdk_storage/hash/drive_download_tmp");
        fs.dir("/data/monitor");
        fs.dir("/data/monitor/parfait");
        fs.dir("/data/monitor/parfait/crash");

        fs.child("/data", "/data/User");
        fs.child("/data", "/data/WebStorage");
        fs.child("/data", "/data/sessions");
        fs.child("/data", "/data/node_modules");
        fs.child("/data", "/data/sdk_storage");
        fs.child("/data", "/data/monitor");
        fs.child("/data/User", "/data/User/globalStorage");
        fs.child(
            "/data/User/globalStorage",
            "/data/User/globalStorage/.mcp_gallery_cache",
        );
        fs.child(
            "/data/User/globalStorage/.mcp_gallery_cache",
            "/data/User/globalStorage/.mcp_gallery_cache/x.bin",
        );
        fs.child("/data/WebStorage", "/data/WebStorage/9");
        fs.child("/data/WebStorage/9", "/data/WebStorage/9/CacheStorage");
        fs.child(
            "/data/WebStorage/9/CacheStorage",
            "/data/WebStorage/9/CacheStorage/y.bin",
        );
        fs.child("/data/sessions", "/data/sessions/nested");
        fs.child("/data/sessions/nested", "/data/sessions/nested/Cache");
        fs.child("/data/node_modules", "/data/node_modules/pkg");
        fs.child("/data/node_modules/pkg", "/data/node_modules/pkg/Cache");
        fs.child("/data/sdk_storage", "/data/sdk_storage/hash");
        fs.child(
            "/data/sdk_storage/hash",
            "/data/sdk_storage/hash/drive_download_tmp",
        );
        fs.child("/data/monitor", "/data/monitor/parfait");
        fs.child("/data/monitor/parfait", "/data/monitor/parfait/crash");

        let scope = discovery_scope();
        let discovery = discover_cleanable(&scope, &fs);
        let ids: Vec<&str> = discovery
            .rules
            .iter()
            .map(|rule| rule.id.as_str())
            .collect();
        assert_eq!(
            ids,
            vec![
                "demo:data:User/globalStorage/.mcp_gallery_cache",
                "demo:data:WebStorage/9/CacheStorage",
                "demo:data:monitor/parfait/crash",
                "demo:data:sdk_storage/hash/drive_download_tmp"
            ]
        );
        assert!(
            discovery
                .retained
                .iter()
                .any(|item| item.name == "sessions" && item.purpose == "会话数据")
        );
        assert!(
            discovery
                .retained
                .iter()
                .any(|item| item.name == "node_modules" && item.purpose == "运行时与依赖")
        );
        assert!(
            !discovery
                .rules
                .iter()
                .any(|rule| rule.display_path.contains("sessions")
                    || rule.display_path.contains("node_modules"))
        );
    }

    #[test]
    fn discovers_partition_container_children() {
        let mut fs = FakeFs::default();
        fs.dir("/data");
        fs.dir("/data/Partitions");
        fs.dir("/data/Partitions/profile-a");
        fs.dir("/data/Partitions/profile-a/Cache");
        fs.file("/data/Partitions/profile-a/Cache/x.bin", 10, 4096);
        fs.child("/data", "/data/Partitions");
        fs.child("/data/Partitions", "/data/Partitions/profile-a");
        fs.child(
            "/data/Partitions/profile-a",
            "/data/Partitions/profile-a/Cache",
        );
        fs.child(
            "/data/Partitions/profile-a/Cache",
            "/data/Partitions/profile-a/Cache/x.bin",
        );

        let scope = discovery_scope();
        let discovery = discover_cleanable(&scope, &fs);
        assert_eq!(discovery.rules.len(), 1);
        assert_eq!(
            discovery.rules[0].id,
            "demo:data:Partitions/profile-a/Cache"
        );
        assert_eq!(
            discovery.rules[0].display_path,
            "~/demo-data/Partitions/profile-a/Cache"
        );
    }

    #[test]
    fn recognizes_unknown_chromium_like_container_by_structure() {
        let mut fs = FakeFs::default();
        fs.dir("/data");
        fs.dir("/data/ProfileData");
        fs.dir("/data/ProfileData/Cache");
        fs.file("/data/ProfileData/Cache/x.bin", 10, 4096);
        fs.file("/data/ProfileData/Preferences", 10, 4096);
        fs.file("/data/ProfileData/Cookies", 10, 4096);
        fs.child("/data", "/data/ProfileData");
        fs.child("/data/ProfileData", "/data/ProfileData/Cache");
        fs.child("/data/ProfileData", "/data/ProfileData/Preferences");
        fs.child("/data/ProfileData", "/data/ProfileData/Cookies");
        fs.child("/data/ProfileData/Cache", "/data/ProfileData/Cache/x.bin");

        let scope = discovery_scope();
        let discovery = discover_cleanable(&scope, &fs);
        assert!(
            discovery
                .rules
                .iter()
                .any(|rule| rule.id == "demo:data:ProfileData/Cache")
        );
        assert!(discovery.retained.iter().any(|item| {
            item.name == "ProfileData" && item.purpose == "Chromium 配置与缓存容器"
        }));
    }

    #[test]
    fn ignores_file_level_junk_inside_chromium_profile() {
        let mut fs = FakeFs::default();
        fs.dir("/data");
        fs.dir("/data/Cache");
        fs.dir("/data/Preferences");
        fs.dir("/data/VideoDecodeStats");
        fs.file_with_content("/data/VideoDecodeStats/000008.log", b"log");
        fs.file("/data/VideoDecodeStats/LOG", 10, 4096);
        fs.file("/data/Preferences", 10, 4096);
        fs.child("/data", "/data/Cache");
        fs.child("/data", "/data/Preferences");
        fs.child("/data", "/data/VideoDecodeStats");
        fs.child(
            "/data/VideoDecodeStats",
            "/data/VideoDecodeStats/000008.log",
        );
        fs.child("/data/VideoDecodeStats", "/data/VideoDecodeStats/LOG");

        let scope = discovery_scope();
        let discovery = discover_cleanable(&scope, &fs);
        let ids: Vec<&str> = discovery
            .rules
            .iter()
            .map(|rule| rule.id.as_str())
            .collect();
        assert_eq!(ids, vec!["demo:data:Cache"]);
    }

    #[test]
    fn respects_discovery_depth_and_entry_budget() {
        let mut fs = FakeFs::default();
        fs.dir("/data");
        fs.dir("/data/User");
        fs.dir("/data/User/globalStorage");
        fs.dir("/data/User/globalStorage/.mcp_gallery_cache");
        fs.child("/data", "/data/User");
        fs.child("/data/User", "/data/User/globalStorage");
        fs.child(
            "/data/User/globalStorage",
            "/data/User/globalStorage/.mcp_gallery_cache",
        );
        let scope = discovery_scope();

        let shallow = discover_cleanable_with_limits(
            &scope,
            &fs,
            DiscoveryLimits {
                max_depth: 2,
                max_entries: 100,
                max_recorded_retained_depth: 4,
            },
        );
        assert!(shallow.rules.is_empty());

        let budgeted = discover_cleanable_with_limits(
            &scope,
            &fs,
            DiscoveryLimits {
                max_depth: 12,
                max_entries: 1,
                max_recorded_retained_depth: 4,
            },
        );
        assert!(budgeted.rules.is_empty());
        assert!(
            budgeted
                .issues
                .iter()
                .any(|issue| issue.message.contains("budget exhausted"))
        );
    }

    #[test]
    fn measures_retained_usage_without_symlinks_or_duplicate_hardlinks() {
        let mut fs = FakeFs::default();
        fs.dir("/data");
        fs.file("/data/a.bin", 1024, 4096);
        fs.file("/data/b.bin", 1024, 4096);
        fs.hardlink("/data/h1.bin", (1, 2), 1024, 4096);
        fs.hardlink("/data/h2.bin", (1, 2), 1024, 4096);
        fs.symlink("/data/alias");
        fs.child("/data", "/data/a.bin");
        fs.child("/data", "/data/b.bin");
        fs.child("/data", "/data/h1.bin");
        fs.child("/data", "/data/h2.bin");
        fs.child("/data", "/data/alias");

        let usage = measure_retained_usage(Path::new("/data"), RetainedKind::Directory, &fs, None)
            .unwrap()
            .unwrap();

        assert_eq!(usage.file_count, 3);
        assert_eq!(usage.allocated_bytes, 12288);
    }

    #[test]
    fn retained_measurement_stops_when_cancelled() {
        let mut fs = FakeFs::default();
        fs.dir("/data");
        fs.file("/data/a.bin", 1024, 4096);
        fs.child("/data", "/data/a.bin");
        let cancel = AtomicBool::new(true);

        let usage = measure_retained_usage(
            Path::new("/data"),
            RetainedKind::Directory,
            &fs,
            Some(&cancel),
        )
        .unwrap();

        assert!(usage.is_none());
    }

    #[test]
    fn reports_progress_while_measuring_retained_items() {
        let mut fs = FakeFs::default();
        fs.dir("/data");
        fs.dir("/data/sessions");
        fs.child("/data", "/data/sessions");
        let scope = discovery_scope();

        let mut progress = Vec::new();
        let report = scan_scope(
            "retained-progress",
            &scope,
            &fs,
            &AtomicBool::new(false),
            |item| progress.push(item),
        );

        assert_eq!(report.retained.len(), 1);
        assert!(
            progress
                .iter()
                .any(|item| item.current_rule_name.as_deref() == Some("建议保留项（0/1）")),
            "建议保留项统计阶段应发送进度"
        );
    }

    #[test]
    fn classifies_cli_roots_as_whole_retained_or_residue_cleanable() {
        use agent_disk_rules::{AppRootKind, ResolvedApp, ResolvedAppRoot};

        let scope = ResolvedScope {
            apps: vec![ResolvedApp {
                id: "demo".to_string(),
                name: "Demo".to_string(),
                category: "Demo".to_string(),
                enabled: true,
                bundle_ids: Vec::new(),
                app_names: Vec::new(),
                roots: vec![
                    ResolvedAppRoot {
                        id: "demo:cli".to_string(),
                        app_id: "demo".to_string(),
                        kind: AppRootKind::CliData,
                        purpose: None,
                        path: PathBuf::from("/cli"),
                        display_path: "~/.cli".to_string(),
                    },
                    ResolvedAppRoot {
                        id: "demo:residue".to_string(),
                        app_id: "demo".to_string(),
                        kind: AppRootKind::CliResidue,
                        purpose: None,
                        path: PathBuf::from("/residue"),
                        display_path: "~/.gone".to_string(),
                    },
                ],
            }],
        };
        let mut fs = FakeFs::default();
        fs.dir("/cli");
        fs.file("/cli/config.json", 16, 4096);
        fs.child("/cli", "/cli/config.json");
        fs.dir("/residue");
        fs.file("/residue/old.log", 32, 4096);
        fs.child("/residue", "/residue/old.log");

        let discovery = discover_cleanable(&scope, &fs);

        assert_eq!(discovery.rules.len(), 1);
        let rule = &discovery.rules[0];
        assert_eq!(rule.id, "demo:residue");
        assert_eq!(rule.name, "Demo 残留数据（未检测到应用）");
        assert_eq!(rule.risk, RiskLevel::Review);
        assert!(!rule.default_selected);
        assert_eq!(rule.path, PathBuf::from("/residue"));

        assert_eq!(discovery.retained.len(), 1);
        let item = &discovery.retained[0];
        assert_eq!(item.id, "demo:cli");
        assert_eq!(item.name, "cli");
        assert_eq!(item.root_path, "~/.cli");
        assert_eq!(item.path, "~/.cli");
        assert_eq!(item.purpose, "命令行数据目录");
        assert_eq!(item.kind, RetainedKind::Directory);
        let (root, path) = locate_retained_item(&scope.apps[0].roots, item).unwrap();
        assert_eq!(root.id, "demo:cli");
        assert_eq!(path, PathBuf::from("/cli"));
    }
}
