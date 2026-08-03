use agent_disk_app::{
    CleanupHistoryStore, CleanupScope, CleanupService, ScanService, execute_stored_plan,
};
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

#[test]
fn executed_cleanup_is_recorded_in_local_history() {
    let temp = temp_root();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let cache = root.join("cache");
    std::fs::create_dir_all(cache.join("nested")).unwrap();
    std::fs::write(cache.join("nested/file.bin"), vec![0u8; 4096]).unwrap();
    let trash_dir = root.join("Trash");
    std::fs::create_dir_all(&trash_dir).unwrap();
    let rule = rule_for("cache", &cache);

    let scans = ScanService::new();
    let ticket = scans.begin_scan().unwrap();
    let report = scan_rules(
        &ticket.scan_id,
        std::slice::from_ref(&rule),
        &LocalFs,
        &ticket.cancel,
        |_| {},
    );
    assert!(scans.finish_scan(&ticket.scan_id, report.clone()));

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
    let current_report = scans.report(&stored.plan.scan_id);
    let trash = LocalTrash::with_dir(trash_dir);
    let result = execute_stored_plan(
        &stored,
        current_report.as_ref(),
        &rules_scope(std::slice::from_ref(&rule)),
        home_dir().as_deref(),
        &LocalFs,
        &trash,
    )
    .unwrap();

    let history_path = root.join("AppConfig/cleanup-history.jsonl");
    let history = CleanupHistoryStore::with_path(history_path.clone());
    assert!(history.list().unwrap().is_empty());

    history.record(&stored.plan, &result).unwrap();

    let entries = history.list().unwrap();
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.id, plan.plan_id);
    assert_eq!(entry.moved_count, 1);
    assert_eq!(entry.failed_count, 0);
    assert_eq!(entry.total_moved_bytes, result.total_moved_bytes);
    assert_eq!(entry.items.len(), 1);
    assert_eq!(entry.items[0].name, "cache");
    assert_eq!(entry.items[0].bytes, result.total_moved_bytes);

    let raw = std::fs::read_to_string(&history_path).unwrap();
    assert!(raw.contains(&plan.plan_id));
    assert!(!raw.contains(cache.to_str().unwrap()));
}
