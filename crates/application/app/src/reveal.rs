use crate::error::AppError;
use agent_disk_core::{
    EntryKind, FsPort, RetainedItem, RetainedKind, ScanGroup, ScanReport, ScanTreeNode,
    ScanTreeNodeKind, locate_retained_item, resolve_display_under_root,
};
use agent_disk_platform::RevealPort;
use agent_disk_rules::{ResolvedAppRoot, ResolvedRule};
use std::path::{Component, Path, PathBuf};

/// 在系统访达中显示当前扫描报告里的某个节点。
///
/// 前端只提交扫描会话与节点 ID；这里按当前内置扫描范围解析出的可清理目标重新解析真实路径，
/// 校验节点仍位于对应可清理目录内且文件状态未变化后，再交给平台层执行。
pub fn reveal_scan_node(
    report: &ScanReport,
    rules: &[ResolvedRule],
    node_id: &str,
    fs: &dyn FsPort,
    revealer: &dyn RevealPort,
) -> Result<(), AppError> {
    let (group, node) = find_node(report, node_id).ok_or_else(|| {
        AppError::reveal_rejected(format!(
            "node '{node_id}' is not present in the current scan report"
        ))
    })?;
    let rule = rules
        .iter()
        .find(|rule| rule.id == group.rule_id)
        .ok_or_else(|| {
            AppError::reveal_rejected(format!(
                "rule '{}' is not part of the current built-in scope",
                group.rule_id
            ))
        })?;
    let actual_path = resolve_node_path(rule, group, node)?;
    validate_filesystem(node, &actual_path, fs)?;
    revealer
        .reveal_in_finder(&actual_path)
        .map_err(|error| AppError::reveal_failed(error.to_string()))
}

/// 在系统访达中显示当前扫描报告“建议保留项”树中的某个路径。
///
/// 前端只提交当前报告保留项树中的显示路径；这里按当前内置应用根与保留项重新发现结果校验，
/// 解析真实路径并确认仍位于对应应用数据根内、文件状态未变化后再交给平台层执行。
pub fn reveal_retained_node(
    report: &ScanReport,
    roots: &[ResolvedAppRoot],
    current_retained: &[RetainedItem],
    tree_path: &str,
    fs: &dyn FsPort,
    revealer: &dyn RevealPort,
) -> Result<(), AppError> {
    let report_item = report
        .retained
        .iter()
        .find(|item| retained_tree_contains(item, tree_path))
        .ok_or_else(|| {
            AppError::reveal_rejected(format!(
                "path '{tree_path}' is not present in the current scan report"
            ))
        })?;
    let fresh_item = current_retained
        .iter()
        .find(|item| retained_tree_contains(item, tree_path));
    let anchor = fresh_item.unwrap_or(report_item);
    let (root, _) = locate_retained_item(roots, anchor).ok_or_else(|| {
        AppError::reveal_rejected(format!(
            "path '{tree_path}' no longer matches the built-in scope"
        ))
    })?;
    let actual_path = resolve_display_under_root(root, tree_path).ok_or_else(|| {
        AppError::reveal_rejected(format!("path '{tree_path}' is outside its app data root"))
    })?;
    validate_root_directory(root, fs)?;

    let meta = match fs.symlink_metadata(&actual_path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(AppError::reveal_missing(format!(
                "path no longer exists: {tree_path}"
            )));
        }
        Err(error) => {
            return Err(AppError::reveal_failed(format!(
                "failed to inspect '{tree_path}': {error}"
            )));
        }
    };
    if meta.kind == EntryKind::Symlink {
        return Err(AppError::reveal_rejected(format!(
            "path is a symlink: {tree_path}"
        )));
    }

    let expected_kind = match fresh_item {
        Some(item) if item.path == tree_path => match item.kind {
            RetainedKind::Directory => EntryKind::Directory,
            RetainedKind::File => EntryKind::File,
            RetainedKind::Symlink => {
                return Err(AppError::reveal_rejected(format!(
                    "path is a symlink: {tree_path}"
                )));
            }
        },
        Some(_) => EntryKind::Directory,
        None if actual_path == root.path => EntryKind::Directory,
        None => {
            return Err(AppError::reveal_rejected(format!(
                "path '{tree_path}' is no longer part of the current retained items"
            )));
        }
    };
    if meta.kind != expected_kind {
        return Err(AppError::reveal_rejected(format!(
            "path kind changed: {tree_path}"
        )));
    }
    match fs.canonicalize(&actual_path) {
        Ok(resolved) if resolved == actual_path => {}
        _ => {
            return Err(AppError::reveal_rejected(format!(
                "path no longer resolves to the scanned location: {tree_path}"
            )));
        }
    }
    revealer
        .reveal_in_finder(&actual_path)
        .map_err(|error| AppError::reveal_failed(error.to_string()))
}

