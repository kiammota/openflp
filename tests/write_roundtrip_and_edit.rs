use std::sync::Arc;

use openflp::automation::{AutomationCurveMode, AutomationPoint, AutomationTarget};
use openflp::channels::RgbColor;
use openflp::events::{parse_event_stream, EventPayload};
use openflp::patterns::Note;
use openflp::plugins::FruityWrapperInfo;
use openflp::versions::VersionSeries;
use openflp::{OpenFlpError, ParseLimits, Project, WriteOptions};

fn build_rich_synthetic_flp(
    extra_header: &[u8],
    trailing: &[u8],
    non_minimal_varint: bool,
) -> Vec<u8> {
    let mut events = Vec::new();
    // 199: ProjectVersion "26.1.7.5654"
    let ver = b"26.1.7.5654\0";
    events.extend_from_slice(&[199, ver.len() as u8]);
    events.extend_from_slice(ver);
    // 172: 3 bytes (FL 25.2+)
    events.extend_from_slice(&[172, 0x05, 0x02, 0x01]);
    // 156: Tempo 128 BPM
    events.push(156);
    events.extend_from_slice(&128_000u32.to_le_bytes());
    // 194: Title "Orig"
    let title: Vec<u8> = "Orig\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    events.push(194);
    if non_minimal_varint {
        // Non-minimal 2-byte varint encoding length `10` as `[0x8a, 0x00]`
        events.extend_from_slice(&[0x80 | (title.len() as u8), 0x00]);
    } else {
        events.push(title.len() as u8);
    }
    events.extend_from_slice(&title);
    // Unknown event ID 189 (4-byte fixed)
    events.push(189);
    events.extend_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
    // 64: Channel 0 + Plugin with opaque state + unknown event 63 inside channel
    events.push(64);
    events.extend_from_slice(&0u16.to_le_bytes());
    events.extend_from_slice(&[21, 2]); // Generator
    let cname: Vec<u8> = "Lead\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    events.extend_from_slice(&[203, cname.len() as u8]);
    events.extend_from_slice(&cname);
    let pname: Vec<u8> = "Sytrus\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    events.extend_from_slice(&[201, pname.len() as u8]);
    events.extend_from_slice(&pname);
    let pblob = vec![0xAA, 0xBB, 0xCC, 0xDD, 0x11, 0x22];
    events.extend_from_slice(&[213, pblob.len() as u8]);
    events.extend_from_slice(&pblob);
    events.extend_from_slice(&[104, 1, 0]); // mixer_track = 1
    let mut levels = vec![0u8; 24];
    levels[0..4].copy_from_slice(&6400i32.to_le_bytes());
    levels[4..8].copy_from_slice(&10000i32.to_le_bytes());
    events.extend_from_slice(&[219, 24]);
    events.extend_from_slice(&levels);
    events.extend_from_slice(&[63, 42]); // uncataloged byte event inside channel
                                         // 65: Pattern 1 + 1 note
    events.push(65);
    events.extend_from_slice(&1u16.to_le_bytes());
    let pat_name: Vec<u8> = "Main\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    events.extend_from_slice(&[193, pat_name.len() as u8]);
    events.extend_from_slice(&pat_name);
    let mut note = [0u8; 24];
    note[0..4].copy_from_slice(&0u32.to_le_bytes());
    note[4..6].copy_from_slice(&0x4000u16.to_le_bytes());
    note[6..8].copy_from_slice(&0u16.to_le_bytes());
    note[8..12].copy_from_slice(&96u32.to_le_bytes());
    note[12..16].copy_from_slice(&60i32.to_le_bytes());
    note[16..18].copy_from_slice(&120u16.to_le_bytes());
    note[18] = 64;
    note[20] = 64;
    note[21] = 100;
    note[22] = 128;
    note[23] = 128;
    events.extend_from_slice(&[224, 24]);
    events.extend_from_slice(&note);
    // 236 + 225 mixer
    events.extend_from_slice(&[236, 12]);
    events.extend_from_slice(&[0u8; 12]);
    events.extend_from_slice(&[236, 12]);
    events.extend_from_slice(&[0u8; 12]);
    let mut mp = Vec::new();
    mp.extend_from_slice(&0u32.to_le_bytes());
    mp.extend_from_slice(&(((0x7000 + 64) << 16) | 0x1fc0u32).to_le_bytes());
    mp.extend_from_slice(&12800i32.to_le_bytes());
    events.extend_from_slice(&[225, mp.len() as u8]);
    events.extend_from_slice(&mp);
    events.extend_from_slice(&[47, 0]);

    let mut out = Vec::new();
    out.extend_from_slice(b"FLhd");
    out.extend_from_slice(&((6 + extra_header.len()) as u32).to_le_bytes());
    out.extend_from_slice(&0i16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&96u16.to_le_bytes());
    out.extend_from_slice(extra_header);
    out.extend_from_slice(b"FLdt");
    out.extend_from_slice(&(events.len() as u32).to_le_bytes());
    out.extend_from_slice(&events);
    out.extend_from_slice(trailing);
    out
}

#[test]
fn lossless_roundtrip_preserves_extra_bytes_nonmin_varints_unknown_events_and_trailing() {
    let orig = build_rich_synthetic_flp(&[0x09, 0x0A], &[0xDE, 0xAD], true);
    let project = Project::from_bytes(&orig).expect("parse synthetic");
    let emitted = project.to_bytes().expect("lossless serialize");
    assert_eq!(emitted, orig);
}

