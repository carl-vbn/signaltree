pub type Hash = [u8; 32];

/// A node in the scanned tree. Files have no children and no hash; directories
/// carry both an aggregated signal score and (once computed) a hash.
pub struct Node {
    pub name: String,
    pub is_dir: bool,
    pub children: Vec<Node>,

    /// Summed size of all signal-matching files in this subtree.
    pub signal_bytes: u64,
    /// Summed size of all files in this subtree.
    pub total_bytes: u64,
    /// signal_bytes / total_bytes for directories, or 1.0 / 0.0 for files.
    pub signal: f64,

    /// Reported hash, computed over a depth-bounded window. Directories only.
    pub hash: Option<Hash>,
    /// Hash computed over the full subtree with no depth limit, used to verify
    /// duplicates. Only populated when full-depth verification is requested.
    pub full_hash: Option<Hash>,
}

impl Node {
    pub fn file(name: String, size: u64, is_signal: bool) -> Node {
        Node {
            name,
            is_dir: false,
            children: Vec::new(),
            signal_bytes: if is_signal { size } else { 0 },
            total_bytes: size,
            signal: if is_signal { 1.0 } else { 0.0 },
            hash: None,
            full_hash: None,
        }
    }

    /// Builds a directory node from already-scanned children and aggregates
    /// their byte totals into a signal score.
    pub fn dir(name: String, children: Vec<Node>) -> Node {
        let signal_bytes = children.iter().map(|c| c.signal_bytes).sum();
        let total_bytes = children.iter().map(|c| c.total_bytes).sum();
        let signal = if total_bytes > 0 {
            signal_bytes as f64 / total_bytes as f64
        } else {
            0.0
        };
        Node {
            name,
            is_dir: true,
            children,
            signal_bytes,
            total_bytes,
            signal,
            hash: None,
            full_hash: None,
        }
    }

    pub fn empty_dir(name: String) -> Node {
        Node::dir(name, Vec::new())
    }

    /// Builds a node from a parsed scanfile record. Children are attached
    /// afterwards by the parser. Byte totals other than the size are not stored
    /// in a scanfile and are left at zero (the recorded signal is used directly,
    /// so they are not needed).
    pub fn from_scanfile(name: String, is_dir: bool, signal: f64, total_bytes: u64, hash: Option<Hash>) -> Node {
        Node {
            name,
            is_dir,
            children: Vec::new(),
            signal_bytes: 0,
            total_bytes,
            signal,
            hash,
            full_hash: None,
        }
    }
}
