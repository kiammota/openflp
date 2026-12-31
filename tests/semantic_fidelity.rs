//! End-to-end semantic fidelity tests verifying concrete musical values across all project domains.

use openflp::{
    AutomationCurveMode, AutomationTarget, ChannelType, LinkKind, PathMacro, PlaylistClipKind,
    PluginKind, Project, TimeMarkerAction,
};

struct FlpWriter {
    ppq: u16,
    channel_count: u16,
    events: Vec<u8>,
}

impl FlpWriter {
    fn new(ppq: u16, channel_count: u16) -> Self {
        Self {
            ppq,
            channel_count,
            events: Vec::new(),
        }
    }

    fn u8(&mut self, id: u8, v: u8) {
        self.events.extend_from_slice(&[id, v]);
    }

    fn u16(&mut self, id: u8, v: u16) {
        self.events.push(id);
        self.events.extend_from_slice(&v.to_le_bytes());
    }

    fn three(&mut self, id: u8, v: [u8; 3]) {
        self.events.push(id);
        self.events.extend_from_slice(&v);
    }

    fn u32(&mut self, id: u8, v: u32) {
        self.events.push(id);
        self.events.extend_from_slice(&v.to_le_bytes());
    }

    fn var(&mut self, id: u8, bytes: &[u8]) {
        self.events.push(id);
        let mut len = bytes.len();
        loop {
            let mut b = (len & 0x7F) as u8;
            len >>= 7;
            if len != 0 {
                b |= 0x80;
            }
            self.events.push(b);
            if len == 0 {
                break;
            }
        }
        self.events.extend_from_slice(bytes);
    }

    fn ansi(&mut self, id: u8, s: &str) {
        let mut b = s.as_bytes().to_vec();
        b.push(0);
        self.var(id, &b);
    }

    fn utf16(&mut self, id: u8, s: &str) {
        let b: Vec<u8> = s
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        self.var(id, &b);
    }

    fn finish(self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"FLhd");
        out.extend_from_slice(&6u32.to_le_bytes());
        out.extend_from_slice(&0i16.to_le_bytes());
        out.extend_from_slice(&self.channel_count.to_le_bytes());
        out.extend_from_slice(&self.ppq.to_le_bytes());
        out.extend_from_slice(b"FLdt");
        out.extend_from_slice(&(self.events.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.events);
        out
    }
}

