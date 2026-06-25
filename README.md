# signaltree

A utility that recursively scans a file system to find high-signal directories and identify possible duplicates. Built primarily to assist with backups and disk migrations.

"Signal" refers to content that took effort to create: source code, documents, art, photos, configuration, backups, archives, and so on. Build artifacts, binaries, logs, and caches are noise, not signal. signaltree can't read your mind, so you tell it what counts as signal with a [Signalfile](#scoring-directories-by-signal), and what to skip with an [Ignorefile](#skipping-files-and-directories).

The repository ships with ready-to-use `Signalfile.common`, `Ignorefile.common`, and `Ignorefile.linux` as starting points.

## Building

signaltree is a Rust program. Build it with Cargo:

```
cargo build --release
```

The binary is then at `target/release/signaltree`.

## Usage

```
signaltree [OPTIONS] <PATHS>...
signaltree [OPTIONS] --from-scan <PATH>
```

| Option | Description |
| --- | --- |
| `<PATHS>...` | One or more paths to scan. |
| `--from-scan <PATH>` | Rank a previously written scanfile instead of scanning the disk. |
| `-d, --depth <N>` | How deep to look when hashing directories for duplicates (default: 3). |
| `-s, --signalfile <PATH>` | A Signalfile of high-signal names and extensions. Repeatable. |
| `-i, --ignorefile <PATH>` | An Ignorefile of names to skip. Repeatable. |
| `-t, --threshold <F>` | Hide directories scoring below this signal (default: 0.1). |
| `--verify-duplicates` | Double-check duplicates at full depth, dropping ones that only matched within the window. |
| `--duplicates-out <PATH>` | Write duplicates to a file instead of stdout. |
| `--signal-out <PATH>` | Write the signal ranking to a file instead of stdout. |
| `--scanfile <PATH>` | Also write the full scanned tree to a scanfile. |

### Examples

Scan a directory and print the duplicates and signal ranking to your terminal:

```
signaltree ~/projects -s Signalfile.common -i Ignorefile.common
```

Scan several roots at once, with more than one signal and ignore file:

```
signaltree ~/projects ~/documents \
  -s Signalfile.common -s Signalfile.work \
  -i Ignorefile.common -i Ignorefile.linux
```

Only list strongly-signal directories (at least half their bytes are signal), and
look two levels deep when matching duplicates:

```
signaltree ~/data --threshold 0.5 --depth 2 -s Signalfile.common
```

Double-check duplicates at full depth. This is slower, but rules out directories
that only looked identical within the depth window:

```
signaltree ~/projects -s Signalfile.common -i Ignorefile.common --verify-duplicates
```

Save everything to files, including a reusable scanfile of the whole tree:

```
signaltree / -s Signalfile.common -i Ignorefile.linux -i Ignorefile.common \
  --duplicates-out duplicates.txt \
  --signal-out ranking.txt \
  --scanfile scan.txt
```

Re-rank a saved scanfile at a different threshold, without scanning the disk again:

```
signaltree --from-scan scan.txt --threshold 0.3
```

Re-rank a saved scanfile and double-check its duplicates at full depth:

```
signaltree --from-scan scan.txt --verify-duplicates
```

## Finding duplicate directories

To spot duplicates, signaltree gives every directory a hash and reports the ones that collide. A directory's hash is built only from the **names** of the files and folders inside it (and, recursively, the hashes of those folders) — never from the directory's own name, and never from file contents. So two directories count as duplicates when they have the same shape and the same names throughout, wherever they sit in the tree and whatever they are called.

The `--depth` option controls how far down each directory looks. The limit is measured **from each directory**, not from the root: every directory sits at the top of its own window `depth` levels deep. Because the window moves with each directory, an identical subtree is recognised even when the two copies live at different depths. Past the limit, only the names at that level are folded in. Entry names are sorted before hashing, so the result is stable across machines.

Reading only names is a deliberate speed tradeoff: scanning contents would be far too slow over a large tree. The cost is that two directories with the same filenames but different file contents will be reported as duplicates. If that matters to you, use `--verify-duplicates` (below).

When a whole subtree is duplicated, every directory inside it matches its counterpart. Rather than bury you in nested matches, signaltree reports only the **topmost** directory of each duplicated subtree.