fn retained_tree_contains(item: &RetainedItem, path: &str) -> bool {
    if path == item.root_path || path == item.path {
        return true;
    }
    let prefix = format!("{}/", item.root_path);
    let Some(relative) = path.strip_prefix(&prefix) else {
        return false;
    };
    if relative.is_empty() {
        return false;
    }
    item.path.starts_with(&format!("{path}/"))
}

fn validate_root_directory(root: &ResolvedAppRoot, fs: &dyn FsPort) -> Result<(), AppError> {
    let meta = match fs.symlink_metadata(&root.path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(AppError::reveal_missing(format!(
                "app data root no longer exists: {}",
                root.display_path
            )));
        }
        Err(error) => {
            return Err(AppError::reveal_failed(format!(
                "failed to inspect '{}': {error}",
                root.display_path
            )));
        }
    };
    if meta.kind != EntryKind::Directory {
        return Err(AppError::reveal_rejected(format!(
            "app data root is no longer a directory: {}",
            root.display_path
        )));
    }
    match fs.canonicalize(&root.path) {
        Ok(resolved) if resolved == root.path => Ok(()),
        _ => Err(AppError::reveal_rejected(format!(
            "app data root no longer resolves to the scanned location: {}",
            root.display_path
        ))),
    }
}

fn find_node<'a>(
    report: &'a ScanReport,
    node_id: &str,
) -> Option<(&'a ScanGroup, &'a ScanTreeNode)> {
    fn visit<'a>(node: &'a ScanTreeNode, node_id: &str) -> Option<&'a ScanTreeNode> {
        if node.id == node_id {
            return Some(node);
        }
        node.children.iter().find_map(|child| visit(child, node_id))
    }

    report
        .groups
        .iter()
        .find_map(|group| visit(&group.tree, node_id).map(|node| (group, node)))
}

