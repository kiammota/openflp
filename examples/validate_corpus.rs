//! Example: Recursively validate a folder of `.flp` files (read-only) and print version coverage & timing.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::Instant;

use openflp::{ChannelType, PluginKind, Project, WriteOptions};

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

fn is_backup_path(p: &Path) -> bool {
    let s = p.to_string_lossy();
    s.contains("\\Backup\\")
        || s.contains("/Backup/")
        || s.contains("(autosaved at ")
        || s.contains("(overwritten at ")
}

#[derive(Default)]
struct CorpusCensus {
    primary_files: usize,
    backup_files: usize,
    versions: BTreeMap<String, usize>,
    builds: BTreeMap<u32, usize>,
    post_known: usize,
    channels: usize,
    samplers: usize,
    generators: usize,
    layers: usize,
    audio_clips: usize,
    automation_channels: usize,
    patterns: usize,
    notes: usize,
    arrangements: usize,
    playlist_items: usize,
    playlist_tracks: usize,
    mixer_inserts: usize,
    mixer_slots_populated: usize,
    mixer_slots_over_10: usize,
    mixer_sends: usize,
    automations: usize,
    automation_links: usize,
    remote_links: usize,
    init_controls: usize,
    markers: usize,
    wrapper_plugins: usize,
    native_plugins: usize,
    unknown_event_ids: BTreeMap<u8, usize>,
}

impl CorpusCensus {
    fn record(&mut self, path: &Path, p: &Project) {
        if is_backup_path(path) {
            self.backup_files += 1;
        } else {
            self.primary_files += 1;
        }
        let ver = p
            .raw_version_string
            .as_deref()
            .unwrap_or("<missing>")
            .to_string();
        *self.versions.entry(ver).or_insert(0) += 1;
        if let Some(b) = p.info.build {
            *self.builds.entry(b).or_insert(0) += 1;
        }
        if p.version.as_ref().is_some_and(|v| v.is_post_known()) {
            self.post_known += 1;
        }
        for ch in &p.channels {
            self.channels += 1;
            match ch.channel_type {
                ChannelType::Sampler => self.samplers += 1,
                ChannelType::Generator => self.generators += 1,
                ChannelType::Layer => self.layers += 1,
                ChannelType::AudioClip => self.audio_clips += 1,
                ChannelType::AutomationClip => self.automation_channels += 1,
                _ => {}
            }
            match ch.plugin.kind {
                PluginKind::FruityWrapper => self.wrapper_plugins += 1,
                PluginKind::Native => self.native_plugins += 1,
                PluginKind::Unspecified => {}
            }
        }
        self.patterns += p.patterns.len();
        self.notes += p.patterns.iter().map(|pt| pt.notes.len()).sum::<usize>();
        self.arrangements += p.arrangements.len();
        self.playlist_items += p.arrangements.iter().map(|a| a.items.len()).sum::<usize>();
        self.playlist_tracks += p.arrangements.iter().map(|a| a.tracks.len()).sum::<usize>();
        for ins in &p.mixer.inserts {
            self.mixer_inserts += 1;
            self.mixer_sends += ins.sends.len();
            for s in &ins.slots {
                if s.is_populated() {
                    self.mixer_slots_populated += 1;
                }
                if s.index >= 10 {
                    self.mixer_slots_over_10 += 1;
                }
                match s.plugin.kind {
                    PluginKind::FruityWrapper => self.wrapper_plugins += 1,
                    PluginKind::Native => self.native_plugins += 1,
                    PluginKind::Unspecified => {}
                }
            }
        }
        self.automations += p.automations.len();
        self.automation_links += p.automation_links.len();
        self.remote_links += p.remote_links.len();
        self.init_controls += p.init_controls.len();
        self.markers += p.markers.len();
        for u in &p.unknown_events {
            *self.unknown_event_ids.entry(u.event.id).or_insert(0) += 1;
        }
    }
}

