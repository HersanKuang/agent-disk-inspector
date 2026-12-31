use super::FakeFs;
use crate::*;
use agent_disk_rules::ResolvedRule;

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