Duplicates are always listed largest first, by total size on disk. The size shown is that of the largest copy in a group — copies can differ in size, since matching is by name, not content.

### Double-checking with `--verify-duplicates`

Two directories can share a depth-limited hash and still differ deeper down, below the window. Pass `--verify-duplicates` to re-check each candidate with a full-depth hash (no limit) and drop any that aren't true duplicates all the way down. This re-hashes each candidate's entire subtree, so it's the most expensive thing signaltree does — which is why it's opt-in rather than always on.

## Scoring directories by signal

You define what counts as signal in a **Signalfile**: a list of file names and extensions, one per line, using [`.gitignore` syntax](#skipping-files-and-directories). A file scores 1 if it matches an entry and 0 otherwise. Matching is case-insensitive, and you can pass several Signalfiles with repeated `-s` flags.

A directory's score is the fraction of its bytes that are signal:

```
signal(dir) = signal_bytes / total_bytes
```

where `signal_bytes` is the combined size of every matching file in the directory's subtree, and `total_bytes` is the combined size of every file. In other words, a directory scores high when most of what it holds is the kind of file you care about. A directory with no files (or an empty one) scores 0. Sizes come from file metadata only; contents are never read.

Weighting by size means a few large signal files (photos, video, art) count for more than many small ones (source files). A big unmatched blob can drag a directory's score down — if that blob is something like a build output, it usually belongs in your Ignorefile anyway.

Directories are ranked by score, highest first. Use `--threshold` to hide everything below a cutoff (the default is `0.1`).

## Skipping files and directories

An **Ignorefile** lists files and directories to skip entirely while scanning. Both Ignorefiles and Signalfiles use `.gitignore` syntax, and both match case-insensitively. You can pass several of each with repeated `-i` / `-s` flags; their patterns combine. Ignoring noise like caches and build output keeps the scan fast and the signal scores meaningful.

A couple of things to know about how the scan walks the tree:

- **Symlinks are never followed.** They're skipped during traversal.
- **Hardlinks can't trip it up.** Hardlinks could otherwise create cycles or make a directory count twice, so signaltree tracks which directories it has already visited and won't revisit them.

If a directory can't be read (a permission error, say), signaltree prints a warning to stderr and treats that subtree as empty rather than giving up.

## Output

By default, signaltree prints the duplicates and the signal ranking to stdout, and any warnings or errors to stderr. Use `--duplicates-out` and `--signal-out` to send either result to a file instead.

You can also save a **scanfile** with `--scanfile`. A scanfile is the entire scanned tree (minus anything ignored), with each directory's hash and signal score recorded. It's plain text, compact, and easy to parse — and you can feed it back in later with `--from-scan` to re-rank without scanning the disk again.

### Scanfile format

Each line is one file or directory. Instead of repeating full paths, the tree structure is shown by indentation:

- The number of **leading tabs is the depth**, so a node's path comes from its place in the hierarchy.
- After the indentation come four tab-separated fields: `name`, `hash`, `signal`, and `size` (total bytes on disk).
- Files have no hash, so that field is left empty. Directories have both a hash and a score.
- Scores use fixed precision (`%.4f`); sizes are plain byte counts.

```
signaltree	a3f9c1	0.8200	104853
	src	b1d4e7	0.9500	8214
		main.c		1.0000	5120
		util.c		1.0000	3094
	assets	c8a002	0.4000	48512
		logo.psd		1.0000	19400
		notes.txt		0.0000	29112
	build	0f7721	0.0000	48127
		out.o		0.0000	48127
```

To parse it, split on newlines and then tabs; the depth is the count of leading tabs, and you rebuild paths with a depth stack. The format is line-oriented, so it streams and works with tools like `grep`.

Names can legally contain tabs, newlines, and backslashes on Unix, which would otherwise break the layout, so those characters are escaped (`\t`, `\n`, `\\`) when written and unescaped when read.

### Reusing a scanfile

Point `--from-scan` at a scanfile to rank it again without touching the disk. signaltree rebuilds the tree from the file and reuses the recorded scores, hashes, and sizes, so the signal ranking (with your chosen `--threshold`) and the size-ranked duplicate list come straight from the saved data. `--verify-duplicates` still works too — the full-depth hash it needs is recomputed from the recorded structure. Signalfiles and Ignorefiles are ignored here, since their effect is already baked into the scanfile.