#[test]
fn single_field_edit_preserves_other_fields_unknown_events_and_opaque_plugins() {
    let orig = build_rich_synthetic_flp(&[], &[], false);
    let mut project = Project::from_bytes(&orig).expect("parse");

    // Edit ONLY BPM, Channel volume, Pattern note velocity, and Mixer insert 1 pan.
    project.set_tempo_bpm(142.5).unwrap();
    project.channels[0].set_volume(0.5);
    project.patterns[0].notes[0].velocity = 115;
    project.mixer.inserts[1].set_pan(-0.25);

    let out = project.to_bytes().expect("patched serialize");
    assert_ne!(out, orig);

    let reparsed = Project::from_bytes(&out).expect("reparse edited");
    assert!((reparsed.tempo() - 142.5).abs() < 1e-4);
    assert_eq!(reparsed.info.title, "Orig");
    assert_eq!(reparsed.channels[0].name, "Lead");
    assert_eq!(reparsed.channels[0].plugin.name, "Sytrus");
    assert_eq!(
        reparsed.channels[0].plugin.raw_bytes(),
        Some(&[0xAA, 0xBB, 0xCC, 0xDD, 0x11, 0x22][..])
    );
    assert!((reparsed.channels[0].volume.unwrap() - 0.5).abs() < 1e-3);
    assert_eq!(reparsed.patterns[0].notes[0].velocity, 115);
    assert!((reparsed.mixer.inserts[1].pan.unwrap() - (-0.25)).abs() < 1e-3);
    assert_eq!(reparsed.unknown_events.len(), 2);
    assert_eq!(reparsed.unknown_events[0].event.id, 189);
    assert_eq!(reparsed.unknown_events[1].event.id, 63);
}

#[test]
fn duplicate_pattern_index_blocks_preserve_uncataloged_pattern_metadata() {
    // FL 25/26 emits `eid 65` twice for the same pattern index: notes block first,
    // followed by metadata (`193`, `150`, `157`, `158`, `52`, `171`, `252`, `253`).
    let mut events = Vec::new();
    let ver = b"26.1.7.5654\0";
    events.extend_from_slice(&[199, ver.len() as u8]);
    events.extend_from_slice(ver);
    events.extend_from_slice(&[172, 0x00, 0x01, 0x00]);
    events.push(156);
    events.extend_from_slice(&130_000u32.to_le_bytes());

    // First block for Pattern 2 (note block)
    events.push(65);
    events.extend_from_slice(&2u16.to_le_bytes());
    let mut note = [0u8; 24];
    note[4..6].copy_from_slice(&0x4000u16.to_le_bytes());
    note[8..12].copy_from_slice(&48u32.to_le_bytes());
    note[12..16].copy_from_slice(&60i32.to_le_bytes());
    note[21] = 100;
    events.extend_from_slice(&[224, 24]);
    events.extend_from_slice(&note);

    // Second block for Pattern 2 (name + color + 6 uncataloged FL 25/26 pattern events)
    events.push(65);
    events.extend_from_slice(&2u16.to_le_bytes());
    let pat_name: Vec<u8> = "LeadPat\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    events.extend_from_slice(&[193, pat_name.len() as u8]);
    events.extend_from_slice(&pat_name);
    events.push(157);
    events.extend_from_slice(&u32::MAX.to_le_bytes());
    events.push(158);
    events.extend_from_slice(&u32::MAX.to_le_bytes());
    events.extend_from_slice(&[52, 0]);
    events.push(171);
    events.extend_from_slice(&0u32.to_le_bytes());
    events.extend_from_slice(&[252, 2, 0, 0]);
    events.extend_from_slice(&[253, 4, 1, 2, 3, 4]);
    events.extend_from_slice(&[47, 0]);

    let mut orig = Vec::new();
    orig.extend_from_slice(b"FLhd");
    orig.extend_from_slice(&6u32.to_le_bytes());
    orig.extend_from_slice(&0i16.to_le_bytes());
    orig.extend_from_slice(&1u16.to_le_bytes());
    orig.extend_from_slice(&96u16.to_le_bytes());
    orig.extend_from_slice(b"FLdt");
    orig.extend_from_slice(&(events.len() as u32).to_le_bytes());
    orig.extend_from_slice(&events);

    let mut project = Project::from_bytes(&orig).unwrap();
    assert_eq!(project.unknown_events.len(), 6);
    assert_eq!(project.patterns.len(), 2);

    // Edit note velocity inside the first block for pattern index 2
    project.patterns[0].notes[0].velocity = 112;
    let edited = project.to_bytes().unwrap();
    let reparsed = Project::from_bytes(&edited).unwrap();
    assert_eq!(reparsed.patterns.len(), 2);
    assert_eq!(reparsed.patterns[0].notes[0].velocity, 112);
    assert_eq!(reparsed.patterns[1].name, "LeadPat");
    assert_eq!(reparsed.unknown_events.len(), 6);
}

