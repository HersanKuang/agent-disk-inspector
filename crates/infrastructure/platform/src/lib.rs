use agent_disk_cleanup::{TrashCapability, TrashError, TrashPort, TrashedItem};
use agent_disk_core::{EntryKind, EntryMeta, FsPort};
use serde::Serialize;
#[cfg(target_os = "macos")]
use std::process::Command;
use std::{
    io,
    path::{Path, PathBuf},
};
use thiserror::Error;

/// 本地文件系统适配器：只实现只读元数据端口，不提供任何写入或删除方法。
#[derive(Debug, Clone, Default)]
pub struct LocalFs;

impl FsPort for LocalFs {
    fn symlink_metadata(&self, path: &Path) -> io::Result<EntryMeta> {
        let metadata = std::fs::symlink_metadata(path)?;
        Ok(entry_meta(&metadata))
    }

    fn read_dir(&self, path: &Path) -> io::Result<Vec<PathBuf>> {
        let mut children = Vec::new();
        for entry in std::fs::read_dir(path)? {
            children.push(entry?.path());
        }
        Ok(children)
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        std::fs::canonicalize(path)
    }

    fn read_prefix(&self, path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
        use std::io::Read;

        let file = std::fs::File::open(path)?;
        let mut buffer = Vec::with_capacity(max_bytes.min(4096));
        file.take(max_bytes as u64).read_to_end(&mut buffer)?;
        Ok(buffer)
    }
}

fn entry_meta(metadata: &std::fs::Metadata) -> EntryMeta {
    let file_type = metadata.file_type();
    let kind = if file_type.is_symlink() {
        EntryKind::Symlink
    } else if file_type.is_dir() {
        EntryKind::Directory
    } else if file_type.is_file() {
        EntryKind::File
    } else {
        EntryKind::Other
    };

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        EntryMeta {
            kind,
            len: metadata.len(),
            allocated_bytes: metadata.blocks().saturating_mul(512),
            modified: metadata.modified().ok(),
            nlink: metadata.nlink(),
            file_id: Some((metadata.dev(), metadata.ino())),
        }
    }

    #[cfg(not(unix))]
    {
        EntryMeta {
            kind,
            len: metadata.len(),
            allocated_bytes: metadata.len(),
            modified: metadata.modified().ok(),
            nlink: 1,
            file_id: None,
        }
    }
}

/// 系统废纸篓适配器：只支持移入废纸篓，不提供永久删除。
#[derive(Debug, Clone, Default)]
pub struct LocalTrash {
    trash_dir: Option<PathBuf>,
}

impl LocalTrash {
    pub fn new() -> Self {
        Self::default()
    }

    /// 测试或受控场景下指定废纸篓目录。
    pub fn with_dir(trash_dir: PathBuf) -> Self {
        Self {
            trash_dir: Some(trash_dir),
        }
    }

    fn resolve_trash_dir(&self) -> Option<PathBuf> {
        self.trash_dir.clone().or_else(default_trash_dir)
    }
}

#[cfg(target_os = "macos")]
fn default_trash_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join(".Trash"))
}

#[cfg(not(target_os = "macos"))]
fn default_trash_dir() -> Option<PathBuf> {
    None
}

impl TrashPort for LocalTrash {
    fn capability(&self) -> TrashCapability {
        match self.resolve_trash_dir() {
            Some(dir) if dir.is_dir() => TrashCapability {
                supported: true,
                detail: None,
            },
            Some(dir) => TrashCapability {
                supported: false,
                detail: Some(format!("trash directory is unavailable: {}", dir.display())),
            },
            None => TrashCapability {
                supported: false,
                detail: Some("system trash is not supported on this platform".to_string()),
            },
        }
    }

    fn move_to_trash(&self, path: &Path) -> Result<TrashedItem, TrashError> {
        let capability = self.capability();
        if !capability.supported {
            return Err(TrashError::Unavailable(
                capability
                    .detail
                    .unwrap_or_else(|| "system trash is unavailable".to_string()),
            ));
        }
        let Some(trash_dir) = self.resolve_trash_dir() else {
            return Err(TrashError::Unavailable(
                "system trash is unavailable".to_string(),
            ));
        };
        let Some(file_name) = path.file_name() else {
            return Err(TrashError::Unavailable(format!(
                "path has no file name: {}",
                path.display()
            )));
        };

        let mut destination = None;
        for attempt in 0..1000u32 {
            let mut name = file_name.to_os_string();
            if attempt > 0 {
                name.push(format!(" {}", attempt + 1));
            }
            let candidate = trash_dir.join(&name);
            if std::fs::symlink_metadata(&candidate).is_err() {
                destination = Some(candidate);
                break;
            }
        }
        let Some(destination) = destination else {
            return Err(TrashError::MoveFailed {
                source: io::Error::new(io::ErrorKind::AlreadyExists, "no available name in trash"),
            });
        };

        std::fs::rename(path, &destination).map_err(|source| TrashError::MoveFailed { source })?;
        Ok(TrashedItem {
            original_path: path.to_path_buf(),
            trashed_path: destination,
        })
    }
}

#[derive(Debug, Error)]
pub enum RevealError {
    #[error("revealing in Finder is only supported on macOS")]
    UnsupportedPlatform,
    #[error("failed to launch Finder for '{path}': {source}")]
    LaunchFailed {
        path: String,
        #[source]
        source: io::Error,
    },
    #[error("Finder exited with status {status} for '{path}'")]
    CommandFailed { path: String, status: String },
}

