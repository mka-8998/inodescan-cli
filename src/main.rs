//! Command line front end for the inode scanner.
//!
//! The binary walks a directory tree, groups regular files by the
//! `(device, inode)` pair reported by the kernel, and prints the groups whose
//! link count reaches the requested threshold.

mod index;
mod walk;

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use index::{render, Index};
use walk::walk;

const USAGE: &str = "usage: inodescan <path> [--min-links N] [--max-depth N] [--json]";

#[derive(Debug, Clone)]
struct Options {
    root: PathBuf,
    min_links: u64,
    max_depth: usize,
    json: bool,
}

fn parse_args(argv: &[String]) -> Result<Options, String> {
    let mut root: Option<PathBuf> = None;
    let mut min_links = 2u64;
    let mut max_depth = 32usize;
    let mut json = false;
    let mut position = 0;

    while position < argv.len() {
        let arg = argv[position].as_str();
        match arg {
            "--min-links" => {
                position += 1;
                let raw = argv
                    .get(position)
                    .ok_or_else(|| "--min-links needs a value".to_string())?;
                min_links = raw
                    .parse()
                    .map_err(|_| format!("--min-links expects a number, got {raw}"))?;
            }
            "--max-depth" => {
                position += 1;
                let raw = argv
                    .get(position)
                    .ok_or_else(|| "--max-depth needs a value".to_string())?;
                max_depth = raw
                    .parse()
                    .map_err(|_| format!("--max-depth expects a number, got {raw}"))?;
            }
            "--json" => json = true,
            "-h" | "--help" => return Err(USAGE.to_string()),
            other if other.starts_with("--") => return Err(format!("unknown flag: {other}")),
            other => {
                if root.is_some() {
                    return Err("only one root path is accepted".to_string());
                }
                root = Some(PathBuf::from(other));
            }
        }
        position += 1;
    }

    let root = root.ok_or_else(|| USAGE.to_string())?;
    if min_links == 0 {
        return Err("--min-links must be at least 1".to_string());
    }
    if max_depth == 0 {
        return Err("--max-depth must be at least 1".to_string());
    }
    Ok(Options {
        root,
        min_links,
        max_depth,
        json,
    })
}

fn main() -> ExitCode {
    let argv: Vec<String> = env::args().skip(1).collect();
    let options = match parse_args(&argv) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };

    if !options.root.exists() {
        eprintln!("path does not exist: {}", options.root.display());
        return ExitCode::from(2);
    }

    let (entries, stats) = walk(&options.root, options.max_depth);
    let mut table = Index::new();
    for entry in &entries {
        table.insert(entry);
    }
    let groups = table.groups(options.min_links);
    print!("{}", render(&groups, &stats, entries.len(), options.json));
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_two_links() {
        let options = parse_args(&["/var".to_string()]).expect("valid arguments");
        assert_eq!(options.min_links, 2);
        assert_eq!(options.max_depth, 32);
        assert!(!options.json);
    }

    #[test]
    fn rejects_unknown_flags() {
        assert!(parse_args(&["/var".to_string(), "--deep".to_string()]).is_err());
    }

    #[test]
    fn rejects_zero_threshold() {
        let argv = vec!["/var".to_string(), "--min-links".to_string(), "0".to_string()];
        assert!(parse_args(&argv).is_err());
    }
}