#[test]
fn deletes_middle_channel_without_corrupting_remaining_unknown_events() {
    let mut p = Project::new();
    let ch0 = p.add_sampler_channel("Kick", Some("Kick.wav".into()));
    let ch1 = p.add_sampler_channel("DropMe", None);
    let _ch2 = p.add_sampler_channel("Snare", Some("Snare.wav".into()));
    assert_eq!(ch0, 0);
    assert_eq!(ch1, 1);
    let bytes = p.to_bytes().unwrap();

    let mut parsed = Project::from_bytes(&bytes).unwrap();
    parsed.channels.remove(1);
    let edited_bytes = parsed.to_bytes().unwrap();
    let reparsed = Project::from_bytes(&edited_bytes).unwrap();
    assert_eq!(reparsed.channels.len(), 2);
    assert_eq!(reparsed.channels[0].name, "Kick");
    assert_eq!(reparsed.channels[1].name, "Snare");
    assert_eq!(
        reparsed.channels[1].sample.as_ref().unwrap().raw_path,
        "Snare.wav"
    );
}

#[test]
fn builds_and_reads_new_projects_across_historical_versions() {
    for &series in &[
        VersionSeries::Fl10,
        VersionSeries::Fl11,
        VersionSeries::Fl12,
        VersionSeries::Fl20,
        VersionSeries::Fl21,
        VersionSeries::Fl2024,
        VersionSeries::Fl2025,
        VersionSeries::Fl2026,
    ] {
        let mut p = Project::new_for_series(series).expect("new series");
        p.info.title = format!("Track {series:?}");
        p.set_tempo_bpm(134.0).unwrap();
        p.set_ppq(96).unwrap();

        let ch_idx =
            p.add_sampler_channel("Bass", Some(r"%FLStudioFactoryData%\Data\Bass.wav".into()));
        p.channels[ch_idx as usize].color = Some(RgbColor::from_rgb(0x40, 0x80, 0xFF));
        p.channels[ch_idx as usize].mixer_track = Some(1);

        let pat_idx = p.add_pattern("Verse");
        let mut note = Note::new(ch_idx, 60, 0, 96);
        note.set_slide(true);
        p.add_note(pat_idx, note).unwrap();

        p.add_playlist_pattern_clip(0, pat_idx, 0, 384, 1).unwrap();

        let auto_ch = p.add_automation_clip(
            "FilterEnv",
            vec![
                AutomationPoint {
                    position_delta: 0.0,
                    value: 0.25,
                    tension: 0.0,
                    mode: AutomationCurveMode::SingleCurve,
                    flag: 0,
                },
                AutomationPoint {
                    position_delta: 4.0,
                    value: 0.9,
                    tension: 0.0,
                    mode: AutomationCurveMode::Hold,
                    flag: 2,
                },
            ],
        );
        p.link_automation(
            auto_ch,
            AutomationTarget::Mixer {
                insert: 1,
                slot: 0,
                param_id: 0x1fc0,
            },
            None,
        )
        .unwrap();
        p.add_playlist_channel_clip(0, auto_ch, 0, 384, 2).unwrap();

        p.mixer.inserts[1].set_volume(0.8);
        p.mixer.inserts[1].name = Some("Bass Bus".into());

        let bytes = p.to_bytes().expect("serialize created project");
        let reparsed = Project::from_bytes(&bytes).expect("reparse created project");

        assert_eq!(reparsed.info.title, format!("Track {series:?}"));
        assert!((reparsed.tempo() - 134.0).abs() < 1e-4);
        assert_eq!(reparsed.channels.len(), 2);
        assert_eq!(reparsed.channels[0].name, "Bass");
        assert_eq!(reparsed.channels[0].mixer_track, Some(1));
        assert_eq!(reparsed.patterns.len(), 1);
        assert_eq!(reparsed.patterns[0].notes.len(), 1);
        assert!(reparsed.patterns[0].notes[0].is_slide());
        assert_eq!(reparsed.arrangements[0].items.len(), 2);
        assert_eq!(reparsed.automations.len(), 1);
        assert_eq!(reparsed.automations[0].points.len(), 2);
        assert_eq!(reparsed.automation_links.len(), 1);
        assert!((reparsed.mixer.inserts[1].volume.unwrap() - 0.8).abs() < 1e-3);
        assert_eq!(reparsed.mixer.inserts[1].name.as_deref(), Some("Bass Bus"));

        // Confirm reparsed project serializes losslessly identically to first serialization!
        assert_eq!(reparsed.to_bytes().unwrap(), bytes);
    }
}

