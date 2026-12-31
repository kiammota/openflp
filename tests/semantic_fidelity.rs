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
    w.utf16(196, r"%FLStudioFactoryData%\Data\Patches\Snare.wav");
    w.var(251, &[10, 0, 0, 0, 200, 0, 0, 0]); // loop points (10, 200)

    // Channel 1: Fruity Wrapper VST3 generator
    w.u16(64, 1);
    w.u8(21, 2);
    w.utf16(201, "Fruity Wrapper");
    w.utf16(203, "Serum Lead");
    w.u16(104, 3);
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
    auto.extend_from_slice(&[0u8; 112]);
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

    w.u32(148, (8u32 << 24) | 768);
    w.u8(33, 5);
    w.u8(34, 4);
    w.utf16(205, "5/4 Bridge");

    // Mixer inserts 0..=3 + eid 225 params (volume, pan, stereo sep, send, slot enable/mix)
    w.u16(103, 4);
    for ins in 0..4usize {
        w.var(236, &[0, 0, 0, 0, 0x0c, 0, 0, 0, 0, 0, 0, 0]);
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

    // Channels
    let ch0 = &proj.channels[0];
    assert_eq!(ch0.name(), "Snare Tight");
    assert_eq!(ch0.mixer_track, Some(2));
    assert!((ch0.pan.unwrap() - (-0.25)).abs() < 1e-4);
    assert!((ch0.volume.unwrap() - 0.5).abs() < 1e-4);
    assert_eq!(ch0.raw_pitch, Some(300));
    assert_eq!(ch0.root_note, Some(62));
    assert_eq!(ch0.fine_tune_cents, Some(-25));
    assert_eq!(ch0.loop_points, Some((10, 200)));
    assert_eq!(
        ch0.sample.as_ref().unwrap().macro_prefix,
        Some(PathMacro::FactoryData)
    );

    let ch1 = &proj.channels[1];
    assert_eq!(ch1.channel_type, ChannelType::Generator);
    assert_eq!(ch1.plugin.kind, PluginKind::FruityWrapper);
    assert_eq!(ch1.plugin.display_name(), "Serum");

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

    // Mixer
    assert_eq!(proj.mixer.declared_insert_count, Some(4));
    let ins2 = &proj.mixer.inserts[2];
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
    assert_eq!(proj.automations[0].targets.len(), 1);
    assert_eq!(proj.automation_links[0].kind, LinkKind::AutomationClip);
    assert_eq!(proj.automation_links[0].formula.as_deref(), Some("1-Input"));
    assert!(proj.automation_links[0].smoothing);
}