#[test]
fn verifies_concrete_musical_values_end_to_end() {
    let mut w = FlpWriter::new(192, 3);
    w.ansi(199, "26.1.7.5654");
    w.three(172, [1, 1, 0]);
    w.u32(156, 138_500); // 138.5 BPM
    w.u8(17, 7); // 7/8
    w.u8(18, 2); // 2 steps/beat (7/8)
    w.u8(11, 24); // swing 24
    w.u16(80, (-200i16) as u16); // -200 cents main pitch
    w.utf16(194, "Semantic Fixture");
    w.utf16(207, "OpenFLP Suite");
    let mut ts = [0u8; 16];
    ts[0..8].copy_from_slice(&46000.5f64.to_le_bytes());
    ts[8..16].copy_from_slice(&0.25f64.to_le_bytes());
    w.var(237, &ts);

    // Init controls (eid 216): channel 0 volume initialized to 9600
    let mut init_rec = Vec::new();
    init_rec.extend_from_slice(&0u32.to_le_bytes());
    init_rec.extend_from_slice(&0x0000_0011u32.to_le_bytes());
    init_rec.extend_from_slice(&9600i32.to_le_bytes());
    w.var(216, &init_rec);

    // Automation link (eid 227) + formula (eid 230): channel 2 automation -> channel 0 volume
    let mut link = vec![0u8; 20];
    link[0..2].copy_from_slice(&0u16.to_le_bytes());
    link[2..4].copy_from_slice(&2u16.to_le_bytes());
    link[8..12].copy_from_slice(&0x0000_0011u32.to_le_bytes());
    link[12] = 0x02; // smoothing enabled
    w.var(227, &link);
    w.utf16(230, "1-Input");

    // Channel 0: Sampler with pan=-0.25 (4800), vol=0.5 (6400), pitch=+300 cents, mixer=2, sample macro
    w.u16(64, 0);
    w.u8(21, 0);
    w.utf16(203, "Snare Tight");
    w.u16(104, 2);
    w.u32(135, 62); // D5 root
    w.u32(142, (-25i32) as u32); // -25 cents fine tune
    let mut levels = vec![0u8; 24];
    levels[0..4].copy_from_slice(&4800i32.to_le_bytes());
    levels[4..8].copy_from_slice(&6400i32.to_le_bytes());
    levels[8..12].copy_from_slice(&300i32.to_le_bytes());
    w.var(219, &levels);
    w.u32(143, 9); // RESAMPLE | USE_LOOP
    let mut ch_params = vec![0u8; 168];
    ch_params[83] = 2; // declick mode 2
    ch_params[68..72].copy_from_slice(&36i32.to_le_bytes()); // key_range low C3
    ch_params[72..76].copy_from_slice(&84i32.to_le_bytes()); // key_range high C7
    ch_params[96..100].copy_from_slice(&384.0f32.to_le_bytes()); // 2 beats stretch
    ch_params[100..104].copy_from_slice(&(-200i32).to_le_bytes());
    ch_params[108..112].copy_from_slice(&(-1i32).to_le_bytes()); // Realtime stretch
    ch_params[128..136].copy_from_slice(&0.0f64.to_le_bytes());
    ch_params[136..144].copy_from_slice(&1.0f64.to_le_bytes());
    ch_params[144..152].copy_from_slice(&0.125f64.to_le_bytes());
    w.var(215, &ch_params);

    let mut env = [0u8; 68];
    let env_vals = [
        4i32, -1, 100, 500, 20000, 30000, 96, 1500, 0, 100, 20000, 42, 32950, 1, 16, -24, 32,
    ];
    for (idx, val) in env_vals.iter().enumerate() {
        env[idx * 4..idx * 4 + 4].copy_from_slice(&val.to_le_bytes());
    }
    w.var(218, &env);
    w.utf16(196, r"%FLStudioFactoryData%\Data\Patches\Snare.wav");
    w.var(251, &[10, 0, 0, 0, 200, 0, 0, 0]); // loop points (10, 200)

    // Channel 1: Fruity Wrapper VST3 generator + WindowPositions CPU flags (eid 212)
    w.u16(64, 1);
    w.u8(21, 2);
    w.utf16(201, "Fruity Wrapper");
    w.utf16(203, "Serum Lead");
    w.u16(104, 3);
    let mut win212 = vec![0u8; 20];
    win212[16] = 0x60; // threaded (0x40) | smart_disable (0x20)
    w.var(212, &win212);
    let mut wrap = Vec::new();
    wrap.extend_from_slice(&12u32.to_le_bytes());
    wrap.extend_from_slice(&54u32.to_le_bytes());
    wrap.extend_from_slice(&5u64.to_le_bytes());
    wrap.extend_from_slice(b"Serum");
    w.var(213, &wrap);

    // Channel 2: Automation Clip
    w.u16(64, 2);
    w.u8(21, 5);
    w.utf16(203, "Snare Vol Env");
    let mut auto = vec![0u8; 21];
    auto[17..21].copy_from_slice(&2u32.to_le_bytes());
    auto.extend_from_slice(&0.0f64.to_le_bytes());
    auto.extend_from_slice(&0.2f64.to_le_bytes());
    auto.extend_from_slice(&0.0f32.to_le_bytes());
    auto.extend_from_slice(&0u32.to_le_bytes()); // SingleCurve
    auto.extend_from_slice(&8.0f64.to_le_bytes());
    auto.extend_from_slice(&0.9f64.to_le_bytes());
    auto.extend_from_slice(&(-0.5f32).to_le_bytes());
    auto.extend_from_slice(&2u32.to_le_bytes()); // Hold
    let mut tail = vec![0u8; 112];
    // LFO values start at tail[12..56] when env_count=0
    tail[12] = 0x02; // flags: global phase
    tail[16..20].copy_from_slice(&(-1i32).to_le_bytes()); // switch: on
    tail[32..36].copy_from_slice(&45819i32.to_le_bytes()); // speed: 1 cycle/beat
    auto[4..8].copy_from_slice(&64i32.to_le_bytes()); // amount: 64
    auto.extend_from_slice(&tail);
    w.var(234, &auto);

    // Pattern 1: 2 notes (one slide, one normal)
    w.u16(65, 1);
    w.utf16(193, "Main Riff");
    w.u32(164, 768);
    let mut notes = Vec::new();
    // note 0: pos=0, flags=0x4000, ch=1, dur=192, key=60, vel=112
    notes.extend_from_slice(&0u32.to_le_bytes());
    notes.extend_from_slice(&0x4000u16.to_le_bytes());
    notes.extend_from_slice(&1u16.to_le_bytes());
    notes.extend_from_slice(&192u32.to_le_bytes());
    notes.extend_from_slice(&60i32.to_le_bytes());
    notes.extend_from_slice(&120u16.to_le_bytes());
    notes.extend_from_slice(&[64, 0, 64, 112, 128, 128]);
    // note 1: pos=192, flags=0x4008 (slide), ch=1, dur=96, key=67, vel=95
    notes.extend_from_slice(&192u32.to_le_bytes());
    notes.extend_from_slice(&0x4008u16.to_le_bytes());
    notes.extend_from_slice(&1u16.to_le_bytes());
    notes.extend_from_slice(&96u32.to_le_bytes());
    notes.extend_from_slice(&67i32.to_le_bytes());
    notes.extend_from_slice(&120u16.to_le_bytes());
    notes.extend_from_slice(&[64, 0, 64, 95, 128, 128]);
    w.var(224, &notes);

    // Arrangement 0 + PlaylistItems (88B) + TimeMarker
    w.u16(99, 0);
    w.utf16(241, "Main Arrangement");
    let mut pl = vec![0u8; 88 * 2];
    // clip 0: Pattern 1 at pos=384, len=768, track 1 (499), gain=0.8, fade_in=16.0
    pl[0..4].copy_from_slice(&384i32.to_le_bytes());
    pl[4..6].copy_from_slice(&0x5000u16.to_le_bytes());
    pl[6..8].copy_from_slice(&0x5001u16.to_le_bytes());
    pl[8..12].copy_from_slice(&768u32.to_le_bytes());
    pl[12..16].copy_from_slice(&499i32.to_le_bytes());
    pl[24..28].copy_from_slice(&(-1.0f32).to_le_bytes());
    pl[28..32].copy_from_slice(&(-1.0f32).to_le_bytes());
    pl[32..36].copy_from_slice(&100u32.to_le_bytes());
    pl[36..40].copy_from_slice(&16.0f32.to_le_bytes());
    pl[52..56].copy_from_slice(&0.8f32.to_le_bytes());
    pl[64..72].copy_from_slice(&1.0f64.to_le_bytes());
    // clip 1: Channel 2 automation clip at pos=0, len=1536, track 2 (498), muted
    let c1 = &mut pl[88..176];
    c1[0..4].copy_from_slice(&0i32.to_le_bytes());
    c1[4..6].copy_from_slice(&0x5000u16.to_le_bytes());
    c1[6..8].copy_from_slice(&2u16.to_le_bytes());
    c1[8..12].copy_from_slice(&1536u32.to_le_bytes());
    c1[12..16].copy_from_slice(&498i32.to_le_bytes());
    c1[18..20].copy_from_slice(&0x2000u16.to_le_bytes());
    c1[24..28].copy_from_slice(&0.0f32.to_le_bytes());
    c1[28..32].copy_from_slice(&16.0f32.to_le_bytes());
    c1[32..36].copy_from_slice(&101u32.to_le_bytes());
    c1[52..56].copy_from_slice(&1.0f32.to_le_bytes());
    c1[64..72].copy_from_slice(&1.0f64.to_le_bytes());
    w.var(233, &pl);

    let mut tr1 = vec![0u8; 70];
    tr1[0..4].copy_from_slice(&1u32.to_le_bytes());
    tr1[12] = 1; // enabled
    tr1[22..26].copy_from_slice(&2i32.to_le_bytes()); // perf motion
    tr1[46] = 1; // grouped
    tr1[49..53].copy_from_slice(&3i32.to_le_bytes()); // instrument link
    tr1[53..57].copy_from_slice(&(-1i32).to_le_bytes());
    tr1[57..61].copy_from_slice(&1i32.to_le_bytes()); // linked to channel 1
    tr1[61] = 1; // not collapsed
    w.var(238, &tr1);
    w.utf16(239, "Lead Lane");

    w.u32(148, (8u32 << 24) | 768);
    w.u8(33, 5);
    w.u8(34, 4);
    w.utf16(205, "5/4 Bridge");

    // Mixer inserts 0..=3 + eid 225 params (volume, pan, stereo sep, send, slot enable/mix)
    w.u16(103, 4);
    for ins in 0..4usize {
        let mut mx = [0u8; 12];
        mx[4] = 0x0C; // enabled + slots_enabled
        if ins == 2 {
            mx[0..4].copy_from_slice(&4.5f32.to_le_bytes()); // latency_out_ms
            mx[5] = 0x0C; // separator (0x04) | mute_lock (0x08)
            mx[8..12].copy_from_slice(&(-1.25f32).to_le_bytes()); // latency_in_ms
        }
        w.var(236, &mx);
        if ins == 2 {
            w.utf16(204, "Snare Bus");
            w.u16(98, 0);
            w.utf16(201, "Fruity Limiter");
            w.var(213, &[9, 8, 7]);
            w.var(235, &[1, 0, 0, 1]); // routed to Master(0) and Insert 3
        } else {
            w.var(235, &[1]);
        }
    }

    let mut mp = Vec::new();
    let push_mp = |buf: &mut Vec<u8>, target: u32, val: i32| {
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&target.to_le_bytes());
        buf.extend_from_slice(&val.to_le_bytes());
    };
    push_mp(&mut mp, (0x7000 + 2 * 64) << 16 | 0x1fc0, 6400); // Insert 2 vol = 0.5
    push_mp(&mut mp, (0x7000 + 2 * 64) << 16 | 0x1fc1, 3200); // Insert 2 pan = +0.5
    push_mp(&mut mp, (0x7000 + 2 * 64) << 16 | 0x1fc2, -32); // Insert 2 stereo sep = -0.5
    push_mp(&mut mp, (0x7000 + 2 * 64) << 16 | 0x2003, 6400); // Insert 2 -> Insert 3 send = 0.5
    push_mp(&mut mp, (0x7000 + 2 * 64) << 16 | 0x1f00, 1); // Slot 0 enabled
    push_mp(&mut mp, (0x7000 + 2 * 64) << 16 | 0x1f01, 9600); // Slot 0 mix = 0.75
    w.var(225, &mp);

    let proj = Project::from_bytes(&w.finish()).unwrap();

    // Verify concrete values across every domain
    assert_eq!(proj.ppq(), 192);
    assert!((proj.tempo() - 138.5).abs() < 1e-6);
    assert_eq!(proj.info.time_signature.numerator, 7);
    assert_eq!(proj.info.time_signature.denominator, 2);
    assert_eq!(proj.info.shuffle, 24);
    assert_eq!(proj.info.main_pitch, Some(-200));
    let wt = proj.info.work_time.expect("work_time decoded");
    assert!((wt.started_days - 46000.5).abs() < 1e-9);
    assert!((wt.spent_days - 0.25).abs() < 1e-9);

    // Channels
    let ch0 = &proj.channels[0];
    assert_eq!(ch0.name(), "Snare Tight");
    assert_eq!(ch0.mixer_track, Some(2));
    assert!((ch0.pan.unwrap() - (-0.25)).abs() < 1e-4);
    assert!((ch0.volume.unwrap() - 0.5).abs() < 1e-4);
    assert_eq!(ch0.raw_pitch, Some(300));
    assert_eq!(ch0.root_note, Some(62));
    assert_eq!(ch0.fine_tune_cents, Some(-25));
    assert_eq!(ch0.sampler_flags, Some(9));
    assert_eq!(ch0.loop_points, Some((10, 200)));
    assert_eq!(ch0.loop_points_i64, Some((10, 200)));
    let p0 = ch0.params.as_ref().expect("channel params decoded");
    assert_eq!(p0.declick_mode, Some(2));
    assert_eq!(p0.key_range, Some([36, 84]));
    assert_eq!(p0.stretch_mode, Some(-1));
    assert_eq!(p0.stretch_pitch_cents, Some(-200));
    assert!((p0.sample_start_offset.unwrap() - 0.125).abs() < 1e-9);
    assert!(ch0.envelopes[0].enabled);
    assert_eq!(ch0.envelopes[0].attack, 500);
    assert_eq!(ch0.envelopes[0].sustain, 96);
    assert_eq!(ch0.envelopes[0].lfo_amount, 42);
    assert_eq!(ch0.envelopes[0].lfo_shape, 1);
    assert_eq!(ch0.envelopes[0].release_tension, 32);
    assert_eq!(
        ch0.sample.as_ref().unwrap().macro_prefix,
        Some(PathMacro::FactoryData)
    );

    let ch1 = &proj.channels[1];
    assert_eq!(ch1.channel_type, ChannelType::Generator);
    assert_eq!(ch1.plugin.kind, PluginKind::FruityWrapper);
    assert_eq!(ch1.plugin.display_name(), "Serum");
    assert_eq!(ch1.plugin.cpu_threaded, Some(true));
    assert_eq!(ch1.plugin.cpu_smart_disable, Some(true));

    // Pattern & Notes
    let pat = &proj.patterns[0];
    assert_eq!(pat.name, "Main Riff");
    assert_eq!(pat.length, Some(768));
    assert_eq!(pat.notes.len(), 2);
    assert_eq!(pat.notes[0].key, 60);
    assert_eq!(pat.notes[0].duration, 192);
    assert_eq!(pat.notes[0].velocity, 112);
    assert!(!pat.notes[0].is_slide());
    assert!(pat.notes[1].is_slide());
    assert_eq!(pat.notes[1].key, 67);

    // Playlist
    let arr = proj.primary_arrangement().unwrap();
    assert_eq!(arr.items.len(), 2);
    assert_eq!(arr.items[0].kind, PlaylistClipKind::Pattern(1));
    assert_eq!(arr.items[0].position, 384);
    assert_eq!(arr.items[0].track_index, Some(1));
    assert!((arr.items[0].fade_in.unwrap() - 16.0).abs() < 1e-4);
    assert!((arr.items[0].gain.unwrap() - 0.8).abs() < 1e-4);
    assert_eq!(arr.items[1].kind, PlaylistClipKind::Channel(2));
    assert!(arr.items[1].is_muted());
    assert_eq!(arr.markers.len(), 1);
    assert_eq!(arr.markers[0].action, TimeMarkerAction::TimeSignature);
    assert_eq!(arr.markers[0].numerator, Some(5));
    assert_eq!(arr.tracks.len(), 1);
    assert_eq!(arr.tracks[0].name.as_deref(), Some("Lead Lane"));
    assert_eq!(arr.tracks[0].grouped, Some(true));
    assert_eq!(arr.tracks[0].collapsed, Some(false));
    let link0 = arr.tracks[0].track_link.expect("track link");
    assert_eq!(link0.kind, 3);
    assert_eq!(link0.channel_index, Some(1));
    assert_eq!(arr.tracks[0].performance.unwrap().motion, 2);

    // Mixer
    assert_eq!(proj.mixer.declared_insert_count, Some(4));
    let ins2 = &proj.mixer.inserts[2];
    assert_eq!(ins2.is_enabled(), Some(true));
    assert_eq!(ins2.is_separator(), Some(true));
    assert_eq!(ins2.is_mute_locked(), Some(true));
    assert!((ins2.latency_out_ms.unwrap() - 4.5).abs() < 1e-4);
    assert!((ins2.latency_in_ms.unwrap() - (-1.25)).abs() < 1e-4);
    assert_eq!(ins2.name.as_deref(), Some("Snare Bus"));
    assert_eq!(ins2.routed_to, vec![0, 3]);
    assert!((ins2.volume.unwrap() - 0.5).abs() < 1e-4);
    assert!((ins2.pan.unwrap() - 0.5).abs() < 1e-4);
    assert!((ins2.stereo_separation.unwrap() - (-0.5)).abs() < 1e-4);
    assert_eq!(ins2.sends.len(), 1);
    assert_eq!(ins2.sends[0].target, 3);
    assert!((ins2.sends[0].level - 0.5).abs() < 1e-4);
    assert_eq!(ins2.slots[0].enabled, Some(true));
    assert!((ins2.slots[0].mix.unwrap() - 0.75).abs() < 1e-4);
    assert_eq!(ins2.slots[0].plugin.display_name(), "Fruity Limiter");

    // Automation & Links
    assert_eq!(proj.init_controls.len(), 1);
    assert_eq!(
        proj.init_controls[0].target,
        AutomationTarget::Channel {
            channel: 0,
            param_id: 0x0011
        }
    );
    assert_eq!(proj.automations.len(), 1);
    assert_eq!(proj.automations[0].points.len(), 2);
    assert_eq!(
        proj.automations[0].points[1].mode,
        AutomationCurveMode::Hold
    );
    let lfo = proj.automations[0].lfo.expect("automation lfo decoded");
    assert_eq!(lfo.amount, 64);
    assert_eq!(lfo.switch, -1);
    assert_eq!(lfo.speed, 45819);
    assert_eq!(lfo.flags, 0x02);
    assert_eq!(proj.automations[0].targets.len(), 1);
    assert_eq!(proj.automation_links[0].kind, LinkKind::AutomationClip);
    assert_eq!(proj.automation_links[0].formula.as_deref(), Some("1-Input"));
    assert!(proj.automation_links[0].smoothing);
}

