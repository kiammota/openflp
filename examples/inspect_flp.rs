//! Example: Inspect an FL Studio `.flp` project file using `openflp`.

use std::env;
use std::process;

fn main() {
    let Some(path) = env::args().nth(1) else {
        eprintln!("Usage: cargo run --example inspect_flp -- <path/to/project.flp>");
        process::exit(2);
    };

    let project = match openflp::Project::open(&path) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Failed to parse {path}: {err}");
            process::exit(1);
        }
    };

    println!(
        "Version: {} (series={:?}, ppq={})",
        project
            .version
            .as_ref()
            .map(|v| v.raw.as_str())
            .unwrap_or("unknown"),
        project.version_series(),
        project.ppq()
    );
    println!(
        "Tempo: {:.3} BPM | Time Signature: {}/{}",
        project.tempo(),
        project.info.time_signature.numerator,
        project.info.time_signature.denominator
    );
    println!(
        "Channels: {} | Patterns: {} | Arrangements: {} | Mixer Inserts: {} | Automations: {}",
        project.channels().len(),
        project.patterns().len(),
        project.arrangements().len(),
        project.mixer().inserts.len(),
        project.automations().len(),
    );

    for ch in project.channels() {
        println!(
            "  [ch {:3}] {:?} name={:?} mixer={:?} plugin={:?}",
            ch.index,
            ch.channel_type,
            ch.name(),
            ch.mixer_track,
            ch.plugin.display_name()
        );
    }

    if !project.diagnostics().is_empty() {
        println!("Diagnostics ({}):", project.diagnostics().len());
        for d in project.diagnostics().iter().take(10) {
            println!("  - {d}");
        }
    }
}
