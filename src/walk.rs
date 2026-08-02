//! Breadth-first traversal of a directory tree.
//!
//! Entries are read with `std::fs::read_dir` and inspected through
//! `symlink_metadata`, so symbolic links are never followed. Every regular
//! file contributes its device, inode and link count. Directories that cannot
//! be read are counted and skipped instead of aborting the run.

use std::collections::VecDeque;
use std::fs::{self, Metadata};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// A regular file discovered during the walk.
#[derive(Debug, Clone)]
pub struct FileEntry {
    pub path: PathBuf,
    pub dev: u64,
    pub ino: u64,
    pub nlink: u64,
    pub size: u64,
}

/// Counters gathered while the walker runs.
#[derive(Debug, Default, Clone)]
pub struct WalkStats {
    pub dirs_visited: u64,
    pub files_seen: u64,
    pub symlinks_skipped: u64,
    pub errors: u64,
}

/// Walk `root` breadth first, descending at most `max_depth` levels.
///
/// The root itself sits at depth zero. Returned entries are sorted by path so
/// that two runs over an unchanged tree produce byte-identical reports.
pub fn walk(root: &Path, max_depth: usize) -> (Vec<FileEntry>, WalkStats) {
    let mut entries = Vec::new();
    let mut stats = WalkStats::default();
    let mut queue: VecDeque<(PathBuf, usize)> = VecDeque::new();
    queue.push_back((root.to_path_buf(), 0));

    while let Some((dir, depth)) = queue.pop_front() {
        let reader = match fs::read_dir(&dir) {
            Ok(reader) => reader,
            Err(_) => {
                stats.errors += 1;
                continue;
            }
        };
        stats.dirs_visited += 1;

        for item in reader {
            let item = match item {
                Ok(item) => item,
                Err(_) => {
                    stats.errors += 1;
                    continue;
                }
            };
            let path = item.path();
            let meta = match fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(_) => {
                    stats.errors += 1;
                    continue;
                }
            };
            let file_type = meta.file_type();
            if file_type.is_symlink() {
                stats.symlinks_skipped += 1;
            } else if file_type.is_dir() {
                if depth < max_depth {
                    queue.push_back((path, depth + 1));
                }
            } else if file_type.is_file() {
                stats.files_seen += 1;
                entries.push(entry_from(path, &meta));
            }
        }
    }

    entries.sort_by(|left, right| left.path.cmp(&right.path));
    (entries, stats)
}

fn entry_from(path: PathBuf, meta: &Metadata) -> FileEntry {
    FileEntry {
        path,
        dev: meta.dev(),
        ino: meta.ino(),
        nlink: meta.nlink(),
        size: meta.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch(tag: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("inodescan-{tag}-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&dir).expect("scratch directory");
        dir
    }

    #[test]
    fn finds_nested_regular_files() {
        let root = scratch("nested");
        fs::create_dir_all(root.join("inner")).expect("inner");
        fs::write(root.join("a.txt"), b"a").expect("a");
        fs::write(root.join("inner/b.txt"), b"b").expect("b");

        let (entries, stats) = walk(&root, 8);
        assert_eq!(entries.len(), 2);
        assert_eq!(stats.dirs_visited, 2);
        assert_eq!(stats.files_seen, 2);
        fs::remove_dir_all(&root).expect("cleanup");
    }

    #[test]
    fn honours_max_depth() {
        let root = scratch("depth");
        fs::create_dir_all(root.join("one/two")).expect("nested");
        fs::write(root.join("one/two/deep.txt"), b"x").expect("deep");

        let (entries, _) = walk(&root, 1);
        assert!(entries.is_empty());
        fs::remove_dir_all(&root).expect("cleanup");
    }
}
