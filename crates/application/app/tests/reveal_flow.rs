use agent_disk_app::{ErrorCode, ScanService, reveal_retained_node, reveal_scan_node};
use agent_disk_core::scan_rules;
use agent_disk_platform::{LocalFs, RevealError, RevealPort};
use agent_disk_rules::{DeleteMode, ResolvedRule, RiskLevel};
use std::{
    cell::RefCell,
    io,
    path::{Path, PathBuf},
};

fn temp_root() -> tempfile::TempDir {
    tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap()
}

fn rule_for(id: &str, path: &Path) -> ResolvedRule {
    ResolvedRule {
        id: id.to_string(),
        app_id: "test".to_string(),
        name: id.to_string(),
        category: "test".to_string(),
        path: path.to_path_buf(),
        display_path: path.display().to_string(),
        risk: RiskLevel::Safe,
        enabled: true,
        default_selected: true,
        delete_mode: DeleteMode::Trash,
    }
}

fn scan_once(scans: &ScanService, rule: &ResolvedRule) -> agent_disk_core::ScanReport {
    let ticket = scans.begin_scan().unwrap();
    let report = scan_rules(
        &ticket.scan_id,
        std::slice::from_ref(rule),
        &LocalFs,
        &ticket.cancel,
        |_| {},
    );
    assert!(scans.finish_scan(&ticket.scan_id, report.clone()));
    report
}

fn find_node<'a>(
    node: &'a agent_disk_core::ScanTreeNode,
    name: &str,
) -> Option<&'a agent_disk_core::ScanTreeNode> {
    if node.name == name {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_node(child, name))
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

#[test]
fn reveals_root_and_child_entries_from_current_report() {
    let temp = temp_root();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let cache = root.join("cache");
    std::fs::create_dir_all(cache.join("nested")).unwrap();
    std::fs::write(cache.join("nested/drop.bin"), vec![0u8; 4096]).unwrap();
    std::fs::write(cache.join("big.bin"), vec![0u8; 4096]).unwrap();
    let rule = rule_for("cache", &cache);

    let scans = ScanService::new();
    let report = scan_once(&scans, &rule);
    let current = scans.report(&report.scan_id).unwrap();
    let drop_node = find_node(&current.groups[0].tree, "drop.bin").expect("drop.bin node");
    let reveal = FakeReveal::ok();

    reveal_scan_node(
        &current,
        std::slice::from_ref(&rule),
        "cache",
        &LocalFs,
        &reveal,
    )
    .unwrap();
    reveal_scan_node(
        &current,
        std::slice::from_ref(&rule),
        &drop_node.id,
        &LocalFs,
        &reveal,
    )
    .unwrap();

    assert_eq!(
        reveal.calls.borrow().as_slice(),
        &[cache.clone(), cache.join("nested/drop.bin")]
    );
}

#[test]
fn reveal_reports_removed_entry_as_missing() {
    let temp = temp_root();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let cache = root.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let file = cache.join("big.bin");
    std::fs::write(&file, vec![0u8; 4096]).unwrap();
    let rule = rule_for("cache", &cache);

    let scans = ScanService::new();
    let report = scan_once(&scans, &rule);
    let node = find_node(&report.groups[0].tree, "big.bin").expect("big.bin node");
    std::fs::remove_file(&file).unwrap();
    let reveal = FakeReveal::ok();

    let error = reveal_scan_node(
        &report,
        std::slice::from_ref(&rule),
        &node.id,
        &LocalFs,
        &reveal,
    )
    .unwrap_err();

    assert_eq!(error.code, ErrorCode::RevealFailed);
    assert!(error.message.contains("已不存在"));
    assert!(reveal.calls.borrow().is_empty());
}

#[test]
fn reveal_rejects_unknown_node_before_platform_call() {
    let temp = temp_root();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let cache = root.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let rule = rule_for("cache", &cache);

    let scans = ScanService::new();
    let report = scan_once(&scans, &rule);
    let reveal = FakeReveal::ok();

    let error = reveal_scan_node(
        &report,
        std::slice::from_ref(&rule),
        "cache#999",
        &LocalFs,
        &reveal,
    )
    .unwrap_err();

    assert_eq!(error.code, ErrorCode::RevealRejected);
    assert!(reveal.calls.borrow().is_empty());
}

#[test]
fn reveal_surfaces_platform_failure() {
    let temp = temp_root();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let cache = root.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let rule = rule_for("cache", &cache);

    let scans = ScanService::new();
    let report = scan_once(&scans, &rule);
    let reveal = FakeReveal::failing();

    let error = reveal_scan_node(
        &report,
        std::slice::from_ref(&rule),
        "cache",
        &LocalFs,
        &reveal,
    )
    .unwrap_err();

    assert_eq!(error.code, ErrorCode::RevealFailed);
    assert!(error.message.contains("未能打开访达"));
}

#[test]
fn reveals_retained_tree_paths_from_current_discovery() {
    use agent_disk_core::{discover_cleanable, scan_scope};
    use agent_disk_rules::{AppRootKind, ResolvedApp, ResolvedAppRoot, ResolvedScope};

    let temp = temp_root();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let app_dir = root.join("AppSupport");
    let sessions = app_dir.join("sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    let scope = ResolvedScope {
        apps: vec![ResolvedApp {
            id: "test-app".to_string(),
            name: "Test App".to_string(),
            category: "Test App".to_string(),
            enabled: true,
            bundle_ids: Vec::new(),
            app_names: Vec::new(),
            roots: vec![ResolvedAppRoot {
                id: "test-app:app-support".to_string(),
                app_id: "test-app".to_string(),
                kind: AppRootKind::Data,
                purpose: None,
                path: app_dir.clone(),
                display_path: app_dir.display().to_string(),
            }],
        }],
    };

    let scans = ScanService::new();
    let ticket = scans.begin_scan().unwrap();
    let report = scan_scope(&ticket.scan_id, &scope, &LocalFs, &ticket.cancel, |_| {});
    assert!(scans.finish_scan(&ticket.scan_id, report.clone()));
    let discovery = discover_cleanable(&scope, &LocalFs);
    let roots = scope
        .apps
        .iter()
        .flat_map(|app| app.roots.iter().cloned())
        .collect::<Vec<_>>();
    let retained = report
        .retained
        .iter()
        .find(|item| item.name == "sessions")
        .expect("sessions retained item");
    let reveal = FakeReveal::ok();

    reveal_retained_node(
        &report,
        &roots,
        &discovery.retained,
        &retained.path,
        &LocalFs,
        &reveal,
    )
    .unwrap();
    reveal_retained_node(
        &report,
        &roots,
        &discovery.retained,
        &retained.root_path,
        &LocalFs,
        &reveal,
    )
    .unwrap();

    assert_eq!(reveal.calls.borrow().as_slice(), &[sessions, app_dir]);
}