#[test]
fn decodes_legacy_0x2000_automation_remote_and_init_targets_plus_ilshared_macro() {
    use openflp::SampleReference;

    let mut w = FlpWriter::new(96, 2);
    w.ansi(199, "20.9.2.2963");
    w.u32(156, 177_000);

    // InitControls (eid 216) using FL < 24.2 `0x2000` place base: Insert 4, Slot 6 (`0x2106`), param `0x1f01`
    let mut init_rec = Vec::new();
    init_rec.extend_from_slice(&0u32.to_le_bytes());
    init_rec.extend_from_slice(&0x2106_1f01u32.to_le_bytes());
    init_rec.extend_from_slice(&12800i32.to_le_bytes());
    w.var(216, &init_rec);

    // RemoteControllerLink (eid 226) targeting Insert 1 (`0x2040`), param `0x1fc0`
    let mut remote = vec![0u8; 20];
    remote[0..4].copy_from_slice(&1u32.to_le_bytes());
    remote[8..12].copy_from_slice(&0x2040_1fc0u32.to_le_bytes());
    w.var(226, &remote);

    // AutomationLink (eid 227) binding channel 1 to Insert 0 Slot 1 (`0x2001`), param `0x1f01`
    let mut link = vec![0u8; 20];
    link[2..4].copy_from_slice(&1u16.to_le_bytes());
    link[8..12].copy_from_slice(&0x2001_1f01u32.to_le_bytes());
    w.var(227, &link);

    // Ch 0 Sampler using %ILSharedData% macro
    w.u16(64, 0);
    w.u8(21, 0);
    w.utf16(196, r"%ILSharedData%Drum Kits\Kick.wav");
    w.utf16(203, "Kick");

    // Ch 1 Automation Clip
    w.u16(64, 1);
    w.u8(21, 5);
    w.utf16(203, "PEQ2 Mix");
    let mut auto_bytes = vec![0u8; 21 + 24 + 112];
    auto_bytes[17..21].copy_from_slice(&1u32.to_le_bytes());
    w.var(234, &auto_bytes);

    let bytes = w.finish();
    let proj = Project::from_bytes(&bytes).unwrap();

    assert_eq!(
        proj.init_controls[0].target,
        AutomationTarget::Mixer {
            insert: 4,
            slot: 6,
            param_id: 0x1f01,
        }
    );
    assert_eq!(
        proj.remote_links[0].target,
        Some(AutomationTarget::Mixer {
            insert: 1,
            slot: 0,
            param_id: 0x1fc0,
        })
    );
    let expected_link_target = AutomationTarget::Mixer {
        insert: 0,
        slot: 1,
        param_id: 0x1f01,
    };
    assert_eq!(proj.automation_links[0].target, expected_link_target);
    assert_eq!(proj.automations[0].targets, vec![expected_link_target]);

    let samp = proj.channels[0].sample.as_ref().unwrap();
    assert_eq!(samp.macro_token(), Some("%ILSharedData%"));
    assert!(!samp.is_absolute_host_path());
    assert_eq!(
        SampleReference::new(0, r"C:\Samples\Kick.wav".into()).macro_token(),
        None
    );
}

