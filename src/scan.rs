use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use ignore::gitignore::{Gitignore, GitignoreBuilder};

use crate::node::Node;

/// gitignore-syntax matchers, both rooted at the scan root so that anchored
/// patterns (e.g. `/bin`) resolve relative to it.
pub struct Matchers {
    ignore: Gitignore,
    signal: Gitignore,
}

impl Matchers {
    pub fn build(root: &Path, ignore_files: &[PathBuf], signal_files: &[PathBuf]) -> Matchers {
        Matchers {
            ignore: build_matcher(root, ignore_files),
            signal: build_matcher(root, signal_files),
        }
    }

    fn is_ignored(&self, rel: &Path, is_dir: bool) -> bool {
        self.ignore.matched(rel, is_dir).is_ignore()
    }

    fn is_signal(&self, rel: &Path) -> bool {
        self.signal.matched(rel, false).is_ignore()
    }
}

fn build_matcher(root: &Path, files: &[PathBuf]) -> Gitignore {
    let mut builder = GitignoreBuilder::new(root);
    // Matching is case-insensitive for both Signalfiles and Ignorefiles.
    if let Err(e) = builder.case_insensitive(true) {
        eprintln!("warning: could not enable case-insensitive matching: {e}");
    }
    for file in files {
        if let Some(e) = builder.add(file) {
            eprintln!("warning: could not read {}: {e}", file.display());
        }
    }
    match builder.build() {
        Ok(gi) => gi,
        Err(e) => {
            eprintln!("warning: could not build matcher: {e}");
            Gitignore::empty()
        }
    }
}

/// Tracks directory identities already visited so that hardlinked directories
/// and cycles are processed at most once.
pub struct Visited {
    seen: HashSet<(u64, u64)>,
}

impl Visited {
    pub fn new() -> Visited {
        Visited { seen: HashSet::new() }
    }

    fn mark(&mut self, meta: &fs::Metadata) -> bool {
        self.seen.insert((meta.dev(), meta.ino()))
    }
}

/// Scans a single root path and returns its tree. Returns None if the root is
/// unusable (missing, a symlink, or not a regular file or directory).
pub fn scan_root(root: &Path, m: &Matchers, visited: &mut Visited) -> Option<Node> {
    let meta = match fs::symlink_metadata(root) {
        Ok(meta) => meta,
        Err(e) => {
            eprintln!("warning: cannot stat {}: {e}", root.display());
            return None;
        }
    };
    let name = base_name(root);

    if meta.file_type().is_symlink() {
        eprintln!("warning: {} is a symlink, skipping", root.display());
        return None;
    }
    if meta.is_dir() {
        visited.mark(&meta);
        Some(scan_dir(root, name, root, m, visited))
    } else if meta.is_file() {
        let is_signal = m.is_signal(Path::new(&name));
        Some(Node::file(name, meta.len(), is_signal))
    } else {
        eprintln!("warning: {} is not a file or directory, skipping", root.display());
        None
    }
}

/// Recursively scans a directory. `base` is the scan root used to compute the
/// relative paths the matchers expect. A subtree that cannot be read is treated
/// as an empty directory after a warning.
fn scan_dir(path: &Path, name: String, base: &Path, m: &Matchers, visited: &mut Visited) -> Node {
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(e) => {
            eprintln!("warning: cannot read {}: {e}", path.display());
            return Node::empty_dir(name);
        }
    };

    let mut children = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                eprintln!("warning: skipping entry in {}: {e}", path.display());
                continue;
            }
        };
        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(e) => {
                eprintln!("warning: cannot determine type of {}: {e}", entry.path().display());
                continue;
            }
        };

        // Symlinks are never followed.
        if file_type.is_symlink() {
            continue;
        }

        let child_path = entry.path();
        let child_name = entry.file_name().to_string_lossy().into_owned();
        let rel = child_path.strip_prefix(base).unwrap_or(&child_path);

        if m.is_ignored(rel, file_type.is_dir()) {
            continue;
        }

        if file_type.is_dir() {
            let meta = match entry.metadata() {
                Ok(meta) => meta,
                Err(e) => {
                    eprintln!("warning: cannot stat {}: {e}", child_path.display());
                    continue;
                }
            };
            if !visited.mark(&meta) {
                eprintln!(
                    "warning: {} already visited (hardlink or cycle), skipping",
                    child_path.display()
                );
                continue;
            }
            children.push(scan_dir(&child_path, child_name, base, m, visited));
        } else if file_type.is_file() {
            let size = match entry.metadata() {
                Ok(meta) => meta.len(),
                Err(e) => {
                    eprintln!("warning: cannot stat {}: {e}", child_path.display());
                    continue;
                }
            };
            children.push(Node::file(child_name, size, m.is_signal(rel)));
        }
        // Other entry kinds (sockets, fifos, devices) are ignored.
    }

    // Entries are sorted alphanumerically so hashing is deterministic.
    children.sort_by(|a, b| a.name.cmp(&b.name));
    Node::dir(name, children)
}

fn base_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}
