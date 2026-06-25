mod hashing;
mod node;
mod output;
mod scan;
mod scanfile;

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;

use output::Root;

/// Scan a file system for duplicate directories and high-signal directories.
#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// One or more paths to scan.
    paths: Vec<PathBuf>,

    /// Rank a previously written scanfile instead of scanning the disk. The
    /// signal scores and hashes are read from the file; no disk access occurs.
    #[arg(long, value_name = "PATH", conflicts_with = "paths")]
    from_scan: Option<PathBuf>,

    /// Maximum hashing depth (window size used for duplicate detection).
    #[arg(short, long, default_value_t = 3)]
    depth: usize,

    /// Signalfile listing high-signal names and extensions (repeatable).
    #[arg(short = 's', long = "signalfile")]
    signalfiles: Vec<PathBuf>,

    /// Ignorefile listing names to skip (repeatable).
    #[arg(short = 'i', long = "ignorefile")]
    ignorefiles: Vec<PathBuf>,

    /// Directories scoring below this signal are omitted from the ranking.
    #[arg(short = 't', long, default_value_t = 0.1)]
    threshold: f64,

    /// Verify duplicate directories at full depth, dropping any that only
    /// matched within the depth limit. This is the most expensive option, as it
    /// re-hashes each candidate's entire subtree.
    #[arg(long)]
    verify_duplicates: bool,

    /// Write duplicate directories here instead of stdout.
    #[arg(long, value_name = "PATH")]
    duplicates_out: Option<PathBuf>,

    /// Write the signal ranking here instead of stdout.
    #[arg(long, value_name = "PATH")]
    signal_out: Option<PathBuf>,

    /// Also write the full scanned tree to this scanfile.
    #[arg(long, value_name = "PATH")]
    scanfile: Option<PathBuf>,
}

fn main() -> ExitCode {
    let args = Args::parse();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &Args) -> io::Result<()> {
    let roots = if let Some(scanfile) = &args.from_scan {
        if !args.signalfiles.is_empty() || !args.ignorefiles.is_empty() {
            eprintln!("warning: signal and ignore files are ignored when reading a scanfile");
        }
        let mut roots = scanfile::parse(scanfile)?;
        if args.verify_duplicates {
            for (_, node) in roots.iter_mut() {
                hashing::assign_full_hashes(node);
            }
        }
        roots
    } else {
        if args.paths.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "provide one or more paths to scan, or --from-scan <PATH>",
            ));
        }
        scan_disk(args)
    };

    if roots.is_empty() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "no scannable paths"));
    }

    let groups = output::find_duplicates(&roots, args.verify_duplicates);
    let rankings = output::collect_rankings(&roots, args.threshold);

    let mut stdout = io::stdout().lock();
    let mut wrote_stdout = false;

    if let Some(path) = &args.duplicates_out {
        write_to_file(path, |w| output::write_duplicates(w, &groups))?;
    } else {
        output::write_duplicates(&mut stdout, &groups)?;
        wrote_stdout = true;
    }

    if let Some(path) = &args.signal_out {
        write_to_file(path, |w| output::write_rankings(w, &rankings, args.threshold))?;
    } else {
        if wrote_stdout {
            writeln!(stdout)?;
        }
        output::write_rankings(&mut stdout, &rankings, args.threshold)?;
    }

    if let Some(path) = &args.scanfile {
        write_to_file(path, |w| output::write_scanfile(w, &roots))?;
    }

    Ok(())
}

fn scan_disk(args: &Args) -> Vec<Root> {
    let mut visited = scan::Visited::new();
    let mut roots: Vec<Root> = Vec::new();
    for path in &args.paths {
        let matchers = scan::Matchers::build(path, &args.ignorefiles, &args.signalfiles);
        if let Some(mut node) = scan::scan_root(path, &matchers, &mut visited) {
            hashing::assign_hashes(&mut node, args.depth);
            if args.verify_duplicates {
                hashing::assign_full_hashes(&mut node);
            }
            roots.push((path.clone(), node));
        }
    }
    roots
}

fn write_to_file<F>(path: &Path, f: F) -> io::Result<()>
where
    F: FnOnce(&mut dyn Write) -> io::Result<()>,
{
    let mut w = BufWriter::new(File::create(path)?);
    f(&mut w)?;
    w.flush()
}