#[test]
fn supports_fl_2026_25_slot_creation_and_rejects_unsupported_writes() {
    let mut p26 = Project::new_for_version(openflp::FlVersion::parse("26.2.0").unwrap());
    let mut slot18 = openflp::mixer::MixerSlot::new(18);
    slot18.plugin = openflp::plugins::PluginState::from_raw(Some("Fruity Reeverb 2".into()), None);
    slot18.set_mix(0.6);
    slot18.enabled = Some(true);
    p26.mixer.inserts[1].slots.push(slot18);
    let b26 = p26.to_bytes().unwrap();
    let r26 = Project::from_bytes(&b26).unwrap();
    let found = r26.mixer.inserts[1]
        .slots
        .iter()
        .find(|s| s.index == 18)
        .unwrap();
    assert_eq!(found.plugin.name, "Fruity Reeverb 2");
    assert_eq!(found.enabled, Some(true));
    assert!((found.mix.unwrap() - 0.6).abs() < 1e-3);

    // Pre-26.2 rejects slot index 18
    let mut p25 = Project::new_for_series(VersionSeries::Fl2025).unwrap();
    p25.mixer.inserts[1]
        .slots
        .push(openflp::mixer::MixerSlot::new(18));
    assert!(matches!(
        p25.to_bytes(),
        Err(OpenFlpError::UnsupportedWrite { .. })
    ));

    // V32 rejects fade_in on playlist item
    let mut p11 = Project::new_for_series(VersionSeries::Fl11).unwrap();
    let pat = p11.add_pattern("P1");
    p11.add_playlist_pattern_clip(0, pat, 0, 96, 1).unwrap();
    p11.arrangements[0].items[0].fade_in = Some(12.0);
    assert!(matches!(
        p11.to_bytes(),
        Err(OpenFlpError::UnsupportedWrite { .. })
    ));

    // Zero PPQ and bad tempo return InvalidWriteValue
    let mut bad = Project::new();
    bad.header.ppq = 0;
    assert!(matches!(
        bad.to_bytes(),
        Err(OpenFlpError::InvalidWriteValue {
            field: "header.ppq",
            ..
        })
    ));
    let mut bad_tempo = Project::new();
    bad_tempo.info.tempo_bpm = -10.0;
    assert!(matches!(
        bad_tempo.to_bytes(),
        Err(OpenFlpError::InvalidWriteValue {
            field: "info.tempo_bpm",
            ..
        })
    ));

    // Mutating FruityWrapperInfo directly without state returns UnsupportedWrite
    let orig = build_rich_synthetic_flp(&[], &[], false);
    let mut edited = Project::from_bytes(&orig).unwrap();
    edited.channels[0].plugin.wrapper = Some(FruityWrapperInfo {
        wrapper_version: 12,
        wrapped_name: Some("Fake".into()),
        wrapped_path: None,
        plugin_uid: None,
        subchunks: Vec::new(),
    });
    assert!(matches!(
        edited.to_bytes(),
        Err(OpenFlpError::UnsupportedWrite { .. })
    ));
}

#[test]
fn enforces_overwrite_protection_and_write_limits() {
    let tmp = std::env::temp_dir().join(format!("openflp_write_guard_{}.flp", std::process::id()));
    let _ = std::fs::remove_file(&tmp);

    let mut proj = Project::new();
    proj.info.title = "First".into();
    proj.write_file(&tmp).expect("initial create succeeds");

    // Second write without allow_overwrite MUST fail cleanly without touching file!
    proj.info.title = "Second".into();
    assert!(proj.write_file(&tmp).is_err());
    let still_first = Project::open(&tmp).unwrap();
    assert_eq!(still_first.info.title, "First");

    // With allow_overwrite = true, atomic replacement succeeds
    proj.write_file_with_options(
        &tmp,
        &WriteOptions {
            allow_overwrite: true,
            ..WriteOptions::default()
        },
    )
    .expect("overwrite succeeds when enabled");
    let now_second = Project::open(&tmp).unwrap();
    assert_eq!(now_second.info.title, "Second");
    let _ = std::fs::remove_file(&tmp);

    // Enforces max_file_bytes & max_events
    let tight = WriteOptions {
        max_file_bytes: 32,
        ..WriteOptions::default()
    };
    assert!(matches!(
        proj.to_bytes_with_options(&tight),
        Err(OpenFlpError::WriteLimitExceeded {
            limit: "max_file_bytes",
            ..
        })
    ));
}

#[test]
fn deterministic_property_mutations_roundtrip_consistently() {
    for seed in 1u64..=12 {
        let mut p = Project::new_for_series(VersionSeries::Fl2026).unwrap();
        let bpm = 80.0 + (seed as f64) * 5.25;
        p.set_tempo_bpm(bpm).unwrap();
        let ch = p.add_sampler_channel(format!("Ch_{seed}"), Some(format!("sample_{seed}.wav")));
        p.channels[0].set_pan(((seed as f32 % 5.0) - 2.0) / 4.0);
        p.channels[0].set_volume(0.4 + (seed as f32 % 4.0) * 0.15);

        let pat = p.add_pattern(format!("Pat_{seed}"));
        for step in 0..4 {
            let mut n = Note::new(ch, 56 + (seed as i32 % 12) + step, step as u32 * 24, 24);
            n.velocity = 80 + (step as u8 * 10);
            p.add_note(pat, n).unwrap();
        }
        p.add_playlist_pattern_clip(0, pat, 0, 192, 1).unwrap();

        let bytes = p.to_bytes().unwrap();
        let reparsed = Project::from_bytes(&bytes).unwrap();
        assert!((reparsed.tempo() - bpm).abs() < 1e-2);
        assert_eq!(reparsed.patterns[0].notes.len(), 4);
        assert_eq!(reparsed.to_bytes().unwrap(), bytes);

        // Ensure low-level parse_event_stream matches written stream cleanly
        let container =
            openflp::container::FlpContainer::parse(&bytes, &ParseLimits::default()).unwrap();
        let stream = parse_event_stream(
            container.data_payload,
            container.data_offset,
            &ParseLimits::default(),
            None,
        )
        .unwrap();
        assert!(!stream.events.is_empty());
        let _ = (EventPayload::Byte(0), Arc::<[u8]>::from(vec![]));
    }
}

