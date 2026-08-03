use agent_disk_app::{ScanService, ScanTrendStore};
use agent_disk_core::scan_rules;
use agent_disk_platform::LocalFs;
use agent_disk_rules::{DeleteMode, ResolvedRule, RiskLevel};
use std::path::Path;

fn temp_root() -> tempfile::TempDir {
    tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap()
}

fn rule_for(id: &str, path: &Path) -> ResolvedRule {
    ResolvedRule {
        id: id.to_string(),
        app_id: "test-app".to_string(),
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

#[test]
fn completed_scan_is_recorded_in_local_trends() {
    let temp = temp_root();
    let root = std::fs::canonicalize(temp.path()).unwrap();
    let cache = root.join("cache");
    std::fs::create_dir_all(cache.join("nested")).unwrap();
    std::fs::write(cache.join("nested/file.bin"), vec![0u8; 4096]).unwrap();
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
    assert!(!report.cancelled);
    assert!(scans.finish_scan(&ticket.scan_id, report.clone()));

    let trend_path = root.join("AppConfig/scan-trends.jsonl");
    let trends = ScanTrendStore::with_path(trend_path.clone());
    assert!(trends.list().unwrap().is_empty());

    assert!(trends.record_report(&report).unwrap());

    let entries = trends.list().unwrap();
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.id, ticket.scan_id);
    assert_eq!(entry.total_bytes, report.total_allocated_bytes);
    assert_eq!(entry.cleanable_bytes, report.total_allocated_bytes);
    assert_eq!(entry.retained_bytes, 0);
    assert_eq!(entry.apps.len(), 1);
    assert_eq!(entry.apps[0].app_id, "test-app");
    assert_eq!(entry.apps[0].bytes, report.total_allocated_bytes);

    let raw = std::fs::read_to_string(&trend_path).unwrap();
    assert!(raw.contains(&ticket.scan_id));
    assert!(!raw.contains(cache.to_str().unwrap()));
}
