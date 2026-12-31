use super::*;

mod discovery;
mod scan;

#[derive(Default)]
struct FakeFs {
    entries: HashMap<PathBuf, EntryMeta>,
    children: HashMap<PathBuf, Vec<PathBuf>>,
    canonical: HashMap<PathBuf, PathBuf>,
    unreadable: HashSet<PathBuf>,
    contents: HashMap<PathBuf, Vec<u8>>,
}

impl FakeFs {
    fn dir(&mut self, path: &str) {
        self.entries
            .insert(PathBuf::from(path), meta(EntryKind::Directory, 0, 0, None));
    }

    fn file(&mut self, path: &str, len: u64, allocated: u64) {
        self.entries.insert(
            PathBuf::from(path),
            meta(EntryKind::File, len, allocated, None),
        );
    }

    fn file_with_content(&mut self, path: &str, content: &[u8]) {
        self.file(path, content.len() as u64, 4096);
        self.contents.insert(PathBuf::from(path), content.to_vec());
    }

    fn symlink(&mut self, path: &str) {
        self.entries
            .insert(PathBuf::from(path), meta(EntryKind::Symlink, 0, 0, None));
    }

    fn hardlink(&mut self, path: &str, file_id: FileId, len: u64, allocated: u64) {
        let mut entry = meta(EntryKind::File, len, allocated, Some(file_id));
        entry.nlink = 2;
        self.entries.insert(PathBuf::from(path), entry);
    }

    fn child(&mut self, parent: &str, child: &str) {
        self.children
            .entry(PathBuf::from(parent))
            .or_default()
            .push(PathBuf::from(child));
    }

    fn unreadable(&mut self, path: &str) {
        self.unreadable.insert(PathBuf::from(path));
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

    fn read_dir(&self, path: &Path) -> io::Result<Vec<PathBuf>> {
        if self.unreadable.contains(path) {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"));
        }
        Ok(self.children.get(path).cloned().unwrap_or_default())
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        Ok(self
            .canonical
            .get(path)
            .cloned()
            .unwrap_or_else(|| path.to_path_buf()))
    }

    fn read_prefix(&self, path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
        let bytes = self.contents.get(path).cloned().unwrap_or_default();
        Ok(bytes.into_iter().take(max_bytes).collect())
    }
}

fn meta(kind: EntryKind, len: u64, allocated: u64, file_id: Option<FileId>) -> EntryMeta {
    EntryMeta {
        kind,
        len,
        allocated_bytes: allocated,
        modified: None,
        nlink: 1,
        file_id,
    }
}
