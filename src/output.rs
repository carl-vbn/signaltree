use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
use std::path::PathBuf;

use crate::node::{Hash, Node};

/// A scanned root paired with the path the user gave for it, used as the base
/// when reconstructing the paths of nested directories.
pub type Root = (PathBuf, Node);

/// A group of directories that share a hash. Each member carries its own total
/// size on disk; `size` is the largest member's size, used as the group's rank.
pub struct DupGroup {
    pub hash: Hash,
    pub size: u64,
    pub members: Vec<(PathBuf, u64)>,
}

/// Groups directories that share a hash, keeping only the topmost directory of
/// each duplicated subtree so nested matches do not flood the output. Groups are
/// always ranked from largest to smallest total size on disk.
///
/// When `verify` is set, the full-depth hash is used instead of the
/// depth-limited one, confirming true duplicates and dropping the false
/// positives a depth-limited window can admit.
pub fn find_duplicates(roots: &[Root], verify: bool) -> Vec<DupGroup> {
    let hash_of: &dyn Fn(&Node) -> Option<Hash> =
        if verify { &|n| n.full_hash } else { &|n| n.hash };

    let mut counts: HashMap<Hash, u32> = HashMap::new();
    for (_, node) in roots {
        count_dirs(node, hash_of, &mut counts);
    }
    let duplicated: HashSet<Hash> = counts
        .into_iter()
        .filter(|(_, c)| *c >= 2)
        .map(|(h, _)| h)
        .collect();

    let mut groups: HashMap<Hash, Vec<(PathBuf, u64)>> = HashMap::new();
    for (base, node) in roots {
        collect_topmost(node, base.clone(), &duplicated, false, hash_of, &mut groups);
    }

    let mut out: Vec<DupGroup> = groups
        .into_iter()
        .filter(|(_, members)| members.len() >= 2)
        .map(|(hash, mut members)| {
            members.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let size = members.iter().map(|(_, s)| *s).max().unwrap_or(0);
            DupGroup { hash, size, members }
        })
        .collect();

    out.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.members[0].0.cmp(&b.members[0].0)));
    out
}

fn count_dirs(node: &Node, hash_of: &dyn Fn(&Node) -> Option<Hash>, counts: &mut HashMap<Hash, u32>) {
    if let Some(h) = hash_of(node) {
        *counts.entry(h).or_insert(0) += 1;
    }
    for child in &node.children {
        if child.is_dir {
            count_dirs(child, hash_of, counts);
        }
    }
}

fn collect_topmost(
    node: &Node,
    path: PathBuf,
    duplicated: &HashSet<Hash>,
    ancestor_dup: bool,
    hash_of: &dyn Fn(&Node) -> Option<Hash>,
    groups: &mut HashMap<Hash, Vec<(PathBuf, u64)>>,
) {
    let hash = hash_of(node);
    let is_dup = hash.map_or(false, |h| duplicated.contains(&h));
    if is_dup && !ancestor_dup {
        groups.entry(hash.unwrap()).or_default().push((path.clone(), node.total_bytes));
    }
    let child_ancestor_dup = ancestor_dup || is_dup;
    for child in &node.children {
        if child.is_dir {
            collect_topmost(child, path.join(&child.name), duplicated, child_ancestor_dup, hash_of, groups);
        }
    }
}

/// Collects directories whose signal score meets the threshold, ranked from
/// highest to lowest.
pub fn collect_rankings(roots: &[Root], threshold: f64) -> Vec<(f64, PathBuf)> {
    let mut out = Vec::new();
    for (base, node) in roots {
        rank(node, base.clone(), threshold, &mut out);
    }
    out.sort_by(|a, b| {
        b.0.partial_cmp(&a.0).unwrap_or(Ordering::Equal).then_with(|| a.1.cmp(&b.1))
    });
    out
}

fn rank(node: &Node, path: PathBuf, threshold: f64, out: &mut Vec<(f64, PathBuf)>) {
    if !node.is_dir {
        return;
    }
    if node.signal >= threshold {
        out.push((node.signal, path.clone()));
    }
    for child in &node.children {
        rank(child, path.join(&child.name), threshold, out);
    }
}

pub fn write_duplicates(w: &mut dyn Write, groups: &[DupGroup]) -> io::Result<()> {
    if groups.is_empty() {
        return writeln!(w, "No duplicate directories found.");
    }
    writeln!(w, "Duplicate directories (largest first):")?;
    for group in groups {
        writeln!(w, "  [{}] {}", short_hash(&group.hash), format_size(group.size))?;
        for (path, size) in &group.members {
            writeln!(w, "    {}  {}", path.display(), format_size(*size))?;
        }
    }
    Ok(())
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

pub fn write_rankings(w: &mut dyn Write, rankings: &[(f64, PathBuf)], threshold: f64) -> io::Result<()> {
    writeln!(w, "Signal ranking (threshold {threshold:.4}):")?;
    if rankings.is_empty() {
        return writeln!(w, "  (no directories above threshold)");
    }
    for (signal, path) in rankings {
        writeln!(w, "  {:.4}  {}", signal, path.display())?;
    }
    Ok(())
}

/// Writes the full tree as a tab-indented, line-oriented scanfile.
pub fn write_scanfile(w: &mut dyn Write, roots: &[Root]) -> io::Result<()> {
    for (base, node) in roots {
        write_node(w, node, &base.display().to_string(), 0)?;
    }
    Ok(())
}

fn write_node(w: &mut dyn Write, node: &Node, display_name: &str, depth: usize) -> io::Result<()> {
    for _ in 0..depth {
        w.write_all(b"\t")?;
    }
    let hash = node.hash.map(|h| short_hash(&h)).unwrap_or_default();
    writeln!(w, "{}\t{}\t{:.4}\t{}", escape(display_name), hash, node.signal, node.total_bytes)?;
    for child in &node.children {
        write_node(w, child, &child.name, depth + 1)?;
    }
    Ok(())
}

fn short_hash(hash: &Hash) -> String {
    let mut s = String::with_capacity(16);
    for byte in &hash[..8] {
        s.push_str(&format!("{byte:02x}"));
    }
    s
}

/// Escapes the delimiters used by the scanfile so names containing tabs,
/// newlines, or backslashes cannot corrupt the structure.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out
}
