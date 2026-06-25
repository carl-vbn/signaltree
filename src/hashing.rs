use crate::node::{Hash, Node};

/// Assigns every directory in the tree a hash computed over a window of at most
/// `depth` levels below it (the window is relative to each directory, not the
/// scan root). The hash depends only on entry names and child hashes, never on
/// file contents or the directory's own name.
pub fn assign_hashes(node: &mut Node, depth: usize) {
    if node.is_dir {
        let levels = compute(node, depth);
        node.hash = Some(levels[depth]);
    }
}

/// Assigns every directory a hash over its entire subtree with no depth limit.
/// Because a full-depth match implies a match within any window, grouping by
/// this hash yields exactly the directories that are true duplicates, dropping
/// the false positives a depth-limited window can admit.
pub fn assign_full_hashes(node: &mut Node) {
    if node.is_dir {
        node.full_hash = Some(full_hash(node));
    }
}

fn full_hash(node: &mut Node) -> Hash {
    for child in node.children.iter_mut() {
        if child.is_dir {
            child.full_hash = Some(full_hash(child));
        }
    }
    let mut hasher = blake3::Hasher::new();
    for child in &node.children {
        hasher.update(&[if child.is_dir { b'd' } else { b'f' }]);
        hasher.update(child.name.as_bytes());
        hasher.update(&[0u8]);
        if let Some(h) = &child.full_hash {
            hasher.update(h);
        }
    }
    *hasher.finalize().as_bytes()
}

/// Returns this directory's hashes for every window size 0..=depth, where
/// index `d` is the hash looking `d` levels down. A parent's level-`d` hash is
/// built from its children's level-`d-1` hashes, so the whole array is needed
/// transiently while the parent is hashed and can be dropped afterwards.
fn compute(node: &mut Node, depth: usize) -> Vec<Hash> {
    let mut child_levels: Vec<Option<Vec<Hash>>> = Vec::with_capacity(node.children.len());
    for child in node.children.iter_mut() {
        if child.is_dir {
            let levels = compute(child, depth);
            child.hash = Some(levels[depth]);
            child_levels.push(Some(levels));
        } else {
            child_levels.push(None);
        }
    }

    let mut levels = Vec::with_capacity(depth + 1);
    for d in 0..=depth {
        let mut hasher = blake3::Hasher::new();
        for (i, child) in node.children.iter().enumerate() {
            hasher.update(&[if child.is_dir { b'd' } else { b'f' }]);
            hasher.update(child.name.as_bytes());
            hasher.update(&[0u8]);
            // Below the window limit (d == 0) only names contribute.
            if d > 0 {
                if let Some(child_levels) = &child_levels[i] {
                    hasher.update(&child_levels[d - 1]);
                }
            }
        }
        levels.push(*hasher.finalize().as_bytes());
    }
    levels
}