fn verify_controlled_edits(
    path: &Path,
    orig: &Project,
    edit_root: Option<&Path>,
    save_prefix: Option<&str>,
) -> std::result::Result<(), String> {
    let mut edited = orig.clone();
    let orig_unknown = edited.unknown_events.len();
    let orig_plugins: Vec<(String, Option<usize>)> = edited
        .channels
        .iter()
        .map(|c| {
            (
                c.plugin.name.clone(),
                c.plugin.state.as_ref().map(|s| s.len()),
            )
        })
        .collect();

    // 1. BPM edit
    let new_bpm = if (edited.tempo() - 128.0).abs() > 0.5 {
        128.0
    } else {
        134.5
    };
    edited
        .set_tempo_bpm(new_bpm)
        .map_err(|e| format!("set_tempo_bpm: {e}"))?;

    // 2. Channel edit
    let edited_ch = if let Some(ch) = edited.channels.first_mut() {
        ch.name = format!("{} [OpenFLP]", ch.name);
        ch.set_volume(0.625);
        ch.set_pan(-0.25);
        Some(ch.name.clone())
    } else {
        None
    };

    // 3. Note edit
    let mut edited_note_check = None;
    for pat in &mut edited.patterns {
        if let Some(n) = pat.notes.first_mut() {
            let new_vel = if n.velocity == 95 { 111 } else { 95 };
            n.velocity = new_vel;
            n.key = n.key.saturating_add(2).min(120);
            edited_note_check = Some((pat.index, n.key, new_vel));
            break;
        }
    }

    // 4. Playlist clip edit
    let mut edited_clip_check = None;
    for arr in &mut edited.arrangements {
        if let Some(item) = arr.items.first_mut() {
            item.position = item.position.saturating_add(96);
            item.length = item.length.saturating_add(96);
            edited_clip_check = Some((arr.index, item.position, item.length));
            break;
        }
    }

    // 5. Mixer edit
    let edited_mixer_idx = if edited.mixer.inserts.len() > 1 {
        let ins = &mut edited.mixer.inserts[1];
        ins.set_volume(0.75);
        ins.set_pan(0.25);
        ins.set_stereo_separation(0.5);
        Some(1usize)
    } else if !edited.mixer.inserts.is_empty() {
        let ins = &mut edited.mixer.inserts[0];
        ins.set_volume(0.75);
        Some(0usize)
    } else {
        None
    };

    // 6. Automation edit
    let mut edited_auto_check = None;
    if let Some(clip) = edited.automations.first_mut() {
        if let Some(pt) = clip.points.first_mut() {
            let new_val = if (pt.value - 0.5).abs() > 0.1 {
                0.5
            } else {
                0.75
            };
            pt.value = new_val;
            edited_auto_check = Some((clip.channel_index, new_val));
        }
    }

    let bytes = edited
        .to_bytes()
        .map_err(|e| format!("to_bytes after edit failed for {}: {e}", path.display()))?;

    if let (Some(root), Some(prefix)) = (edit_root, save_prefix) {
        let out_path = root.join(format!("{prefix}.flp"));
        edited
            .write_file_with_options(
                &out_path,
                &WriteOptions {
                    allow_overwrite: true,
                    ..WriteOptions::default()
                },
            )
            .map_err(|e| format!("write_file_with_options: {e}"))?;
    }

    let reparsed = Project::from_bytes(&bytes)
        .map_err(|e| format!("reparse failed for {}: {e}", path.display()))?;

    let expected_bpm = if orig
        .version
        .as_ref()
        .is_some_and(openflp::FlVersion::uses_legacy_tempo)
        || (orig.raw_events().iter().any(|e| e.id == 66)
            && !orig.raw_events().iter().any(|e| e.id == 156))
    {
        new_bpm.round()
    } else {
        new_bpm
    };
    if (reparsed.tempo() - expected_bpm).abs() > 1e-2 {
        return Err(format!(
            "BPM mismatch: expected {expected_bpm}, got {}",
            reparsed.tempo()
        ));
    }
    if let Some(expected_name) = edited_ch {
        if reparsed.channels[0].name != expected_name {
            return Err("Channel 0 name mismatch after edit".into());
        }
        if (reparsed.channels[0].volume.unwrap_or(-1.0) - 0.625).abs() > 1e-2 {
            return Err(format!(
                "Channel 0 volume mismatch: got {:?}",
                reparsed.channels[0].volume
            ));
        }
    }
    if let Some((pat_idx, exp_key, exp_vel)) = edited_note_check {
        let pat = reparsed
            .patterns
            .iter()
            .find(|p| p.index == pat_idx)
            .ok_or("Edited pattern disappeared")?;
        let n = &pat.notes[0];
        if n.key != exp_key || n.velocity != exp_vel {
            return Err(format!(
                "Note mismatch on pat {pat_idx}: got key={} vel={}",
                n.key, n.velocity
            ));
        }
    }
    if let Some((arr_idx, exp_pos, exp_len)) = edited_clip_check {
        let arr = reparsed
            .arrangements
            .iter()
            .find(|a| a.index == arr_idx)
            .ok_or("Edited arrangement disappeared")?;
        let it = &arr.items[0];
        if it.position != exp_pos || it.length != exp_len {
            return Err(format!(
                "Playlist clip mismatch: got pos={} len={}",
                it.position, it.length
            ));
        }
    }
    if let Some(mi) = edited_mixer_idx {
        let ins = &reparsed.mixer.inserts[mi];
        if (ins.volume.unwrap_or(-1.0) - 0.75).abs() > 1e-2 {
            return Err(format!(
                "Mixer insert {mi} volume mismatch: got {:?}",
                ins.volume
            ));
        }
    }
    if let Some((ch_idx, exp_val)) = edited_auto_check {
        let clip = reparsed
            .automations
            .iter()
            .find(|a| a.channel_index == ch_idx)
            .ok_or("Edited automation clip disappeared")?;
        if (clip.points[0].value - exp_val).abs() > 1e-6 {
            return Err(format!(
                "Automation point mismatch: got {}",
                clip.points[0].value
            ));
        }
    }
    if reparsed.unknown_events.len() != orig_unknown {
        return Err(format!(
            "Unknown events changed count: orig={orig_unknown} after={}",
            reparsed.unknown_events.len()
        ));
    }
    for (ci, (pname, plen)) in orig_plugins.iter().enumerate() {
        let r_ch = &reparsed.channels[ci];
        if &r_ch.plugin.name != pname || r_ch.plugin.state.as_ref().map(|s| s.len()) != *plen {
            return Err(format!("Channel {ci} plugin state altered unexpectedly"));
        }
    }

    // Re-serializing the reparsed edited project must also match verbatim
    let bytes2 = reparsed
        .to_bytes()
        .map_err(|e| format!("second roundtrip failed: {e}"))?;
    if bytes2 != bytes {
        return Err("Re-serialization of edited file is not idempotent".into());
    }

    Ok(())
}

