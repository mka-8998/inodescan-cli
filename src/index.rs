//! Grouping of walked files by inode and rendering of the scan report.
//!
//! Two paths share a group when the kernel reports the same device and inode
//! pair for both. The link count comes from the file metadata and can exceed
//! the number of paths observed below the scan root, because the remaining
//! names may live outside the tree.

use crate::walk::{FileEntry, WalkStats};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Paths that resolve to a single inode.
#[derive(Debug, Clone)]
pub struct LinkGroup {
    pub dev: u64,
    pub ino: u64,
    pub nlink: u64,
    pub size: u64,
    pub paths: Vec<String>,
}

impl LinkGroup {
    /// Bytes reachable through every extra name of this inode.
    ///
    /// Hard links do not duplicate content on disk; the figure is the size a
    /// copy-based tool would materialise if it expanded the group into
    /// independent files.
    pub fn shared_extent(&self) -> u64 {
        if self.paths.len() > 1 {
            self.size * (self.paths.len() as u64 - 1)
        } else {
            0
        }
    }
}

/// Inode table keyed by the `(device, inode)` pair.
#[derive(Debug, Default)]
pub struct Index {
    groups: BTreeMap<(u64, u64), LinkGroup>,
}

impl Index {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record one file, creating its group on first sight.
    pub fn insert(&mut self, entry: &FileEntry) {
        let key = (entry.dev, entry.ino);
        let group = self.groups.entry(key).or_insert_with(|| LinkGroup {
            dev: entry.dev,
            ino: entry.ino,
            nlink: entry.nlink,
            size: entry.size,
            paths: Vec::new(),
        });
        group.nlink = group.nlink.max(entry.nlink);
        group.size = group.size.max(entry.size);
        group.paths.push(entry.path.display().to_string());
    }

    /// Groups whose link count reaches `min_links` and that were seen at least
    /// twice below the scan root, ordered by link count and then by inode.
    pub fn groups(&self, min_links: u64) -> Vec<&LinkGroup> {
        let mut selected: Vec<&LinkGroup> = self
            .groups
            .values()
            .filter(|group| group.nlink >= min_links && group.paths.len() > 1)
            .collect();
        selected.sort_by(|left, right| {
            right
                .nlink
                .cmp(&left.nlink)
                .then(left.dev.cmp(&right.dev))
                .then(left.ino.cmp(&right.ino))
        });
        selected
    }
}

/// Render the report as plain text or as a single JSON object.
pub fn render(groups: &[&LinkGroup], stats: &WalkStats, total_files: usize, json: bool) -> String {
    let mut out = String::new();
    if json {
        render_json(&mut out, groups, stats, total_files);
    } else {
        render_text(&mut out, groups, stats, total_files);
    }
    out
}

fn render_text(out: &mut String, groups: &[&LinkGroup], stats: &WalkStats, total_files: usize) {
    let _ = writeln!(
        out,
        "scanned {total_files} files in {} directories ({} errors)",
        stats.dirs_visited, stats.errors
    );
    let _ = writeln!(out, "shared inodes: {}", groups.len());
    for group in groups {
        let _ = writeln!(
            out,
            "\ndev {} ino {} links {} size {}",
            group.dev, group.ino, group.nlink, group.size
        );
        for path in &group.paths {
            let _ = writeln!(out, "  {path}");
        }
    }
}

fn render_json(out: &mut String, groups: &[&LinkGroup], stats: &WalkStats, total_files: usize) {
    let _ = write!(
        out,
        "{{\"files_scanned\":{total_files},\"dirs_visited\":{},\"symlinks_skipped\":{},\"errors\":{},\"groups\":[",
        stats.dirs_visited, stats.symlinks_skipped, stats.errors
    );
    for (position, group) in groups.iter().enumerate() {
        if position > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"dev\":{},\"ino\":{},\"nlink\":{},\"size\":{},\"shared_extent\":{},\"paths\":[",
            group.dev,
            group.ino,
            group.nlink,
            group.size,
            group.shared_extent()
        );
        for (slot, path) in group.paths.iter().enumerate() {
            if slot > 0 {
                out.push(',');
            }
            let _ = write!(out, "\"{}\"", escape(path));
        }
        out.push_str("]}");
    }
    out.push_str("]}\n");
}

fn escape(path: &str) -> String {
    let mut escaped = String::with_capacity(path.len());
    for ch in path.chars() {
        match ch {
            '"' => {
                escaped.push('\\');
                escaped.push('"');
            }
            '\\' => {
                escaped.push('\\');
                escaped.push('\\');
            }
            '\n' => escaped.push_str("\\n"),
            '\t' => escaped.push_str("\\t"),
            other => escaped.push(other),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn entry(name: &str, ino: u64, nlink: u64) -> FileEntry {
        FileEntry {
            path: PathBuf::from(name),
            dev: 7,
            ino,
            nlink,
            size: 100,
        }
    }

    #[test]
    fn collects_paths_with_the_same_inode() {
        let mut index = Index::new();
        index.insert(&entry("/srv/a", 42, 2));
        index.insert(&entry("/srv/b", 42, 2));
        index.insert(&entry("/srv/c", 9, 1));

        let groups = index.groups(2);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].paths.len(), 2);
        assert_eq!(groups[0].shared_extent(), 100);
    }

    #[test]
    fn threshold_hides_singletons() {
        let mut index = Index::new();
        index.insert(&entry("/srv/a", 42, 2));
        index.insert(&entry("/srv/b", 42, 2));
        assert!(index.groups(3).is_empty());
    }

    #[test]
    fn json_report_lists_groups() {
        let mut index = Index::new();
        index.insert(&entry("/srv/a", 5, 2));
        index.insert(&entry("/srv/b", 5, 2));
        let groups = index.groups(2);
        let stats = WalkStats::default();
        let text = render(&groups, &stats, 2, true);
        assert!(text.contains("/srv/a"));
        assert!(text.contains("\"groups\":["));
        assert!(text.ends_with("]}\n"));
    }
}
