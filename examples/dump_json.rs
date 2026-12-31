//! Example: Dump structured JSON representation of an `.flp` file (requires `--features serde`).

use std::env;
use std::process;

fn main() {
    let mut args = env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("Usage: cargo run --example dump_json --features serde -- <path/to/project.flp>");
        process::exit(2);
    };

    let project = match openflp::Project::open(&path) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("Failed to parse {path}: {err}");
            process::exit(1);
        }
    };

    let summary = serde_json::json!({
        "header": project.header,
        "version": project.version,
        "raw_version_string": project.raw_version_string,
        "series": project.version_series(),
        "profile": project.profile,
        "info": project.info,
        "channels": project.channels.iter().map(|c| serde_json::json!({
            "index": c.index,
            "channel_type": c.channel_type,
            "name": c.name(),
            "enabled": c.enabled,
            "mixer_track": c.mixer_track,
            "volume": c.volume,
            "pan": c.pan,
            "pitch": c.raw_pitch,
            "sample": c.sample,
            "plugin": {
                "name": c.plugin.name,
                "display_name": c.plugin.display_name(),
                "kind": c.plugin.kind,
                "wrapper": c.plugin.wrapper,
                "state_len": c.plugin.state.as_ref().map(|s| s.len()),
            },
        })).collect::<Vec<_>>(),
        "patterns": project.patterns.iter().map(|p| serde_json::json!({
            "index": p.index,
            "name": p.name,
            "note_count": p.notes.len(),
            "controller_count": p.controllers.len(),
        })).collect::<Vec<_>>(),
        "arrangements": project.arrangements.iter().map(|a| serde_json::json!({
            "index": a.index,
            "name": a.name,
            "track_count": a.tracks.len(),
            "item_count": a.items.len(),
        })).collect::<Vec<_>>(),
        "markers": project.markers,
        "mixer": {
            "current_insert": project.mixer.current_insert,
            "insert_count": project.mixer.inserts.len(),
            "populated_slots": project.mixer.inserts.iter().map(|ins| serde_json::json!({
                "insert": ins.index,
                "name": ins.name,
                "routed_to": ins.routed_to,
                "slots": ins.populated_slots().map(|s| serde_json::json!({
                    "slot": s.index,
                    "name": s.name,
                    "plugin": s.plugin.display_name(),
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        },
        "automations": project.automations.iter().map(|a| serde_json::json!({
            "channel_index": a.channel_index,
            "name": a.name,
            "point_count": a.points.len(),
        })).collect::<Vec<_>>(),
        "raw_event_count": project.raw_events.len(),
        "unknown_event_count": project.unknown_events.len(),
        "diagnostic_count": project.diagnostics.len(),
    });

    println!("{}", serde_json::to_string_pretty(&summary).unwrap());
}
