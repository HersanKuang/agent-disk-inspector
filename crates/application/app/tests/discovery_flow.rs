use agent_disk_app::{
    CleanupScope, CleanupService, ScanAppConfidence, ScanService, detect_agent_apps,
    execute_stored_plan,
};
use agent_disk_core::{discover_cleanable, scan_rules};
use agent_disk_platform::{LocalFs, LocalTrash, home_dir};
use agent_disk_rules::{ResolvedScope, parse_scope, resolve_scope_with_home};
use std::{collections::HashSet, fs, path::Path};

fn temp_root() -> std::path::PathBuf {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    fs::canonicalize(dir.path()).unwrap()
}

fn write_bundle(root: &Path) {
    let contents = root.join("Applications/Codex.app/Contents");
    fs::create_dir_all(&contents).unwrap();
    fs::write(
        contents.join("Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.openai.codex</string>
<key>CFBundleName</key><string>Codex</string>
</dict></plist>"#,
    )
    .unwrap();
}

fn write_file(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

#[test]
fn curated_identity_roots_discover_and_clean_only_classified_junk() {
    let root = temp_root();
    write_bundle(&root);
    let caches = root.join("Library/Caches/com.openai.codex");
    write_file(&caches.join("Default/Cache/a.bin"), &[1u8; 4096]);
    write_file(&caches.join("Default/Cookies/token.db"), &[2u8; 4096]);
    write_file(&caches.join("Default/Preferences"), b"{}");
    write_file(&root.join(".codex/sessions/history.jsonl"), b"{}\n");
    write_file(&root.join(".codex/logs/agent.log"), b"log line\n");

    let parsed = parse_scope(
        r#"
        version = 3
        [[apps]]
        id = "codex"
        name = "Codex"
        bundle_ids = ["com.openai.codex"]
        app_names = ["Codex"]
        roots = [{ id = "dotdir", path = "~/.codex", kind = "data" }]
        "#,
    )
    .unwrap();
    let (scope, issues) = resolve_scope_with_home(&parsed, Some(&root));
    assert!(issues.is_empty(), "issues: {issues:?}");

    let detected = detect_agent_apps(&scope, &[root.join("Applications")], Some(&root));
    let codex = detected
        .iter()
        .find(|item| item.app.id == "codex")
        .expect("codex");
    let root_paths: HashSet<_> = codex
        .app
        .roots
        .iter()
        .map(|item| fs::canonicalize(&item.path).unwrap())
        .collect();
    assert!(root_paths.contains(&fs::canonicalize(&caches).unwrap()));
    assert!(root_paths.contains(&fs::canonicalize(root.join(".codex")).unwrap()));

    let selected = ResolvedScope {
        apps: vec![codex.app.clone()],
    };
    let discovery = discover_cleanable(&selected, &LocalFs);
    let ids: Vec<&str> = discovery
        .rules
        .iter()
        .map(|rule| rule.id.as_str())
        .collect();
    assert!(
        ids.contains(&"codex:caches:Default/Cache"),
        "cache container must be discovered recursively: {ids:?}"
    );
    assert!(
        ids.contains(&"codex:dotdir:logs"),
        "CLI log directory must be discovered: {ids:?}"
    );
    assert!(
        !ids.contains(&"codex:caches"),
        "whole cache root must not be selected when it contains a profile container"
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
            .any(|item| item.name == "sessions" && item.purpose == "会话数据")
    );

    let scans = ScanService::new();
    let ticket = scans.begin_scan().unwrap();
    let report = scan_rules(
        &ticket.scan_id,
        &discovery.rules,
        &LocalFs,
        &ticket.cancel,
        |_| {},
    );
    assert!(scans.finish_scan(&ticket.scan_id, report.clone()));

    let cleanup = CleanupService::new();
    let roots: Vec<_> = codex.app.roots.clone();
    let plan = cleanup
        .create_plan(
            &report,
            &CleanupScope {
                rules: &discovery.rules,
                roots: &roots,
                retained: &discovery.retained,
            },
            &["codex:dotdir:logs".to_string()],
            home_dir().as_deref(),
            &LocalFs,
        )
        .unwrap();
    assert_eq!(plan.items.len(), 1);

    let stored = cleanup.take_plan(&plan.plan_id).unwrap();
    let trash_dir = root.join("Trash");
    fs::create_dir_all(&trash_dir).unwrap();
    let result = execute_stored_plan(
        &stored,
        scans.report(&stored.plan.scan_id).as_ref(),
        &CleanupScope {
            rules: &discovery.rules,
            roots: &roots,
            retained: &discovery.retained,
        },
        home_dir().as_deref(),
        &LocalFs,
        &LocalTrash::with_dir(trash_dir.clone()),
    )
    .unwrap();
    assert_eq!(result.moved.len(), 1);
    assert!(result.failed.is_empty());
    assert!(!root.join(".codex/logs").exists());
    assert!(root.join(".codex/sessions/history.jsonl").exists());
    assert!(caches.join("Default/Cookies/token.db").exists());
    assert!(caches.join("Default/Cache/a.bin").exists());
}

#[test]
fn qianwen_home_residue_is_discovered_and_moved_to_trash() {
    let root = temp_root();
    let workspace = root.join("Qianwen/AgentWorkspaces/users/user_guest");
    write_file(&workspace.join("workspace.json"), b"{}");
    write_file(&workspace.join("default_workspace/.keep"), b"");

    let parsed = parse_scope(
        r#"
        version = 3
        [[apps]]
        id = "qianwen"
        name = "千问"
        app_names = ["Qianwen", "千问"]
        "#,
    )
    .unwrap();
    let (scope, issues) = resolve_scope_with_home(&parsed, Some(&root));
    assert!(issues.is_empty(), "issues: {issues:?}");

    let detected = detect_agent_apps(&scope, &[], Some(&root));
    let qianwen = detected
        .iter()
        .find(|item| item.app.id == "qianwen")
        .expect("qianwen");
    assert_eq!(qianwen.confidence, ScanAppConfidence::Curated);
    assert_eq!(qianwen.app.roots.len(), 1);
    assert_eq!(qianwen.app.roots[0].display_path, "~/Qianwen");

    let selected = ResolvedScope {
        apps: vec![qianwen.app.clone()],
    };
    let discovery = discover_cleanable(&selected, &LocalFs);
    assert_eq!(discovery.rules.len(), 1);
    let rule = &discovery.rules[0];
    assert_eq!(rule.id, "qianwen:home-dir");
    assert_eq!(rule.path, root.join("Qianwen"));

    let scans = ScanService::new();
    let ticket = scans.begin_scan().unwrap();
    let report = scan_rules(
        &ticket.scan_id,
        &discovery.rules,
        &LocalFs,
        &ticket.cancel,
        |_| {},
    );
    assert!(scans.finish_scan(&ticket.scan_id, report.clone()));

    let cleanup = CleanupService::new();
    let roots = qianwen.app.roots.clone();
    let plan = cleanup
        .create_plan(
            &report,
            &CleanupScope {
                rules: &discovery.rules,
                roots: &roots,
                retained: &discovery.retained,
            },
            &["qianwen:home-dir".to_string()],
            Some(&root),
            &LocalFs,
        )
        .unwrap();
    assert_eq!(plan.items.len(), 1);

    let stored = cleanup.take_plan(&plan.plan_id).unwrap();
    let trash_dir = root.join("Trash");
    fs::create_dir_all(&trash_dir).unwrap();
    let result = execute_stored_plan(
        &stored,
        scans.report(&stored.plan.scan_id).as_ref(),
        &CleanupScope {
            rules: &discovery.rules,
            roots: &roots,
            retained: &discovery.retained,
        },
        Some(&root),
        &LocalFs,
        &LocalTrash::with_dir(trash_dir.clone()),
    )
    .unwrap();
    assert_eq!(result.moved.len(), 1);
    assert!(result.failed.is_empty());
    assert!(!root.join("Qianwen").exists());
}

#[test]
fn documents_agent_residue_is_discovered_and_moved_to_trash() {
    let root = temp_root();
    let workspace = root.join("Documents/Zz-Demo/default");
    write_file(&workspace.join("state.json"), b"{}");

    let parsed = parse_scope(
        r#"
        version = 3
        [[apps]]
        id = "zz-demo"
        name = "Zz Demo"
        app_names = ["Zz Demo"]
        "#,
    )
    .unwrap();
    let (scope, issues) = resolve_scope_with_home(&parsed, Some(&root));
    assert!(issues.is_empty(), "issues: {issues:?}");

    let detected = detect_agent_apps(&scope, &[], Some(&root));
    let demo = detected
        .iter()
        .find(|item| item.app.id == "zz-demo")
        .expect("zz-demo");
    assert_eq!(demo.confidence, ScanAppConfidence::Curated);
    assert_eq!(demo.app.roots.len(), 1);
    assert_eq!(demo.app.roots[0].display_path, "~/Documents/Zz-Demo");

    let selected = ResolvedScope {
        apps: vec![demo.app.clone()],
    };
    let discovery = discover_cleanable(&selected, &LocalFs);
    assert_eq!(discovery.rules.len(), 1);
    let rule = &discovery.rules[0];
    assert_eq!(rule.id, "zz-demo:documents-dir");
    assert_eq!(rule.path, root.join("Documents/Zz-Demo"));

    let scans = ScanService::new();
    let ticket = scans.begin_scan().unwrap();
    let report = scan_rules(
        &ticket.scan_id,
        &discovery.rules,
        &LocalFs,
        &ticket.cancel,
        |_| {},
    );
    assert!(scans.finish_scan(&ticket.scan_id, report.clone()));

    let cleanup = CleanupService::new();
    let roots = demo.app.roots.clone();
    let plan = cleanup
        .create_plan(
            &report,
            &CleanupScope {
                rules: &discovery.rules,
                roots: &roots,
                retained: &discovery.retained,
            },
            &["zz-demo:documents-dir".to_string()],
            Some(&root),
            &LocalFs,
        )
        .unwrap();
    assert_eq!(plan.items.len(), 1);

    let stored = cleanup.take_plan(&plan.plan_id).unwrap();
    let trash_dir = root.join("Trash");
    fs::create_dir_all(&trash_dir).unwrap();
    let result = execute_stored_plan(
        &stored,
        scans.report(&stored.plan.scan_id).as_ref(),
        &CleanupScope {
            rules: &discovery.rules,
            roots: &roots,
            retained: &discovery.retained,
        },
        Some(&root),
        &LocalFs,
        &LocalTrash::with_dir(trash_dir.clone()),
    )
    .unwrap();
    assert_eq!(result.moved.len(), 1);
    assert!(result.failed.is_empty());
    assert!(!root.join("Documents/Zz-Demo").exists());
}
