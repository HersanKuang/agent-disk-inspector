//! 路径安全策略：规则解析、扫描与未来清理计划共享的路径边界判断。

use std::path::{Component, Path, PathBuf};

const PROTECTED_ROOTS: &[&str] = &[
    "/",
    "/System",
    "/Library",
    "/Applications",
    "/usr",
    "/bin",
    "/sbin",
    "/etc",
    "/private",
    "/var",
    "/dev",
    "/Volumes",
];

/// 主目录下整体受保护的个人目录；命中这些目录及其所有子目录。
/// 文稿目录（`~/Documents`）本身仍受保护，但其下按应用身份推导的数据目录允许扫描。
const PROTECTED_HOME_TREES: &[&str] = &[
    "Desktop",
    "Downloads",
    "Pictures",
    "Movies",
    "Music",
    "Applications",
];

/// 词法规范化路径：移除 `.` 并折叠 `..`，不访问文件系统。
pub fn normalize_lexically(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();

    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }

    normalized
}

/// 判断路径是否落在主目录内的受保护位置。
/// `~/Library`、`~/Library/Caches` 与 `~/Documents` 本身受保护，但其下具体应用目录允许扫描；
/// 桌面、下载、图片等个人目录连同其子目录一并受保护。
/// 适用于已确认位于主目录内的路径，不重复检查系统根。
pub fn is_protected_home_path(path: &Path, home: &Path) -> bool {
    if path == home || path.parent().is_none() {
        return true;
    }
    PROTECTED_HOME_TREES
        .iter()
        .any(|name| path.starts_with(home.join(name)))
        || path == home.join("Library")
        || path == home.join("Library/Caches")
        || path == home.join("Documents")
}

/// 判断路径是否落在受保护范围内。
/// 调用方应对词法规范化后的路径与 canonicalize 后的路径各检查一次。
pub fn is_protected_path(path: &Path, home: &Path) -> bool {
    if path == home || path.parent().is_none() {
        return true;
    }

    let protected_root = PROTECTED_ROOTS.iter().any(|root| {
        let root = Path::new(root);
        path == root || (root != Path::new("/") && path.starts_with(root))
    });
    protected_root || is_protected_home_path(path, home)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_home_and_system_roots() {
        let home = Path::new("/Users/example");
        assert!(is_protected_path(home, home));
        assert!(is_protected_path(Path::new("/"), home));
        assert!(is_protected_path(Path::new("/System"), home));
        assert!(is_protected_path(Path::new("/System/Library"), home));
        assert!(is_protected_path(&home.join("Library/Caches"), home));
        assert!(is_protected_path(&home.join("Documents"), home));
        assert!(is_protected_path(&home.join("Library"), home));
        assert!(!is_protected_path(&home.join("Library/Caches/demo"), home));
        assert!(!is_protected_path(
            &home.join("Library/Application Support/Demo/cache"),
            home
        ));
    }

    #[test]
    fn protects_personal_home_subtrees_including_descendants() {
        let home = Path::new("/Users/example");
        for entry in [
            "Desktop/CodexCache",
            "Downloads/Demo/cache",
            "Pictures/Library",
            "Movies/Agent",
            "Music/Agent",
            "Applications/Demo.app",
        ] {
            assert!(
                is_protected_path(&home.join(entry), home),
                "expected protected: {entry}"
            );
            assert!(
                is_protected_home_path(&home.join(entry), home),
                "expected protected home path: {entry}"
            );
        }
        assert!(!is_protected_home_path(
            &home.join("Library/Caches/demo"),
            home
        ));
        assert!(!is_protected_home_path(
            &home.join("Library/Application Support/Demo"),
            home
        ));
        assert!(!is_protected_home_path(&home.join(".codex"), home));
        assert!(is_protected_home_path(&home.join("Documents"), home));
        assert!(is_protected_path(&home.join("Documents"), home));
        assert!(!is_protected_home_path(&home.join("Documents/Codex"), home));
        assert!(!is_protected_path(
            &home.join("Documents/Codex/cache"),
            home
        ));
        assert!(is_protected_home_path(home, home));
    }

    #[test]
    fn normalizes_parent_and_current_components() {
        let normalized =
            normalize_lexically(Path::new("/Users/example/./Library/../Library/Caches/demo"));
        assert_eq!(normalized, Path::new("/Users/example/Library/Caches/demo"));
    }
}
