use agent_disk_app::{CleanupScope, CleanupService, ErrorCode, ScanService, execute_stored_plan};
use agent_disk_core::scan_rules;
use agent_disk_platform::{LocalFs, LocalTrash, home_dir};
use agent_disk_rules::{DeleteMode, ResolvedRule, RiskLevel};
use std::path::Path;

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

fn rules_scope(rules: &[ResolvedRule]) -> CleanupScope<'_> {
    CleanupScope {
        rules,
        roots: &[],
        retained: &[],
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

#[test]
fn scan_plan_and_execute_moves_files_to_trash_end_to_end() {
    let temp = temp_root();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let cache = root.join("cache");
    std::fs::create_dir_all(cache.join("nested")).unwrap();
    std::fs::write(cache.join("nested/file.bin"), vec![0u8; 4096]).unwrap();
    let trash_dir = root.join("Trash");
    std::fs::create_dir_all(&trash_dir).unwrap();
    let rule = rule_for("cache", &cache);

    let scans = ScanService::new();
    let report = scan_once(&scans, &rule);

    let cleanup = CleanupService::new();
    let plan = cleanup
        .create_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache".to_string()],
            home_dir().as_deref(),
            &LocalFs,
        )
        .unwrap();
    assert_eq!(plan.items.len(), 1);

    let stored = cleanup.take_plan(&plan.plan_id).unwrap();
    let current_report = scans.report(&stored.plan.scan_id);
    let trash = LocalTrash::with_dir(trash_dir.clone());
    let result = execute_stored_plan(
        &stored,
        current_report.as_ref(),
        &rules_scope(std::slice::from_ref(&rule)),
        home_dir().as_deref(),
        &LocalFs,
        &trash,
    )
    .unwrap();

    assert_eq!(result.moved.len(), 1);
    assert!(result.failed.is_empty());
    assert!(result.total_moved_bytes > 0);
    assert!(!cache.exists());
    assert!(trash_dir.join("cache/nested/file.bin").exists());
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

#[test]
fn child_target_cleanup_moves_only_selected_entry_to_trash() {
    let temp = temp_root();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let cache = root.join("cache");
    std::fs::create_dir_all(cache.join("nested")).unwrap();
    std::fs::write(cache.join("nested/drop.bin"), vec![0u8; 4096]).unwrap();
    std::fs::write(cache.join("nested/keep.bin"), vec![0u8; 4096]).unwrap();
    let trash_dir = root.join("Trash");
    std::fs::create_dir_all(&trash_dir).unwrap();
    let rule = rule_for("cache", &cache);

    let scans = ScanService::new();
    let report = scan_once(&scans, &rule);
    let drop_node = find_node(&report.groups[0].tree, "drop.bin").expect("drop.bin node");
    assert_ne!(drop_node.id, "cache");

    let cleanup = CleanupService::new();
    let plan = cleanup
        .create_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            std::slice::from_ref(&drop_node.id),
            home_dir().as_deref(),
            &LocalFs,
        )
        .unwrap();
    assert_eq!(plan.items.len(), 1);
    assert_eq!(plan.items[0].target_id, drop_node.id);
    assert_eq!(plan.items[0].path, drop_node.path);

    let stored = cleanup.take_plan(&plan.plan_id).unwrap();
    let current_report = scans.report(&stored.plan.scan_id);
    let trash = LocalTrash::with_dir(trash_dir.clone());
    let result = execute_stored_plan(
        &stored,
        current_report.as_ref(),
        &rules_scope(std::slice::from_ref(&rule)),
        home_dir().as_deref(),
        &LocalFs,
        &trash,
    )
    .unwrap();

    assert_eq!(result.moved.len(), 1);
    assert!(result.failed.is_empty());
    assert!(!cache.join("nested/drop.bin").exists());
    assert!(cache.join("nested/keep.bin").exists());
    assert!(trash_dir.join("drop.bin").exists());
}

#[test]
fn execution_rejects_target_replaced_by_symlink() {
    let temp = temp_root();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let cache = root.join("cache");
    let elsewhere = root.join("elsewhere");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("file.bin"), vec![0u8; 1024]).unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    let trash_dir = root.join("Trash");
    std::fs::create_dir_all(&trash_dir).unwrap();
    let rule = rule_for("cache", &cache);

    let scans = ScanService::new();
    let report = scan_once(&scans, &rule);
    let cleanup = CleanupService::new();
    let plan = cleanup
        .create_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache".to_string()],
            home_dir().as_deref(),
            &LocalFs,
        )
        .unwrap();

    std::fs::rename(&cache, elsewhere.join("cache")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(elsewhere.join("cache"), &cache).unwrap();
    #[cfg(not(unix))]
    {
        return;
    }

    let stored = cleanup.take_plan(&plan.plan_id).unwrap();
    let current_report = scans.report(&stored.plan.scan_id);
    let trash = LocalTrash::with_dir(trash_dir.clone());
    let error = execute_stored_plan(
        &stored,
        current_report.as_ref(),
        &rules_scope(std::slice::from_ref(&rule)),
        home_dir().as_deref(),
        &LocalFs,
        &trash,
    )
    .unwrap_err();

    assert_eq!(error.code, ErrorCode::CleanupRejected);
    assert!(elsewhere.join("cache/file.bin").exists());
    assert!(!trash_dir.join("cache").exists());
}

