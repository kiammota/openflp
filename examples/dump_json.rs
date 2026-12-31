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
            "fine_tune_cents": c.fine_tune_cents,
            "root_note": c.root_note,
            "time_shift": c.time_shift,
            "swing_share": c.swing_share,
            "sampler_flags": c.sampler_flags,
            "loop_points": c.loop_points,
            "loop_points_i64": c.loop_points_i64,
            "params": c.params,
            "envelope_count": c.envelopes.len(),
            "sample": c.sample,
            "plugin": {
                "name": c.plugin.name,
                "display_name": c.plugin.display_name(),
                "kind": c.plugin.kind,
                "wrapper": c.plugin.wrapper,
                "cpu_threaded": c.plugin.cpu_threaded,
                "cpu_smart_disable": c.plugin.cpu_smart_disable,
                "state_len": c.plugin.state.as_ref().map(|s| s.len()),
            },
        })).collect::<Vec<_>>(),
        "patterns": project.patterns.iter().map(|p| serde_json::json!({
            "index": p.index,
            "name": p.name,
            "length": p.length,
            "note_count": p.notes.len(),
            "controller_count": p.controllers.len(),
            "notes": p.notes,
        })).collect::<Vec<_>>(),
        "arrangements": project.arrangements.iter().map(|a| serde_json::json!({
            "index": a.index,
            "name": a.name,
            "track_count": a.tracks.len(),
            "item_count": a.items.len(),
            "items": a.items.iter().map(|it| serde_json::json!({
                "position": it.position,
                "kind": it.kind,
                "length": it.length,
                "track_index": it.track_index,
                "start_offset": it.start_offset,
                "end_offset": it.end_offset,
                "fade_in": it.fade_in,
                "fade_out": it.fade_out,
                "gain": it.gain,
                "stretch_ratio": it.stretch_ratio,
                "muted": it.is_muted(),
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "markers": project.markers,
        "mixer": {
            "declared_insert_count": project.mixer.declared_insert_count,
            "current_insert": project.mixer.current_insert,
            "insert_count": project.mixer.inserts.len(),
            "inserts": project.mixer.inserts.iter().map(|ins| serde_json::json!({
                "index": ins.index,
                "name": ins.name,
                "volume": ins.volume,
                "pan": ins.pan,
                "stereo_separation": ins.stereo_separation,
                "latency_out_ms": ins.latency_out_ms,
                "latency_in_ms": ins.latency_in_ms,
                "routed_to": ins.routed_to,
                "sends": ins.sends,
                "slots": ins.populated_slots().map(|s| serde_json::json!({
                    "slot": s.index,
                    "name": s.name,
                    "enabled": s.enabled,
                    "mix": s.mix,
                    "plugin": s.plugin.display_name(),
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        },
        "automations": project.automations.iter().map(|a| serde_json::json!({
            "channel_index": a.channel_index,
            "name": a.name,
            "point_count": a.points.len(),
            "lfo": a.lfo,
            "targets": a.targets,
        })).collect::<Vec<_>>(),
        "automation_links": project.automation_links.iter().map(|l| serde_json::json!({
            "kind": l.kind,
            "source_id": l.source_id,
            "output_index": l.output_index,
            "target": l.target,
            "formula": l.formula,
            "smoothing": l.smoothing,
        })).collect::<Vec<_>>(),
        "init_control_count": project.init_controls.len(),
        "raw_event_count": project.raw_events.len(),
        "unknown_event_count": project.unknown_events.len(),
        "diagnostic_count": project.diagnostics.len(),
    });

    println!("{}", serde_json::to_string_pretty(&summary).unwrap());
}