#[test]
fn isolated_tempo_edit_preserves_all_other_raw_events_and_opaque_blobs() {
    let mut p = Project::new_for_series(VersionSeries::Fl2026).unwrap();
    p.info.title = "IsolatedTitle".into();
    p.set_tempo_bpm(125.0).unwrap();
    let c0 = p.add_sampler_channel("Kick", Some("Kick.wav".into()));
    let c1 = p.add_sampler_channel("Snare", Some("Snare.wav".into()));
    p.channels[c0 as usize].set_volume(0.8);
    p.channels[c1 as usize].mixer_track = Some(2);
    let pat = p.add_pattern("Main");
    p.add_note(pat, Note::new(c0, 60, 0, 96)).unwrap();
    p.add_playlist_pattern_clip(0, pat, 0, 192, 1).unwrap();
    p.mixer.inserts[1].set_volume(0.9);
    let auto = p.add_automation_clip(
        "Env",
        vec![AutomationPoint {
            position_delta: 0.0,
            value: 0.3,
            tension: 0.0,
            mode: AutomationCurveMode::SingleCurve,
            flag: 0,
        }],
    );
    p.link_automation(
        auto,
        AutomationTarget::Mixer {
            insert: 1,
            slot: 0,
            param_id: 0x1fc0,
        },
        None,
    )
    .unwrap();

    // Inject unknown events and an opaque plugin blob before testing isolated tempo edit.
    let mut base_bytes = p.to_bytes().unwrap();
    let data_len_offset = 18;
    let payload = [0xDE, 0xAD, 0xBE, 0xEF];
    let mut extra = vec![247u8, payload.len() as u8];
    extra.extend_from_slice(&payload);
    base_bytes.splice(22..22, extra);
    let old_len = u32::from_le_bytes(
        base_bytes[data_len_offset..data_len_offset + 4]
            .try_into()
            .unwrap(),
    );
    let new_len = old_len + 6;
    base_bytes[data_len_offset..data_len_offset + 4].copy_from_slice(&new_len.to_le_bytes());

    let parsed = Project::from_bytes(&base_bytes).unwrap();
    let mut edited = parsed.clone();
    edited.set_tempo_bpm(142.5).unwrap();
    let edited_bytes = edited.to_bytes().unwrap();
    let reparsed = Project::from_bytes(&edited_bytes).unwrap();

    assert!((reparsed.tempo() - 142.5).abs() < 1e-3);
    assert_eq!(reparsed.info.title, "IsolatedTitle");
    assert_eq!(reparsed.channels.len(), parsed.channels.len());
    assert_eq!(reparsed.patterns[0].notes, parsed.patterns[0].notes);
    assert_eq!(reparsed.unknown_events.len(), parsed.unknown_events.len());

    let orig_non_tempo: Vec<_> = parsed
        .raw_events()
        .iter()
        .filter(|e| e.id != 156 && e.id != 66)
        .map(|e| (e.id, &e.payload))
        .collect();
    let edited_non_tempo: Vec<_> = reparsed
        .raw_events()
        .iter()
        .filter(|e| e.id != 156 && e.id != 66)
        .map(|e| (e.id, &e.payload))
        .collect();
    assert_eq!(edited_non_tempo, orig_non_tempo);
}

#[test]
fn reordering_channels_and_deleting_middle_pattern_roundtrips_idempotently() {
    let mut p = Project::new();
    let c0 = p.add_sampler_channel("First", Some("first.wav".into()));
    let c1 = p.add_sampler_channel("Second", Some("second.wav".into()));
    let c2 = p.add_sampler_channel("Third", Some("third.wav".into()));
    let p0 = p.add_pattern("PatA");
    let p1 = p.add_pattern("PatDrop");
    let p2 = p.add_pattern("PatC");
    p.add_note(p0, Note::new(c0, 60, 0, 96)).unwrap();
    p.add_note(p1, Note::new(c1, 62, 0, 96)).unwrap();
    p.add_note(p2, Note::new(c2, 64, 0, 96)).unwrap();

    let orig_bytes = p.to_bytes().unwrap();
    let mut edited = Project::from_bytes(&orig_bytes).unwrap();
    edited.channels.swap(0, 2);
    edited.patterns.remove(1);

    let first_write = edited.to_bytes().unwrap();
    let reparsed = Project::from_bytes(&first_write).unwrap();
    assert_eq!(reparsed.channels.len(), 3);
    assert_eq!(reparsed.channels[0].name, "Third");
    assert_eq!(reparsed.channels[1].name, "Second");
    assert_eq!(reparsed.channels[2].name, "First");
    assert_eq!(reparsed.patterns.len(), 2);
    assert_eq!(reparsed.patterns[0].name, "PatA");
    assert_eq!(reparsed.patterns[1].name, "PatC");
    assert_eq!(reparsed.patterns[1].notes[0].key, 64);

    // Second save must be byte-identical (idempotent)
    let second_write = reparsed.to_bytes().unwrap();
    assert_eq!(second_write, first_write);
}

