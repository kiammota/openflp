//! Example: Recursively validate a folder of `.flp` files (read-only) and print version coverage & timing.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::Instant;

fn collect_flps(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_flps(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("flp"))
        {
            out.push(path);
        }
    }
}

fn main() {
    let roots: Vec<String> = env::args().skip(1).collect();
    if roots.is_empty() {
        eprintln!("Usage: cargo run --release --example validate_corpus -- <dir1> [dir2 ...]");
        process::exit(2);
    }

    let mut files = Vec::new();
    for root in &roots {
        collect_flps(Path::new(root), &mut files);
    }
    files.sort();

    let started = Instant::now();
    let mut ok = 0usize;
    let mut failed = Vec::new();
    let mut total_bytes = 0u64;
    let mut total_events = 0usize;
    let mut by_series: BTreeMap<String, usize> = BTreeMap::new();
    let mut partial_remainders = 0usize;

    for path in &files {
        if let Ok(meta) = fs::metadata(path) {
            total_bytes += meta.len();
        }
        match openflp::Project::open(path) {
            Ok(proj) => {
                ok += 1;
                total_events += proj.raw_events().len();
                let key = format!("{:?}", proj.version_series());
                *by_series.entry(key).or_insert(0) += 1;
                partial_remainders += proj
                    .diagnostics()
                    .iter()
                    .filter(|d| d.code == openflp::DiagnosticCode::PartialRecordRemainder)
                    .count();
            }
            Err(err) => {
                failed.push((path.display().to_string(), err.to_string()));
            }
        }
    }

    let elapsed = started.elapsed();
    let mb = total_bytes as f64 / (1024.0 * 1024.0);
    println!(
        "Scanned {} files ({:.2} MiB, {} events) in {:.3}s ({:.1} MiB/s)",
        files.len(),
        mb,
        total_events,
        elapsed.as_secs_f64(),
        if elapsed.as_secs_f64() > 0.0 {
            mb / elapsed.as_secs_f64()
        } else {
            0.0
        }
    );
    println!(
        "Parsed OK: {ok} | Failed: {} | PartialRecordRemainder diags: {partial_remainders}",
        failed.len()
    );
    println!("By version series: {by_series:?}");
    for (p, e) in failed.iter().take(20) {
        println!("  FAIL: {p} -> {e}");
    }
    if !failed.is_empty() {
        process::exit(1);
    }
}