/// 访达定位端口：只负责在系统访达中显示已校验的路径，不执行任意命令。
pub trait RevealPort {
    fn reveal_in_finder(&self, path: &Path) -> Result<(), RevealError>;
}

/// 本地访达适配器：macOS 下通过 `open -R` 定位并选中目标。
#[derive(Debug, Clone, Copy, Default)]
pub struct LocalReveal;

impl LocalReveal {
    pub fn new() -> Self {
        Self
    }
}

impl RevealPort for LocalReveal {
    #[cfg(target_os = "macos")]
    fn reveal_in_finder(&self, path: &Path) -> Result<(), RevealError> {
        let status = Command::new("open")
            .arg("-R")
            .arg(path)
            .status()
            .map_err(|source| RevealError::LaunchFailed {
                path: path.display().to_string(),
                source,
            })?;
        if status.success() {
            Ok(())
        } else {
            Err(RevealError::CommandFailed {
                path: path.display().to_string(),
                status: status.to_string(),
            })
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn reveal_in_finder(&self, _path: &Path) -> Result<(), RevealError> {
        Err(RevealError::UnsupportedPlatform)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformCapabilities {
    pub os: String,
    pub arch: String,
    pub supports_trash: bool,
}

pub fn capabilities() -> PlatformCapabilities {
    PlatformCapabilities {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        supports_trash: LocalTrash::new().capability().supported,
    }
}

pub fn home_dir() -> Option<PathBuf> {
    dirs::home_dir()
}

pub fn app_config_dir(app_id: &str) -> Option<PathBuf> {
    dirs::config_dir().map(|directory| directory.join(app_id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_disk_core::scan_rules;
    use agent_disk_rules::{DeleteMode, ResolvedRule, RiskLevel};
    use std::sync::atomic::AtomicBool;

    #[test]
    fn config_dir_is_scoped_to_app_id() {
        let directory = app_config_dir("com.example.demo").unwrap();
        assert!(directory.ends_with("com.example.demo"));
    }

    #[test]
    fn local_fs_maps_metadata_without_following_symlinks() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("cache");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("one.bin");
        std::fs::write(&file, vec![1u8; 1024]).unwrap();

        #[cfg(unix)]
        let link = {
            let link = root.join("link.bin");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            link
        };

        let fs = LocalFs;
        let root_meta = fs.symlink_metadata(&root).unwrap();
        assert_eq!(root_meta.kind, EntryKind::Directory);

        let file_meta = fs.symlink_metadata(&file).unwrap();
        assert_eq!(file_meta.kind, EntryKind::File);
        assert_eq!(file_meta.len, 1024);
        assert!(file_meta.allocated_bytes >= file_meta.len);

        #[cfg(unix)]
        {
            let link_meta = fs.symlink_metadata(&link).unwrap();
            assert_eq!(link_meta.kind, EntryKind::Symlink);
        }

        let children = fs.read_dir(&root).unwrap();
        assert!(children.contains(&file));
        assert_eq!(
            fs.canonicalize(&root).unwrap(),
            std::fs::canonicalize(&root).unwrap()
        );
    }

    #[test]
    fn local_fs_scan_does_not_follow_symlinks() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("cache");
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("one.bin");
        std::fs::write(&file, vec![1u8; 1024]).unwrap();

        #[cfg(unix)]
        std::os::unix::fs::symlink(&file, root.join("link.bin")).unwrap();

        let rule = ResolvedRule {
            id: "cache".to_string(),
            app_id: "test".to_string(),
            name: "cache".to_string(),
            category: "test".to_string(),
            path: root.clone(),
            display_path: root.display().to_string(),
            risk: RiskLevel::Safe,
            enabled: true,
            default_selected: true,
            delete_mode: DeleteMode::Trash,
        };

        let report = scan_rules(
            "local-fs",
            &[rule],
            &LocalFs,
            &AtomicBool::new(false),
            |_| {},
        );

        assert_eq!(report.total_files, 1);
        assert_eq!(report.total_logical_bytes, 1024);
        #[cfg(unix)]
        assert_eq!(report.groups[0].symlink_count, 1);
        assert!(report.issues.is_empty());
    }

    #[test]
    fn trash_capability_is_consistent_with_platform_capabilities() {
        let capability = LocalTrash::new().capability();
        assert!(capability.supported || capability.detail.is_some());
        assert_eq!(capabilities().supports_trash, capability.supported);
    }

    #[test]
    fn local_trash_moves_items_and_avoids_name_collisions() {
        let temp = tempfile::tempdir().unwrap();
        let trash_dir = temp.path().join("Trash");
        std::fs::create_dir_all(&trash_dir).unwrap();
        let trash = LocalTrash::with_dir(trash_dir.clone());

        let source = temp.path().join("cache");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("file.bin"), b"data").unwrap();

        let moved = trash.move_to_trash(&source).unwrap();
        assert!(!source.exists());
        assert_eq!(moved.trashed_path, trash_dir.join("cache"));
        assert!(moved.trashed_path.join("file.bin").exists());

        let second = temp.path().join("cache");
        std::fs::create_dir_all(&second).unwrap();
        let moved_second = trash.move_to_trash(&second).unwrap();
        assert_eq!(moved_second.trashed_path, trash_dir.join("cache 2"));
        assert!(moved_second.trashed_path.is_dir());
    }
}