#[test]
fn mixer_headers_belong_to_the_insert_following_the_previous_routing() {
    let mut w = FlpWriter::new(192, 0);
    w.ansi(199, "26.2.0");
    w.u16(64, 0);
    w.u8(21, 0);
    w.u32(155, 17);
    w.u32(128, 0xff332211);
    w.var(221, &[0, 0, 0, 0, 20, 0, 0, 0, 0]);
    w.u8(51, 0);
    w.u16(103, 2);
    w.u8(42, 0);
    w.var(236, &[0; 12]);
    w.var(235, &[0, 1]);
    w.u32(147, 0);
    w.utf16(204, "Drum bus");
    w.u32(149, 0xff332211);
    w.u8(42, 1);
    w.var(236, &[0; 12]);
    w.var(235, &[1, 0]);

    let project = Project::from_bytes(&w.finish()).unwrap();
    assert_eq!(project.channels[0].color.unwrap().raw, 0xff332211);
    assert_eq!(project.channels[0].polyphony.unwrap().slide_time, 20);
    assert_eq!(project.mixer.inserts.len(), 2);
    assert_eq!(project.mixer.inserts[0].name, None);
    assert_eq!(project.mixer.inserts[0].routed_to, vec![1]);
    assert_eq!(project.mixer.inserts[0].output, Some(0));
    assert_eq!(project.mixer.inserts[1].output, None);
    assert_eq!(project.mixer.inserts[1].name.as_deref(), Some("Drum bus"));
    assert_eq!(project.mixer.inserts[1].flags_byte, Some(1));
    assert_eq!(project.mixer.inserts[1].routed_to, vec![0]);
}

