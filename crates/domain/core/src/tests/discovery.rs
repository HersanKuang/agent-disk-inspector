use super::FakeFs;
use crate::*;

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
        retained.contains(&("secret.bin", "登录凭据与密钥", RetainedKind::File)),
        "隐藏目录内的文件也应完整进入保留项树"
    );
}

#[test]
fn records_all_nested_unknown_directories_and_files() {
    let mut fs = FakeFs::default();
    fs.dir("/data");
    fs.dir("/data/chats");
    for day in [
        "2026-11-04",
        "2026-11-10",
        "2026-12-14",
        "2026-12-26",
        "2026-12-30",
        "2026-12-31",
        "2027-01-01",
    ] {
        fs.dir(&format!("/data/chats/{day}"));
        fs.dir(&format!("/data/chats/{day}/new-chat"));
        fs.file(&format!("/data/chats/{day}/new-chat/message.txt"), 10, 4096);
        fs.child("/data/chats", &format!("/data/chats/{day}"));
        fs.child(
            &format!("/data/chats/{day}"),
            &format!("/data/chats/{day}/new-chat"),
        );
        fs.child(
            &format!("/data/chats/{day}/new-chat"),
            &format!("/data/chats/{day}/new-chat/message.txt"),
        );
    }
    fs.file("/data/chats/2027-01-01/.DS_Store", 10, 4096);
    fs.child("/data", "/data/chats");
    fs.child("/data/chats/2027-01-01", "/data/chats/2027-01-01/.DS_Store");

    let scope = discovery_scope();
    let discovery = discover_cleanable(&scope, &fs);

    for day in [
        "2026-11-04",
        "2026-11-10",
        "2026-12-14",
        "2026-12-26",
        "2026-12-30",
        "2026-12-31",
        "2027-01-01",
    ] {
        let relative = format!("chats/{day}");
        let directory = discovery
            .retained
            .iter()
            .find(|item| item.id == format!("demo:data:{relative}"))
            .unwrap_or_else(|| panic!("missing retained directory {relative}"));
        assert_eq!(directory.kind, RetainedKind::Directory);
        assert_eq!(directory.purpose, "未识别目录");
        let nested_file = discovery
            .retained
            .iter()
            .find(|item| item.id == format!("demo:data:{relative}/new-chat/message.txt"))
            .unwrap_or_else(|| panic!("missing retained file under {relative}"));
        assert_eq!(nested_file.kind, RetainedKind::File);
        assert_eq!(nested_file.purpose, "未识别文件");
    }

    let report = scan_scope("nested-scan", &scope, &fs, &AtomicBool::new(false), |_| {});
    let measured = report
        .retained
        .iter()
        .find(|item| item.id == "demo:data:chats/2027-01-01")
        .expect("measured nested directory");
    assert_eq!(measured.allocated_bytes, 8192);
    assert_eq!(measured.file_count, 2);
    let measured_day = report
        .retained
        .iter()
        .find(|item| item.id == "demo:data:chats/2026-11-04")
        .expect("measured date directory");
    assert_eq!(measured_day.allocated_bytes, 4096);
    assert_eq!(measured_day.file_count, 1);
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
        },
    );
    assert!(shallow.rules.is_empty());

    let budgeted = discover_cleanable_with_limits(
        &scope,
        &fs,
        DiscoveryLimits {
            max_depth: 12,
            max_entries: 1,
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
