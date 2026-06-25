use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::node::{Hash, Node};
use crate::output::Root;

/// Parses a scanfile back into a tree, reversing `output::write_scanfile`.
/// Each root's display name (the path it was scanned under) becomes the base
/// path used when reconstructing the paths of nested directories.
pub fn parse(path: &Path) -> io::Result<Vec<Root>> {
    let text = fs::read_to_string(path)?;

    // The stack holds the chain of currently open ancestors. A node is attached
    // to its parent only once a line at its own depth or shallower closes it.
    let mut stack: Vec<Node> = Vec::new();
    let mut root_nodes: Vec<Node> = Vec::new();

    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        let depth = line.bytes().take_while(|b| *b == b'\t').count();
        let node = parse_line(&line[depth..]);

        while stack.len() > depth {
            let finished = stack.pop().unwrap();
            attach(finished, &mut stack, &mut root_nodes);
        }
        stack.push(node);
    }
    while let Some(finished) = stack.pop() {
        attach(finished, &mut stack, &mut root_nodes);
    }

    let mut roots = Vec::new();
    for mut node in root_nodes {
        // The writer emits children alphanumerically; re-sort defensively so a
        // recomputed full-depth hash matches what a live scan would produce.
        sort_children(&mut node);
        let base = PathBuf::from(&node.name);
        roots.push((base, node));
    }
    Ok(roots)
}

fn attach(node: Node, stack: &mut [Node], roots: &mut Vec<Node>) {
    match stack.last_mut() {
        Some(parent) => parent.children.push(node),
        None => roots.push(node),
    }
}

fn parse_line(record: &str) -> Node {
    let mut fields = record.split('\t');
    let name = unescape(fields.next().unwrap_or(""));
    let hash = parse_hash(fields.next().unwrap_or(""));
    let signal = fields.next().unwrap_or("").parse::<f64>().unwrap_or(0.0);
    let total_bytes = fields.next().unwrap_or("").parse::<u64>().unwrap_or(0);

    // A directory always carries a hash; a file never does.
    let is_dir = hash.is_some();
    Node::from_scanfile(name, is_dir, signal, total_bytes, hash)
}

fn sort_children(node: &mut Node) {
    node.children.sort_by(|a, b| a.name.cmp(&b.name));
    for child in node.children.iter_mut() {
        sort_children(child);
    }
}

fn parse_hash(field: &str) -> Option<Hash> {
    if field.is_empty() {
        return None;
    }
    let mut hash = [0u8; 32];
    let bytes = field.as_bytes();
    let n = (bytes.len() / 2).min(32);
    for i in 0..n {
        hash[i] = hex_nibble(bytes[2 * i]) << 4 | hex_nibble(bytes[2 * i + 1]);
    }
    Some(hash)
}

fn hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}

fn unescape(s: &str) -> String {
    if !s.contains('\\') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}