#[test]
fn repeated_overwrite_with_allow_overwrite_leaves_no_temp_files() {
    let dir = std::env::temp_dir().join(format!("openflp_atomic_dir_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("project.flp");

    let mut p = Project::new();
    p.info.title = "Pass1".into();
    p.write_file(&target).unwrap();

    p.info.title = "Pass2".into();
    p.write_file_with_options(
        &target,
        &WriteOptions {
            allow_overwrite: true,
            ..WriteOptions::default()
        },
    )
    .unwrap();

    p.info.title = "Pass3".into();
    p.write_file_with_options(
        &target,
        &WriteOptions {
            allow_overwrite: true,
            ..WriteOptions::default()
        },
    )
    .unwrap();

    let loaded = Project::open(&target).unwrap();
    assert_eq!(loaded.info.title, "Pass3");
    let entries: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["project.flp".to_string()]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unsupported_direct_mutations_and_reordered_channel_with_plugins_behave_safely() {
    use openflp::automation::{InitControlEntry, RemoteControllerLink};
    use openflp::versions::FormatProfile;

    let mut p = Project::new();
    let _ = p.add_sampler_channel("A", Some("a.wav".into()));
    let _ = p.add_sampler_channel("B", Some("b.wav".into()));
    let raw = p.to_bytes().unwrap();
    let baseline_parsed = Project::from_bytes(&raw).unwrap();

    // Reordering channels preserves plugin/wrapper validation by channel index rather than vec slot.
    let mut reordered = baseline_parsed.clone();
    reordered.channels.swap(0, 1);
    let swapped_bytes = reordered.to_bytes().unwrap();
    let reparsed_swapped = Project::from_bytes(&swapped_bytes).unwrap();
    assert_eq!(reparsed_swapped.channels[0].name, "B");
    assert_eq!(reparsed_swapped.channels[1].name, "A");

    // Mutating derived/read-only collections must fail explicitly with UnsupportedWrite.
    let mut bad_remote = baseline_parsed.clone();
    bad_remote.remote_links.push(RemoteControllerLink {
        raw: Arc::from(vec![0u8; 20]),
        source_id: Some(0),
        parameter_id: Some(0x2000_0000),
        target: Some(openflp::automation::AutomationTarget::Project { param_id: 0 }),
        destination: Some(0),
    });
    assert!(matches!(
        bad_remote.to_bytes(),
        Err(OpenFlpError::UnsupportedWrite { .. })
    ));

    let mut bad_init = baseline_parsed.clone();
    bad_init.init_controls.push(InitControlEntry {
        head: 0,
        control_id: 0x4000_0000,
        target: openflp::automation::AutomationTarget::Project { param_id: 0 },
        raw_value: 0,
    });
    assert!(matches!(
        bad_init.to_bytes(),
        Err(OpenFlpError::UnsupportedWrite { .. })
    ));

    let mut bad_profile = baseline_parsed;
    bad_profile.profile = FormatProfile::for_series(VersionSeries::Fl10);
    assert!(matches!(
        bad_profile.to_bytes(),
        Err(OpenFlpError::UnsupportedWrite { .. })
    ));
}

#[test]
fn placing_playlist_clip_on_new_project_enables_song_mode_and_can_be_toggled() {
    let mut p = Project::new();
    assert!(!p.info.loop_active);
    let ch = p.add_sampler_channel("Kick", None);
    let pat = p.add_pattern("Pat");
    p.add_note(pat, Note::new(ch, 60, 0, 48)).unwrap();
    p.add_playlist_pattern_clip(0, pat, 384, 192, 1).unwrap();
    assert!(p.info.loop_active);

    let song_bytes = p.to_bytes().unwrap();
    assert!(Project::from_bytes(&song_bytes).unwrap().info.loop_active);

    p.set_song_mode(false);
    let pat_bytes = p.to_bytes().unwrap();
    assert!(!Project::from_bytes(&pat_bytes).unwrap().info.loop_active);
}

#[test]
fn editing_fl20_0x2000_automation_links_preserves_mixer_target_decoding_and_roundtrips() {
    let mut p = Project::new_for_series(VersionSeries::Fl20).unwrap();
    let ch = p.add_sampler_channel("Bass", None);
    p.channels[ch as usize].mixer_track = Some(4);
    let auto = p.add_automation_clip(
        "Ins4Slot6Mix",
        vec![AutomationPoint {
            position_delta: 0.0,
            value: 0.25,
            tension: 0.0,
            mode: AutomationCurveMode::SingleCurve,
            flag: 0,
        }],
    );
    p.link_automation(
        auto,
        AutomationTarget::Mixer {
            insert: 4,
            slot: 6,
            param_id: 0x1f01,
        },
        None,
    )
    .unwrap();

    let raw = p.to_bytes().unwrap();
    let mut parsed = Project::from_bytes(&raw).unwrap();
    assert_eq!(
        parsed.automation_links[0].target,
        AutomationTarget::Mixer {
            insert: 4,
            slot: 6,
            param_id: 0x1f01,
        }
    );
    assert_eq!(parsed.automation_links[0].raw_target, 0x2106_1f01);

    // Editing another field must keep the 0x2000 automation target untouched & consistent.
    parsed.set_tempo_bpm(177.0).unwrap();
    let edited = parsed.to_bytes().unwrap();
    let reparsed = Project::from_bytes(&edited).unwrap();
    assert_eq!(
        reparsed.automation_links[0].target,
        AutomationTarget::Mixer {
            insert: 4,
            slot: 6,
            param_id: 0x1f01,
        }
    );
    assert_eq!(reparsed.automation_links[0].raw_target, 0x2106_1f01);
}

#[test]
fn fl10_uses_eid66_99_tracks_22b_tracks_and_eid212_mixer_slots() {
    use openflp::mixer::MixerSlot;
    use openflp::playlist::PlaylistTrack;
    use openflp::plugins::PluginState;

    let mut p = Project::new_for_series(VersionSeries::Fl10).unwrap();
    assert_eq!(p.profile.default_playlist_tracks, 99);
    assert_eq!(p.profile.playlist_track_bytes, 22);
    assert_eq!(p.profile.max_mixer_slots, 8);

    p.set_tempo_bpm(125.0).unwrap();
    let pat = p.add_pattern("Intro");
    let ch = p.add_sampler_channel("Kick", None);
    p.channels[ch as usize].mixer_track = Some(1);
    p.add_note(pat, Note::new(ch, 60, 0, 96)).unwrap();
    p.add_playlist_pattern_clip(0, pat, 0, 384, 1).unwrap();
    let trk1 = PlaylistTrack::new(1);
    assert_eq!(trk1.to_bytes(22).unwrap().len(), 22);
    assert_eq!(trk1.to_bytes(16).unwrap().len(), 16);
    p.arrangements[0].tracks.push(trk1);

    let mut slot7 = MixerSlot::new(7);
    slot7.plugin = PluginState::from_raw(
        Some("Fruity Limiter".into()),
        Some(Arc::from(&[1u8, 2, 3][..])),
    );
    p.mixer.inserts[0].slots.push(slot7);

    let mut slot2 = MixerSlot::new(2);
    slot2.plugin = PluginState::from_raw(Some("Fruity Reeverb 2".into()), None);
    p.mixer.inserts[1].slots.push(slot2);

    let bytes = p.to_bytes().unwrap();
    let reparsed = Project::from_bytes(&bytes).unwrap();

    // FL 10 writes eid 66 (TempoLegacy) and omits eid 156 and eid 98.
    assert!(reparsed.raw_events().iter().any(|e| e.id == 66));
    assert!(!reparsed.raw_events().iter().any(|e| e.id == 156));
    assert!(!reparsed.raw_events().iter().any(|e| e.id == 98));
    assert!(reparsed
        .raw_events()
        .iter()
        .filter(|e| e.id == 238)
        .all(|e| e.payload.as_bytes().map(|b| b.len()) == Some(22)));

    assert_eq!(reparsed.tempo(), 125.0);
    assert_eq!(reparsed.arrangements[0].items[0].track_index, Some(1));
    assert_eq!(reparsed.arrangements[0].items[0].raw_track_index, 98);
    assert_eq!(reparsed.mixer.inserts[0].slots.len(), 1);
    assert_eq!(reparsed.mixer.inserts[0].slots[0].index, 7);
    assert_eq!(
        reparsed.mixer.inserts[0].slots[0].plugin.name,
        "Fruity Limiter"
    );
    assert_eq!(reparsed.mixer.inserts[1].slots.len(), 1);
    assert_eq!(reparsed.mixer.inserts[1].slots[0].index, 2);
    assert_eq!(
        reparsed.mixer.inserts[1].slots[0].plugin.name,
        "Fruity Reeverb 2"
    );

    // Editing a legacy FL 10 slot preserves absence of eid 98 and keeps valid slot mapping.
    let mut edited = reparsed.clone();
    edited.mixer.inserts[1].slots[0].plugin.name = "Maximus".to_string();
    edited.set_tempo_bpm(142.0).unwrap();
    let edited_bytes = edited.to_bytes().unwrap();
    let re2 = Project::from_bytes(&edited_bytes).unwrap();
    assert!(!re2.raw_events().iter().any(|e| e.id == 98));
    assert_eq!(re2.tempo(), 142.0);
    assert_eq!(re2.mixer.inserts[1].slots[0].index, 2);
    assert_eq!(re2.mixer.inserts[1].slots[0].plugin.name, "Maximus");
}

#[test]
fn parses_and_edits_post_slot_98_mixer_slots_eid53_grouped_clips_and_playlist_view() {
    use openflp::mixer::MixerSlot;
    use openflp::playlist::{parse_playlist_items, PlaylistView};
    use openflp::plugins::PluginState;
    use openflp::versions::PlaylistItemLayout;

    // 1. Real FL 12.5-26.2 post-slot eid 98 layout (`201 -> 212 -> 213 -> 98`)
    let mut p = Project::new_for_version(openflp::FlVersion::parse("26.2.3.5893").unwrap());
    let mut s0 = MixerSlot::new(0);
    s0.plugin = PluginState::from_raw(
        Some("Fruity Parametric EQ 2".into()),
        Some(Arc::from(&[1u8, 2][..])),
    );
    s0.set_mix(0.45);
    let mut s9 = MixerSlot::new(9);
    s9.plugin = PluginState::from_raw(Some("Fruity Limiter".into()), None);
    let mut s11 = MixerSlot::new(11);
    s11.plugin = PluginState::from_raw(Some("Maximus".into()), None);
    p.mixer.inserts[0].slots.push(s0);
    p.mixer.inserts[0].slots.push(s9);
    p.mixer.inserts[0].slots.push(s11);

    let raw = p.to_bytes().unwrap();
    let parsed = Project::from_bytes(&raw).unwrap();

    // Verify eid 53 slot count = 12 and post-slot eid 98 order (201 before 98)
    let f236 = parsed
        .raw_events()
        .iter()
        .position(|e| e.id == 236)
        .unwrap();
    assert!(parsed.raw_events()[f236..]
        .iter()
        .any(|e| e.id == 53 && e.payload.as_u32() == Some(12)));
    let pos_201 = parsed.raw_events()[f236..]
        .iter()
        .position(|e| e.id == 201)
        .unwrap();
    let pos_98 = parsed.raw_events()[f236..]
        .iter()
        .position(|e| e.id == 98)
        .unwrap();
    assert!(
        pos_201 < pos_98,
        "slot 0 PluginName must precede its closing eid 98"
    );

    let pop0: Vec<_> = parsed.mixer.inserts[0]
        .populated_slots()
        .map(|s| (s.index, s.plugin.name.as_str(), s.mix))
        .collect();
    assert_eq!(
        pop0,
        vec![
            (0, "Fruity Parametric EQ 2", Some(0.45)),
            (9, "Fruity Limiter", None),
            (11, "Maximus", None),
        ]
    );

    // Edit empty slot 1 on a post-slot-98 insert -> must place 201 BEFORE closing 98(1)
    let mut edited = parsed.clone();
    let slot1 = edited.mixer.inserts[0]
        .slots
        .iter_mut()
        .find(|s| s.index == 1)
        .unwrap();
    slot1.plugin = PluginState::from_raw(Some("Edison".to_string()), None);
    let edited_bytes = edited.to_bytes().unwrap();
    let reparsed = Project::from_bytes(&edited_bytes).unwrap();
    let slot1_after = reparsed.mixer.inserts[0]
        .slots
        .iter()
        .find(|s| s.index == 1)
        .unwrap();
    assert_eq!(slot1_after.plugin.name, "Edison");

    // 2. FL 12.1.0 stacked/grouped eid 233 track field (`raw_track = (group << 16) | (199 - track)`)
    let mut rec = vec![0u8; 32];
    rec[0..4].copy_from_slice(&9609i32.to_le_bytes());
    rec[4..6].copy_from_slice(&0x5000u16.to_le_bytes());
    rec[6..8].copy_from_slice(&15u16.to_le_bytes());
    rec[8..12].copy_from_slice(&36u32.to_le_bytes());
    let packed_track = (10i32 << 16) | (199 - 12);
    rec[12..16].copy_from_slice(&packed_track.to_le_bytes());
    rec[18..20].copy_from_slice(&0x0040u16.to_le_bytes());
    let (items, rem, trunc) = parse_playlist_items(&rec, PlaylistItemLayout::V32, 199, 100);
    assert_eq!((rem, trunc), (0, false));
    assert_eq!(items[0].track_index, Some(12));
    let mut re_encoded = Vec::new();
    items[0]
        .encode_into(PlaylistItemLayout::V32, 199, &mut re_encoded)
        .unwrap();
    assert_eq!(&re_encoded[12..16], &packed_track.to_le_bytes());

    // 3. PlaylistView (`eid 242`) 28B viewport layout (`scroll_x` f64@4, `zoom_x` f64@12, `scroll_y` i32@20, `track_height` i32@24)
    let mut pv_raw = vec![0u8; 28];
    pv_raw[4..12].copy_from_slice(&13231.424453347345f64.to_le_bytes());
    pv_raw[12..20].copy_from_slice(&8.0f64.to_le_bytes());
    pv_raw[20..24].copy_from_slice(&672i32.to_le_bytes());
    pv_raw[24..28].copy_from_slice(&16i32.to_le_bytes());
    let pv = PlaylistView::from_arc(Arc::from(pv_raw));
    assert_eq!(pv.scroll_x, 13231);
    assert!((pv.scroll_x_exact().unwrap() - 13231.424453347345).abs() < 1e-9);
    assert_eq!(pv.zoom_x, Some(8.0));
    assert_eq!(pv.scroll_y, 672);
    assert_eq!(pv.track_height(), Some(16));

    // 3b. Real FL 26 / DEFAULT_LFO_TAIL_112 AutomationLfo decoding (after sub-envelope block)
    let clip = openflp::AutomationClip::new(
        0,
        vec![openflp::AutomationPoint {
            position_delta: 0.0,
            value: 0.5,
            tension: 0.0,
            mode: openflp::AutomationCurveMode::SingleCurve,
            flag: 0,
        }],
    );
    let lfo = clip.lfo.expect("real 112B tail must decode AutomationLfo");
    assert_eq!(lfo.amount, 64);
    assert_eq!(lfo.mode, 0);
    assert_eq!(lfo.switch, 0);
    assert_eq!(lfo.speed, 45819);
    assert_eq!(lfo.phase, 0);

    // 4. Fl11 & Fl12.1 both omit eid 98 in legacy_mixer_slots
    assert!(openflp::FlVersion::parse("11.1.0")
        .unwrap()
        .uses_legacy_mixer_slots());
    assert!(openflp::FlVersion::parse("12.1.0")
        .unwrap()
        .uses_legacy_mixer_slots());
    assert!(!openflp::FlVersion::parse("12.5.1")
        .unwrap()
        .uses_legacy_mixer_slots());

    // 5. Trial/unlicensed eid 200 empty + eid 37 != 1 emits Warning diagnostic and preserves lossless round-trip
    let mut trial = Project::new_for_version(openflp::FlVersion::parse("25.2.3.5171").unwrap());
    trial.info.license_key = Some(String::new());
    let mut bytes = trial.to_bytes().unwrap();
    // Append eid 37 = 0x0d and eid 200 = "" (UTF-16LE NUL) inside FLdt chunk
    let extra = [37u8, 0x0d, 200u8, 2u8, 0u8, 0u8];
    bytes.extend_from_slice(&extra);
    let new_dt_len =
        (u32::from_le_bytes(bytes[18..22].try_into().unwrap()) + extra.len() as u32).to_le_bytes();
    bytes[18..22].copy_from_slice(&new_dt_len);
    let parsed_trial = Project::from_bytes(&bytes).unwrap();
    assert!(parsed_trial.diagnostics.iter().any(|d| {
        d.severity == openflp::Severity::Warning
            && d.event_id == Some(37)
            && d.message.contains("XOR obfuscation")
    }));
    assert_eq!(parsed_trial.to_bytes().unwrap(), bytes);
}