fn verify_isolated_tempo_edit(path: &Path, orig: &Project) -> std::result::Result<(), String> {
    let mut edited = orig.clone();
    let new_bpm = if (edited.tempo() - 123.5).abs() > 0.5 {
        123.5
    } else {
        147.25
    };
    edited
        .set_tempo_bpm(new_bpm)
        .map_err(|e| format!("set_tempo_bpm for {}: {e}", path.display()))?;
    let bytes = edited
        .to_bytes()
        .map_err(|e| format!("to_bytes (isolated) for {}: {e}", path.display()))?;
    let reparsed = Project::from_bytes(&bytes)
        .map_err(|e| format!("reparse (isolated) for {}: {e}", path.display()))?;
    let expected_bpm = if orig
        .version
        .as_ref()
        .is_some_and(openflp::FlVersion::uses_legacy_tempo)
        || (orig.raw_events().iter().any(|e| e.id == 66)
            && !orig.raw_events().iter().any(|e| e.id == 156))
    {
        new_bpm.round()
    } else {
        new_bpm
    };
    if (reparsed.tempo() - expected_bpm).abs() > 1e-2 {
        return Err(format!(
            "Isolated BPM mismatch for {}: expected {expected_bpm}, got {}",
            path.display(),
            reparsed.tempo()
        ));
    }

    let orig_non_tempo: Vec<_> = orig
        .raw_events()
        .iter()
        .filter(|e| e.id != 156 && e.id != 66)
        .map(|e| (e.id, &e.payload))
        .collect();
    let new_non_tempo: Vec<_> = reparsed
        .raw_events()
        .iter()
        .filter(|e| e.id != 156 && e.id != 66)
        .map(|e| (e.id, &e.payload))
        .collect();
    if new_non_tempo != orig_non_tempo {
        return Err(format!(
            "Isolated tempo edit altered non-tempo events in {} (orig_count={} new_count={})",
            path.display(),
            orig_non_tempo.len(),
            new_non_tempo.len()
        ));
    }
    Ok(())
}