fn resolve_node_path(
    rule: &ResolvedRule,
    group: &ScanGroup,
    node: &ScanTreeNode,
) -> Result<PathBuf, AppError> {
    let changed = || {
        AppError::reveal_rejected(format!(
            "node '{}' no longer matches rule '{}' display path",
            node.id, rule.id
        ))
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

fn validate_filesystem(
    node: &ScanTreeNode,
    actual_path: &Path,
    fs: &dyn FsPort,
) -> Result<(), AppError> {
    let meta = match fs.symlink_metadata(actual_path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(AppError::reveal_missing(format!(
                "path no longer exists: {}",
                node.path
            )));
        }
        Err(error) => {
            return Err(AppError::reveal_failed(format!(
                "failed to inspect '{}': {error}",
                node.path
            )));
        }
    };
    if node.kind == ScanTreeNodeKind::Symlink {
        if meta.kind != EntryKind::Symlink {
            return Err(AppError::reveal_rejected(format!(
                "path kind changed: {}",
                node.path
            )));
        }
        return Ok(());
    }
    if meta.kind == EntryKind::Symlink {
        return Err(AppError::reveal_rejected(format!(
            "path is now a symlink: {}",
            node.path
        )));
    }
    let expected_kind = match node.kind {
        ScanTreeNodeKind::Directory => EntryKind::Directory,
        ScanTreeNodeKind::File => EntryKind::File,
        ScanTreeNodeKind::Symlink => {
            return Err(AppError::reveal_rejected(format!(
                "path is a symlink: {}",
                node.path
            )));
        }
    };
    if meta.kind != expected_kind {
        return Err(AppError::reveal_rejected(format!(
            "path kind changed: {}",
            node.path
        )));
    }
    match fs.canonicalize(actual_path) {
        Ok(resolved) if resolved == actual_path => Ok(()),
        _ => Err(AppError::reveal_rejected(format!(
            "path no longer resolves to the scanned location: {}",
            node.path
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorCode;
    use agent_disk_core::{
        EntryMeta, ScanIssue, ScanTarget, ScanTreeNode, ScanTreeNodeKind, TargetStatus,
    };
    use agent_disk_platform::{RevealError, RevealPort};
    use agent_disk_rules::{DeleteMode, RiskLevel};
    use std::{cell::RefCell, collections::HashMap, io};

    #[derive(Default)]
    struct FakeFs {
        entries: HashMap<PathBuf, EntryMeta>,
        canonical: HashMap<PathBuf, PathBuf>,
    }

    impl FakeFs {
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

        fn read_dir(&self, _path: &Path) -> io::Result<Vec<PathBuf>> {
            Ok(Vec::new())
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

    struct FakeReveal {
        calls: RefCell<Vec<PathBuf>>,
        fail: bool,
    }

    impl FakeReveal {
        fn ok() -> Self {
            Self {
                calls: RefCell::new(Vec::new()),
                fail: false,
            }
        }

        fn failing() -> Self {
            Self {
                calls: RefCell::new(Vec::new()),
                fail: true,
            }
        }
    }

    impl RevealPort for FakeReveal {
        fn reveal_in_finder(&self, path: &Path) -> Result<(), RevealError> {
            if self.fail {
                return Err(RevealError::LaunchFailed {
                    path: path.display().to_string(),
                    source: io::Error::other("open failed"),
                });
            }
            self.calls.borrow_mut().push(path.to_path_buf());
            Ok(())
        }
    }

    fn rule() -> ResolvedRule {
        ResolvedRule {
            id: "cache".to_string(),
            app_id: "test".to_string(),
            name: "Cache".to_string(),
            category: "test".to_string(),
            path: PathBuf::from("/data/cache"),
            display_path: "/data/cache".to_string(),
            risk: RiskLevel::Safe,
            enabled: true,
            default_selected: true,
            delete_mode: DeleteMode::Trash,
        }
    }

    fn node(
        id: &str,
        name: &str,
        path: &str,
        kind: ScanTreeNodeKind,
        children: Vec<ScanTreeNode>,
    ) -> ScanTreeNode {
        ScanTreeNode {
            id: id.to_string(),
            name: name.to_string(),
            path: path.to_string(),
            kind,
            allocated_bytes: 4096,
            logical_bytes: 1024,
            file_count: 1,
            children,
        }
    }

    fn report() -> ScanReport {
        let nested = node(
            "cache#1",
            "nested",
            "/data/cache/nested",
            ScanTreeNodeKind::Directory,
            vec![node(
                "cache#2",
                "inner.bin",
                "/data/cache/nested/inner.bin",
                ScanTreeNodeKind::File,
                Vec::new(),
            )],
        );
        let top = node(
            "cache#3",
            "top.bin",
            "/data/cache/top.bin",
            ScanTreeNodeKind::File,
            Vec::new(),
        );
        let tree = node(
            "cache",
            "Cache",
            "/data/cache",
            ScanTreeNodeKind::Directory,
            vec![nested, top],
        );
        ScanReport {
            scan_id: "scan-1".to_string(),
            started_at: "2026-01-01T00:00:00Z".to_string(),
            finished_at: "2026-01-01T00:00:01Z".to_string(),
            duration_ms: 1000,
            retained_finished_at: "2026-01-01T00:00:02Z".to_string(),
            retained_duration_ms: 250,
            cancelled: false,
            total_logical_bytes: 1024,
            total_allocated_bytes: 4096,
            total_files: 3,
            total_directories: 2,
            rule_count: 1,
            matched_group_count: 1,
            groups: vec![ScanGroup {
                id: "cache".to_string(),
                rule_id: "cache".to_string(),
                app_id: "test".to_string(),
                name: "Cache".to_string(),
                category: "test".to_string(),
                path: "/data/cache".to_string(),
                logical_bytes: 1024,
                allocated_bytes: 4096,
                file_count: 3,
                directory_count: 2,
                symlink_count: 0,
                risk: RiskLevel::Safe,
                default_selected: true,
                delete_mode: DeleteMode::Trash,
                modified_at: None,
                tree,
            }],
            issues: Vec::<ScanIssue>::new(),
            targets: vec![ScanTarget {
                rule_id: "cache".to_string(),
                name: "Cache".to_string(),
                category: "test".to_string(),
                path: "/data/cache".to_string(),
                status: TargetStatus::Scanned,
            }],
            retained: Vec::new(),
            issues_suppressed: 0,
        }
    }

    fn fs() -> FakeFs {
        let mut fs = FakeFs::default();
        fs.dir("/data/cache");
        fs.dir("/data/cache/nested");
        fs.file("/data/cache/nested/inner.bin");
        fs.file("/data/cache/top.bin");
        fs
    }

    #[test]
    fn reveals_root_node_path() {
        let reveal = FakeReveal::ok();

        reveal_scan_node(&report(), &[rule()], "cache", &fs(), &reveal).unwrap();

        assert_eq!(
            reveal.calls.borrow().as_slice(),
            &[PathBuf::from("/data/cache")]
        );
    }

    #[test]
    fn reveals_nested_file_path() {
        let reveal = FakeReveal::ok();

        reveal_scan_node(&report(), &[rule()], "cache#2", &fs(), &reveal).unwrap();

        assert_eq!(
            reveal.calls.borrow().as_slice(),
            &[PathBuf::from("/data/cache/nested/inner.bin")]
        );
    }

    #[test]
    fn rejects_unknown_node_without_revealing() {
        let reveal = FakeReveal::ok();

        let error =
            reveal_scan_node(&report(), &[rule()], "cache#999", &fs(), &reveal).unwrap_err();

        assert_eq!(error.code, ErrorCode::RevealRejected);
        assert!(reveal.calls.borrow().is_empty());
    }

    #[test]
    fn rejects_node_outside_rule_root() {
        let mut report = report();
        report.groups[0].tree.children[1].path = "/data/cache/../elsewhere".to_string();
        let reveal = FakeReveal::ok();

        let error = reveal_scan_node(&report, &[rule()], "cache#3", &fs(), &reveal).unwrap_err();

        assert_eq!(error.code, ErrorCode::RevealRejected);
        assert!(reveal.calls.borrow().is_empty());
    }

    #[test]
    fn reports_missing_path_as_reveal_failed() {
        let reveal = FakeReveal::ok();
        let mut fs = fs();
        fs.entries.remove(Path::new("/data/cache/top.bin"));

        let error = reveal_scan_node(&report(), &[rule()], "cache#3", &fs, &reveal).unwrap_err();

        assert_eq!(error.code, ErrorCode::RevealFailed);
        assert!(error.message.contains("已不存在"));
        assert!(reveal.calls.borrow().is_empty());
    }

    #[test]
    fn rejects_symlink_swap() {
        let mut fs = fs();
        fs.symlink("/data/cache/nested");
        let reveal = FakeReveal::ok();

        let error = reveal_scan_node(&report(), &[rule()], "cache#1", &fs, &reveal).unwrap_err();

        assert_eq!(error.code, ErrorCode::RevealRejected);
        assert!(reveal.calls.borrow().is_empty());
    }

    #[test]
    fn reveals_scanned_symlink_node_without_following() {
        let mut report = report();
        report.groups[0].tree.children.push(node(
            "cache#4",
            "link.bin",
            "/data/cache/link.bin",
            ScanTreeNodeKind::Symlink,
            Vec::new(),
        ));
        let mut fs = fs();
        fs.symlink("/data/cache/link.bin");
        let reveal = FakeReveal::ok();

        reveal_scan_node(&report, &[rule()], "cache#4", &fs, &reveal).unwrap();

        assert_eq!(
            reveal.calls.borrow().as_slice(),
            &[PathBuf::from("/data/cache/link.bin")]
        );
    }

    #[test]
    fn rejects_scanned_symlink_node_when_kind_changes() {
        let mut report = report();
        report.groups[0].tree.children.push(node(
            "cache#4",
            "link.bin",
            "/data/cache/link.bin",
            ScanTreeNodeKind::Symlink,
            Vec::new(),
        ));
        let mut fs = fs();
        fs.file("/data/cache/link.bin");
        let reveal = FakeReveal::ok();

        let error = reveal_scan_node(&report, &[rule()], "cache#4", &fs, &reveal).unwrap_err();

        assert_eq!(error.code, ErrorCode::RevealRejected);
        assert!(reveal.calls.borrow().is_empty());
    }

    #[test]
    fn rejects_canonical_path_change() {
        let mut fs = fs();
        fs.canonical.insert(
            PathBuf::from("/data/cache/top.bin"),
            PathBuf::from("/data/elsewhere/top.bin"),
        );
        let reveal = FakeReveal::ok();

        let error = reveal_scan_node(&report(), &[rule()], "cache#3", &fs, &reveal).unwrap_err();

        assert_eq!(error.code, ErrorCode::RevealRejected);
        assert!(reveal.calls.borrow().is_empty());
    }

    #[test]
    fn surfaces_platform_failure() {
        let reveal = FakeReveal::failing();

        let error = reveal_scan_node(&report(), &[rule()], "cache", &fs(), &reveal).unwrap_err();

        assert_eq!(error.code, ErrorCode::RevealFailed);
        assert!(error.message.contains("未能打开访达"));
    }

    fn retained_root() -> ResolvedAppRoot {
        ResolvedAppRoot {
            id: "demo:data".to_string(),
            app_id: "demo".to_string(),
            kind: agent_disk_rules::AppRootKind::Data,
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

    fn retained_report(item: RetainedItem) -> ScanReport {
        let mut report = report();
        report.retained = vec![item];
        report
    }

    #[test]
    fn reveals_retained_root_item_and_intermediate_paths() {
        let item = retained_item("runtime/state.db", RetainedKind::File);
        let report = retained_report(item.clone());
        let roots = [retained_root()];
        let current = [item];
        let mut fs = FakeFs::default();
        fs.dir("/data/demo");
        fs.dir("/data/demo/runtime");
        fs.file("/data/demo/runtime/state.db");
        let reveal = FakeReveal::ok();

        reveal_retained_node(&report, &roots, &current, "/data/demo", &fs, &reveal).unwrap();
        reveal_retained_node(
            &report,
            &roots,
            &current,
            "/data/demo/runtime",
            &fs,
            &reveal,
        )
        .unwrap();
        reveal_retained_node(
            &report,
            &roots,
            &current,
            "/data/demo/runtime/state.db",
            &fs,
            &reveal,
        )
        .unwrap();

        assert_eq!(
            reveal.calls.borrow().as_slice(),
            &[
                PathBuf::from("/data/demo"),
                PathBuf::from("/data/demo/runtime"),
                PathBuf::from("/data/demo/runtime/state.db"),
            ]
        );
    }

    #[test]
    fn rejects_unknown_retained_path_without_revealing() {
        let item = retained_item("sessions", RetainedKind::Directory);
        let report = retained_report(item.clone());
        let roots = [retained_root()];
        let current = [item];
        let mut fs = FakeFs::default();
        fs.dir("/data/demo");
        fs.dir("/data/demo/sessions");
        let reveal = FakeReveal::ok();

        let error = reveal_retained_node(
            &report,
            &roots,
            &current,
            "/data/demo/elsewhere",
            &fs,
            &reveal,
        )
        .unwrap_err();

        assert_eq!(error.code, ErrorCode::RevealRejected);
        assert!(reveal.calls.borrow().is_empty());
    }

    #[test]
    fn reports_missing_retained_path_as_reveal_failed() {
        let item = retained_item("sessions", RetainedKind::Directory);
        let report = retained_report(item.clone());
        let roots = [retained_root()];
        let current = [item];
        let mut fs = FakeFs::default();
        fs.dir("/data/demo");
        let reveal = FakeReveal::ok();

        let error = reveal_retained_node(
            &report,
            &roots,
            &current,
            "/data/demo/sessions",
            &fs,
            &reveal,
        )
        .unwrap_err();

        assert_eq!(error.code, ErrorCode::RevealFailed);
        assert!(error.message.contains("已不存在"));
        assert!(reveal.calls.borrow().is_empty());
    }

    #[test]
    fn rejects_retained_symlink_swap() {
        let item = retained_item("sessions", RetainedKind::Directory);
        let report = retained_report(item.clone());
        let roots = [retained_root()];
        let current = [item];
        let mut fs = FakeFs::default();
        fs.dir("/data/demo");
        fs.symlink("/data/demo/sessions");
        let reveal = FakeReveal::ok();

        let error = reveal_retained_node(
            &report,
            &roots,
            &current,
            "/data/demo/sessions",
            &fs,
            &reveal,
        )
        .unwrap_err();

        assert_eq!(error.code, ErrorCode::RevealRejected);
        assert!(reveal.calls.borrow().is_empty());
    }

    #[test]
    fn rejects_retained_path_no_longer_in_current_scope() {
        let item = retained_item("sessions", RetainedKind::Directory);
        let report = retained_report(item);
        let roots = [retained_root()];
        let mut fs = FakeFs::default();
        fs.dir("/data/demo");
        fs.dir("/data/demo/sessions");
        let reveal = FakeReveal::ok();

        let error = reveal_retained_node(&report, &roots, &[], "/data/demo/sessions", &fs, &reveal)
            .unwrap_err();

        assert_eq!(error.code, ErrorCode::RevealRejected);
        assert!(reveal.calls.borrow().is_empty());
    }
}