#[test]
fn real_automation_with_empty_envelope_reads_and_writes_lfo() {
    let mut raw = vec![0; 21 + 48 + 40];
    raw[21 + 36..21 + 40].copy_from_slice(&5u32.to_le_bytes());
    raw[21 + 40..21 + 44].copy_from_slice(&3u32.to_le_bytes());
    raw[21 + 48] = 2;
    raw[21 + 52..21 + 56].copy_from_slice(&(-1i32).to_le_bytes());
    raw[21 + 68..21 + 72].copy_from_slice(&45819i32.to_le_bytes());
    let lfo = openflp::automation::parse_automation_lfo(&raw, 0).unwrap();
    assert_eq!((lfo.flags, lfo.switch, lfo.speed), (2, -1, 45819));

    let mut clip = openflp::AutomationClip::new(0, Vec::new());
    clip.raw_data = raw.into();
    clip.lfo = Some(lfo);
    let bytes = clip.to_bytes();
    assert_eq!(
        openflp::automation::parse_automation_lfo(&bytes, 0),
        Some(lfo)
    );
}

#[test]
fn current_mixer_insert_uses_the_reserved_parameter_place() {
    let mut w = FlpWriter::new(192, 0);
    w.ansi(199, "26.2.0");
    w.u16(103, 3);
    for _ in 0..3 {
        w.u8(42, 0);
        w.var(236, &[0; 12]);
        w.var(235, &[0]);
    }
    let mut parameters = Vec::new();
    parameters.extend_from_slice(&0u32.to_le_bytes());
    parameters.extend_from_slice(&(((0x7000u32 + 501 * 64) << 16) | 0x1fc0).to_le_bytes());
    parameters.extend_from_slice(&8000i32.to_le_bytes());
    w.var(225, &parameters);
    let project = Project::from_bytes(&w.finish()).unwrap();
    assert_eq!(project.mixer.inserts[2].volume_raw, Some(8000));
}
