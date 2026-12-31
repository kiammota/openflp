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
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let roundtrip = raw_args.iter().any(|a| a == "--roundtrip");
    let roots: Vec<String> = raw_args
        .into_iter()
        .filter(|a| a != "--roundtrip")
        .collect();
    if roots.is_empty() {
        eprintln!("Usage: cargo run --release --example validate_corpus -- [--roundtrip] <dir1> [dir2 ...]");
        process::exit(2);
    }

    let mut files = Vec::new();
    for root in &roots {
        collect_flps(Path::new(root), &mut files);
    }
    files.sort();

    let started = Instant::now();
    let mut ok = 0usize;
    let mut rt_ok = 0usize;
    let mut rt_failed = Vec::new();
    let mut failed = Vec::new();
    let mut total_bytes = 0u64;
    let mut total_events = 0usize;
    let mut by_series: BTreeMap<String, usize> = BTreeMap::new();
    let mut partial_remainders = 0usize;

    for path in &files {
        let orig_bytes = match fs::read(path) {
            Ok(b) => {
                total_bytes += b.len() as u64;
                b
            }
            Err(err) => {
                failed.push((path.display().to_string(), err.to_string()));
                continue;
            }
        };
        match openflp::Project::from_bytes(&orig_bytes) {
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
                if roundtrip {
                    match proj.to_bytes() {
                        Ok(written) if written == orig_bytes => {
                            rt_ok += 1;
                        }
                        Ok(written) => {
                            let diff_at = written
                                .iter()
                                .zip(orig_bytes.iter())
                                .position(|(a, b)| a != b)
                                .unwrap_or(written.len().min(orig_bytes.len()));
                            rt_failed.push((
                                path.display().to_string(),
                                format!(
                                    "byte mismatch at {diff_at:#x} (orig={} written={})",
                                    orig_bytes.len(),
                                    written.len()
                                ),
                            ));
                        }
                        Err(err) => {
                            rt_failed.push((path.display().to_string(), err.to_string()));
                        }
                    }
                }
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
    if roundtrip {
        println!(
            "Lossless Round-Trip byte-identical: {rt_ok}/{ok} | Mismatched: {}",
            rt_failed.len()
        );
        for (p, e) in rt_failed.iter().take(20) {
            println!("  RT FAIL: {p} -> {e}");
        }
    }
    println!("By version series: {by_series:?}");
    for (p, e) in failed.iter().take(20) {
        println!("  FAIL: {p} -> {e}");
    }
    if !failed.is_empty() || !rt_failed.is_empty() {
        process::exit(1);
    }
}