#[test]
fn plan_is_single_use_and_requires_valid_scan_report() {
    let temp = temp_root();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let cache = root.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let rule = rule_for("cache", &cache);

    let scans = ScanService::new();
    let report = scan_once(&scans, &rule);
    let cleanup = CleanupService::new();
    let plan = cleanup
        .create_plan(
            &report,
            &rules_scope(std::slice::from_ref(&rule)),
            &["cache".to_string()],
            home_dir().as_deref(),
            &LocalFs,
        )
        .unwrap();

    let stored = cleanup.take_plan(&plan.plan_id).unwrap();
    let error = execute_stored_plan(
        &stored,
        None,
        &rules_scope(std::slice::from_ref(&rule)),
        home_dir().as_deref(),
        &LocalFs,
        &LocalTrash::with_dir(root.join("Trash")),
    )
    .unwrap_err();
    assert_eq!(error.code, ErrorCode::ScanNotFound);
    assert_eq!(
        cleanup.take_plan(&plan.plan_id).unwrap_err().code,
        ErrorCode::CleanupNotFound
    );
}

#[test]
fn scope_discovery_drives_scan_and_cleanup_with_backend_revalidation() {
    use agent_disk_core::{discover_cleanable, scan_scope};
    use agent_disk_rules::{AppRootKind, ResolvedApp, ResolvedAppRoot, ResolvedScope};

    let temp = temp_root();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let app_dir = root.join("AppSupport");
    let cache = app_dir.join("gecko_cache");
    let sessions = app_dir.join("sessions");
    std::fs::create_dir_all(cache.join("nested")).unwrap();
    std::fs::write(cache.join("nested/file.bin"), vec![0u8; 4096]).unwrap();
    std::fs::create_dir_all(&sessions).unwrap();
    std::fs::write(sessions.join("keep.bin"), vec![0u8; 1024]).unwrap();
    let trash_dir = root.join("Trash");
    std::fs::create_dir_all(&trash_dir).unwrap();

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
    assert_eq!(report.groups.len(), 1);
    assert_eq!(report.groups[0].name, "Test App Web 资源缓存");
    assert!(report.retained.iter().any(|item| item.name == "sessions"));

    let discovery = discover_cleanable(&scope, &LocalFs);
    assert_eq!(discovery.rules.len(), 1);
    assert!(
        discovery
            .retained
            .iter()
            .any(|item| item.id == "test-app:app-support:sessions")
    );
    let roots = scope
        .apps
        .iter()
        .flat_map(|app| app.roots.iter().cloned())
        .collect::<Vec<_>>();
    let cleanup_scope = CleanupScope {
        rules: &discovery.rules,
        roots: &roots,
        retained: &discovery.retained,
    };
    let cleanup = CleanupService::new();
    let trash = LocalTrash::with_dir(trash_dir.clone());

    let retained_plan = cleanup
        .create_plan(
            &report,
            &cleanup_scope,
            &["test-app:app-support:sessions".to_string()],
            home_dir().as_deref(),
            &LocalFs,
        )
        .unwrap();
    assert_eq!(retained_plan.items.len(), 1);
    assert_eq!(retained_plan.items[0].risk, RiskLevel::Review);
    assert!(retained_plan.items[0].expected_allocated_bytes > 0);
    let stored = cleanup.take_plan(&retained_plan.plan_id).unwrap();
    let current_report = scans.report(&stored.plan.scan_id);
    let retained_result = execute_stored_plan(
        &stored,
        current_report.as_ref(),
        &cleanup_scope,
        home_dir().as_deref(),
        &LocalFs,
        &trash,
    )
    .unwrap();
    assert_eq!(retained_result.moved.len(), 1);
    assert!(!sessions.exists());
    assert!(cache.exists());
    assert!(trash_dir.join("sessions/keep.bin").exists());

    let plan = cleanup
        .create_plan(
            &report,
            &cleanup_scope,
            std::slice::from_ref(&report.groups[0].id),
            home_dir().as_deref(),
            &LocalFs,
        )
        .unwrap();
    let stored = cleanup.take_plan(&plan.plan_id).unwrap();
    let current_report = scans.report(&stored.plan.scan_id);
    let result = execute_stored_plan(
        &stored,
        current_report.as_ref(),
        &cleanup_scope,
        home_dir().as_deref(),
        &LocalFs,
        &trash,
    )
    .unwrap();

    assert_eq!(result.moved.len(), 1);
    assert!(result.failed.is_empty());
    assert!(!cache.exists());
    assert!(trash_dir.join("gecko_cache/nested/file.bin").exists());
}
