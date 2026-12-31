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
}

#[derive(Debug, Clone, Copy, Default)]
struct TraversalContext {
    chromium_profile: bool,
    unknown_depth_under_chromium: usize,
}

const DEFAULT_DISCOVERY_LIMITS: DiscoveryLimits = DiscoveryLimits {
    max_depth: MAX_DISCOVERY_DEPTH,
    max_entries: MAX_DISCOVERY_ENTRIES,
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
mod tests;
