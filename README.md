# inodescan-cli

`inodescan` walks a directory tree and reports regular files that share an
inode, which helps spot hard-linked duplicates before a copy or a move.

    cargo run --release -- /var --min-links 2

Add `--json` for machine-readable output and `--max-depth` to bound the walk.
Symbolic links are never followed; unreadable directories are counted and
skipped. Exit code 2 means the arguments were rejected.

Tests run with `cargo test`.