fn feature_signature(p: &Project) -> (String, bool, bool, bool, bool, bool) {
    let ver = p.raw_version_string.clone().unwrap_or_default();
    let has_markers = !p.markers.is_empty();
    let has_links = !p.automation_links.is_empty();
    let has_sends = p.mixer.inserts.iter().any(|i| !i.sends.is_empty());
    let has_over_10 = p
        .mixer
        .inserts
        .iter()
        .any(|i| i.slots.iter().any(|s| s.index >= 10 && s.is_populated()));
    let has_wrapper = p
        .channels
        .iter()
        .any(|c| c.plugin.kind == PluginKind::FruityWrapper);
    (
        ver,
        has_markers,
        has_links,
        has_sends,
        has_over_10,
        has_wrapper,
    )
}

fn main() {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let roundtrip = raw_args.iter().any(|a| a == "--roundtrip");
    let audit = raw_args.iter().any(|a| a == "--audit");
    let test_edits = raw_args.iter().any(|a| a == "--test-edits");
    let verify_isolated = raw_args.iter().any(|a| a == "--verify-isolated");
    let mut verify_backups: usize = 0;
    let mut edit_out_dir: Option<PathBuf> = None;
    let mut roots = Vec::new();
    let mut i = 0;
    while i < raw_args.len() {
        let a = &raw_args[i];
        if a == "--roundtrip" || a == "--audit" || a == "--test-edits" || a == "--verify-isolated" {
            i += 1;
        } else if a == "--export-edits" && i + 1 < raw_args.len() {
            edit_out_dir = Some(PathBuf::from(&raw_args[i + 1]));
            i += 2;
        } else if a == "--verify-backups" && i + 1 < raw_args.len() {
            verify_backups = raw_args[i + 1].parse().unwrap_or(0);
            i += 2;
        } else {
            roots.push(a.clone());
            i += 1;
        }
    }
    if roots.is_empty() {
        eprintln!("Usage: cargo run --release --example validate_corpus -- [--roundtrip] [--audit] [--test-edits] [--verify-isolated] [--verify-backups <N>] [--export-edits <tmp_dir>] <dir1> [dir2 ...]");
        process::exit(2);
    }
    if let Some(ref dir) = edit_out_dir {
        let _ = fs::create_dir_all(dir);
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
    let mut edit_checked = 0usize;
    let mut edit_failed = Vec::new();
    let mut total_bytes = 0u64;
    let mut total_events = 0usize;
    let mut by_series: BTreeMap<String, usize> = BTreeMap::new();
    let mut partial_remainders = 0usize;
    let mut census = CorpusCensus::default();
    let mut exported_count = 0usize;
    let mut backup_checked = 0usize;
    let mut backup_failed = Vec::new();
    let mut seen_backup_sigs = std::collections::BTreeSet::new();
    let mut isolated_checked = 0usize;
    let mut isolated_failed = Vec::new();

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
                if audit {
                    census.record(path, &proj);
                }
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
                if (test_edits || edit_out_dir.is_some()) && !is_backup_path(path) {
                    edit_checked += 1;
                    let save_prefix = if edit_out_dir.is_some() && exported_count < 12 {
                        exported_count += 1;
                        let stem = path
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "sample".into());
                        let ver = proj
                            .raw_version_string
                            .as_deref()
                            .unwrap_or("unknown")
                            .replace('.', "_");
                        Some(format!("{exported_count:02}_{ver}_{stem}"))
                    } else {
                        None
                    };
                    if let Err(err) = verify_controlled_edits(
                        path,
                        &proj,
                        edit_out_dir.as_deref(),
                        save_prefix.as_deref(),
                    ) {
                        edit_failed.push((path.display().to_string(), err));
                    }
                    if verify_isolated {
                        isolated_checked += 1;
                        if let Err(err) = verify_isolated_tempo_edit(path, &proj) {
                            isolated_failed.push((path.display().to_string(), err));
                        }
                    }
                } else if verify_backups > 0 && is_backup_path(path) {
                    let sig = feature_signature(&proj);
                    let is_new_sig = seen_backup_sigs.insert(sig);
                    if is_new_sig
                        || (backup_checked < verify_backups && (backup_checked + ok) % 23 == 0)
                    {
                        backup_checked += 1;
                        if let Err(err) = verify_controlled_edits(path, &proj, None, None) {
                            backup_failed.push((path.display().to_string(), err));
                        }
                        if verify_isolated {
                            isolated_checked += 1;
                            if let Err(err) = verify_isolated_tempo_edit(path, &proj) {
                                isolated_failed.push((path.display().to_string(), err));
                            }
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
    if audit {
        println!(
            "Files breakdown: primary={} backup={} post_known={}",
            census.primary_files, census.backup_files, census.post_known
        );
        println!("Versions: {:?}", census.versions);
        println!("Builds: {:?}", census.builds);
        println!(
            "Channels: {} (Sampler={} Generator={} Layer={} AudioClip={} AutomationClip={})",
            census.channels,
            census.samplers,
            census.generators,
            census.layers,
            census.audio_clips,
            census.automation_channels
        );
        println!(
            "Patterns: {} | Notes: {} | Arrangements: {} | PlaylistItems: {} | PlaylistTracks: {}",
            census.patterns,
            census.notes,
            census.arrangements,
            census.playlist_items,
            census.playlist_tracks
        );
        println!(
            "MixerInserts: {} | PopulatedSlots: {} (>10: {}) | Sends: {}",
            census.mixer_inserts,
            census.mixer_slots_populated,
            census.mixer_slots_over_10,
            census.mixer_sends
        );
        println!(
            "Automations: {} | AutoLinks: {} | RemoteLinks: {} | InitControls: {} | Markers: {}",
            census.automations,
            census.automation_links,
            census.remote_links,
            census.init_controls,
            census.markers
        );
        println!(
            "Plugins: Native={} FruityWrapper={} | Unknown event IDs: {:?}",
            census.native_plugins, census.wrapper_plugins, census.unknown_event_ids
        );
    }
    if test_edits || edit_out_dir.is_some() {
        println!(
            "Controlled edits verified (primary projects): {}/{} | Failed: {}",
            edit_checked - edit_failed.len(),
            edit_checked,
            edit_failed.len()
        );
        for (p, e) in edit_failed.iter().take(20) {
            println!("  EDIT FAIL: {p} -> {e}");
        }
    }
    if verify_backups > 0 {
        println!(
            "Diverse backup edits verified: {}/{} (distinct feature profiles: {}) | Failed: {}",
            backup_checked - backup_failed.len(),
            backup_checked,
            seen_backup_sigs.len(),
            backup_failed.len()
        );
        for (p, e) in backup_failed.iter().take(20) {
            println!("  BACKUP EDIT FAIL: {p} -> {e}");
        }
    }
    if verify_isolated {
        println!(
            "Isolated single-field tempo edits (non-tempo raw events identical): {}/{} | Failed: {}",
            isolated_checked - isolated_failed.len(),
            isolated_checked,
            isolated_failed.len()
        );
        for (p, e) in isolated_failed.iter().take(20) {
            println!("  ISOLATED FAIL: {p} -> {e}");
        }
    }
    for (p, e) in failed.iter().take(20) {
        println!("  FAIL: {p} -> {e}");
    }
    if !failed.is_empty()
        || !rt_failed.is_empty()
        || !edit_failed.is_empty()
        || !backup_failed.is_empty()
        || !isolated_failed.is_empty()
    {
        process::exit(1);
    }
}
