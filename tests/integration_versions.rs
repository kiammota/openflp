//! Integration tests across synthetic FLP fixtures spanning FL Studio 10 through 2026.2 and post-known 27.0.

use openflp::{
    AutomationCurveMode, ChannelType, DiagnosticCode, MixerRoutingLayout, PlaylistClipKind,
    PlaylistItemLayout, Project, StringEncoding, VersionSeries,
};

struct FlpBuilder {
    ppq: u16,
    channel_count: u16,
    events: Vec<u8>,
}

impl FlpBuilder {
    fn new(ppq: u16, channel_count: u16) -> Self {
        Self {
            ppq,
            channel_count,
            events: Vec::new(),
        }
    }

    fn push_u8(&mut self, id: u8, val: u8) {
        self.events.push(id);
        self.events.push(val);
    }

    fn push_u16(&mut self, id: u8, val: u16) {
        self.events.push(id);
        self.events.extend_from_slice(&val.to_le_bytes());
    }

    fn push_3b(&mut self, id: u8, val: [u8; 3]) {
        self.events.push(id);
        self.events.extend_from_slice(&val);
    }

    fn push_u32(&mut self, id: u8, val: u32) {
        self.events.push(id);
        self.events.extend_from_slice(&val.to_le_bytes());
    }

    fn push_var(&mut self, id: u8, payload: &[u8]) {
        self.events.push(id);
        let mut len = payload.len();
        loop {
            let mut byte = (len & 0x7F) as u8;
            len >>= 7;
            if len != 0 {
                byte |= 0x80;
            }
            self.events.push(byte);
            if len == 0 {
                break;
            }
        }
        self.events.extend_from_slice(payload);
    }

    fn push_ansi(&mut self, id: u8, s: &str) {
        let mut buf = s.as_bytes().to_vec();
        buf.push(0);
        self.push_var(id, &buf);
    }

    fn push_utf16(&mut self, id: u8, s: &str) {
        let buf: Vec<u8> = s
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        self.push_var(id, &buf);
    }

    fn push_text(&mut self, id: u8, s: &str, u16_mode: bool) {
        if u16_mode {
            self.push_utf16(id, s);
        } else {
            self.push_ansi(id, s);
        }
    }

    fn build(self) -> Vec<u8> {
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

fn make_playlist_item(
    rec_size: usize,
    pos: i32,
    raw_item: u16,
    len: u32,
    raw_track: i32,
    unique_id: u32,
) -> Vec<u8> {
    let mut rec = vec![0u8; rec_size];
    rec[0..4].copy_from_slice(&pos.to_le_bytes());
    rec[4..6].copy_from_slice(&0x5000u16.to_le_bytes());
    rec[6..8].copy_from_slice(&raw_item.to_le_bytes());
    rec[8..12].copy_from_slice(&len.to_le_bytes());
    rec[12..16].copy_from_slice(&raw_track.to_le_bytes());
    rec[24..28].copy_from_slice(&(-1.0f32).to_le_bytes());
    rec[28..32].copy_from_slice(&(-1.0f32).to_le_bytes());
    if rec_size >= 36 {
        rec[32..36].copy_from_slice(&unique_id.to_le_bytes());
    }
    rec
}

fn make_note(pos: u32, flags: u16, ch: u16, dur: u32, key: i32, vel: u8) -> Vec<u8> {
    let mut n = Vec::with_capacity(24);
    n.extend_from_slice(&pos.to_le_bytes());
    n.extend_from_slice(&flags.to_le_bytes());
    n.extend_from_slice(&ch.to_le_bytes());
    n.extend_from_slice(&dur.to_le_bytes());
    n.extend_from_slice(&key.to_le_bytes());
    n.extend_from_slice(&120u16.to_le_bytes());
    n.push(64);
    n.push(0);
    n.push(64);
    n.push(vel);
    n.push(128);
    n.push(128);
    n
}

#[test]
fn parses_historical_eras_10_through_2026_1() {
    struct Case<'a> {
        ver: &'a str,
        u16_str: bool,
        ac_3b: bool,
        pl_rec: usize,
        expected_layout: PlaylistItemLayout,
        expected_series: VersionSeries,
        total_tracks: i32,
        mixer_params_len: usize,
        routing_bytes: Vec<u8>,
        expected_routing: MixerRoutingLayout,
    }

    let cases = [
        Case {
            ver: "10.9.0",
            u16_str: false,
            ac_3b: false,
            pl_rec: 32,
            expected_layout: PlaylistItemLayout::V32,
            expected_series: VersionSeries::Fl10,
            total_tracks: 199,
            mixer_params_len: 5,
            routing_bytes: vec![0; 105],
            expected_routing: MixerRoutingLayout::Fixed105,
        },
        Case {
            ver: "11.1.0",
            u16_str: false,
            ac_3b: false,
            pl_rec: 32,
            expected_layout: PlaylistItemLayout::V32,
            expected_series: VersionSeries::Fl11,
            total_tracks: 199,
            mixer_params_len: 5,
            routing_bytes: vec![0; 105],
            expected_routing: MixerRoutingLayout::Fixed105,
        },
        Case {
            ver: "12.5.0.59",
            u16_str: true,
            ac_3b: false,
            pl_rec: 32,
            expected_layout: PlaylistItemLayout::V32,
            expected_series: VersionSeries::Fl12,
            total_tracks: 199,
            mixer_params_len: 8,
            routing_bytes: vec![0; 105],
            expected_routing: MixerRoutingLayout::Fixed105,
        },
        Case {
            ver: "20.8.3.2304",
            u16_str: true,
            ac_3b: false,
            pl_rec: 32,
            expected_layout: PlaylistItemLayout::V32,
            expected_series: VersionSeries::Fl20,
            total_tracks: 500,
            mixer_params_len: 12,
            routing_bytes: vec![0; 127],
            expected_routing: MixerRoutingLayout::Fixed127,
        },
        Case {
            ver: "21.2.3.3988",
            u16_str: true,
            ac_3b: false,
            pl_rec: 60,
            expected_layout: PlaylistItemLayout::V60,
            expected_series: VersionSeries::Fl21,
            total_tracks: 500,
            mixer_params_len: 12,
            routing_bytes: vec![0; 127],
            expected_routing: MixerRoutingLayout::Fixed127,
        },
        Case {
            ver: "24.2.99.4720",
            u16_str: true,
            ac_3b: false,
            pl_rec: 80,
            expected_layout: PlaylistItemLayout::V80,
            expected_series: VersionSeries::Fl2024,
            total_tracks: 500,
            mixer_params_len: 12,
            routing_bytes: vec![1],
            expected_routing: MixerRoutingLayout::DynamicTrimmed,
        },
        Case {
            ver: "25.2.3.5171",
            u16_str: true,
            ac_3b: true,
            pl_rec: 80,
            expected_layout: PlaylistItemLayout::V80,
            expected_series: VersionSeries::Fl2025,
            total_tracks: 500,
            mixer_params_len: 12,
            routing_bytes: vec![1],
            expected_routing: MixerRoutingLayout::DynamicTrimmed,
        },
        Case {
            ver: "26.1.7.5654",
            u16_str: true,
            ac_3b: true,
            pl_rec: 88,
            expected_layout: PlaylistItemLayout::V88,
            expected_series: VersionSeries::Fl2026,
            total_tracks: 500,
            mixer_params_len: 12,
            routing_bytes: vec![1],
            expected_routing: MixerRoutingLayout::DynamicTrimmed,
        },
    ];

    for c in cases {
        let mut b = FlpBuilder::new(96, 2);
        b.push_ansi(199, c.ver);
        if c.ac_3b {
            b.push_3b(172, [1, 1, 0]);
        }
        b.push_u32(156, 128_000);
        b.push_u8(17, 3);
        b.push_u8(18, 4);
        b.push_text(194, "Test Song", c.u16_str);

        // Channel 0 (Sampler)
        b.push_u16(64, 0);
        b.push_u8(21, 0);
        let name_eid = if c.u16_str { 203 } else { 192 };
        b.push_text(name_eid, "Kick", c.u16_str);
        b.push_text(196, r"%FLStudioFactoryData%\Kick.wav", c.u16_str);
        b.push_u16(104, 1);

        // Channel 1 (AutomationClip)
        b.push_u16(64, 1);
        b.push_u8(21, 5);
        b.push_text(name_eid, "Filter Cutoff", c.u16_str);
        let mut auto_blob = vec![0u8; 21];
        auto_blob[17..21].copy_from_slice(&1u32.to_le_bytes());
        auto_blob.extend_from_slice(&0.0f64.to_le_bytes());
        auto_blob.extend_from_slice(&0.8f64.to_le_bytes());
        auto_blob.extend_from_slice(&0.0f32.to_le_bytes());
        auto_blob.extend_from_slice(&8u32.to_le_bytes()); // Smooth
        auto_blob.extend_from_slice(&[0u8; 112]);
        b.push_var(234, &auto_blob);

        // Pattern 1
        b.push_u16(65, 1);
        b.push_text(193, "Main Beat", c.u16_str);
        b.push_var(224, &make_note(0, 0x4008, 0, 48, 60, 110));

        // Arrangement 0
        b.push_u16(99, 0);
        b.push_text(241, "Arrangement", c.u16_str);
        let pl_item = make_playlist_item(c.pl_rec, 96, 0x5001, 192, c.total_tracks - 1, 7);
        b.push_var(233, &pl_item);

        // Mixer Insert 0 (Master) + Insert 1
        b.push_var(236, &vec![0u8; c.mixer_params_len]);
        b.push_text(204, "Master", c.u16_str);
        b.push_var(235, &c.routing_bytes);

        let project = Project::from_bytes(&b.build()).unwrap();
        assert_eq!(project.version_series(), c.expected_series, "ver={}", c.ver);
        assert_eq!(project.profile.playlist_item_layout, c.expected_layout);
        assert_eq!(project.profile.mixer_routing_layout, c.expected_routing);
        assert_eq!(
            project.profile.string_encoding,
            if c.u16_str {
                StringEncoding::Utf16Le
            } else {
                StringEncoding::Ansi
            }
        );
        assert!((project.tempo() - 128.0).abs() < 1e-6);
        assert_eq!(project.info.time_signature.numerator, 3);
        assert_eq!(project.info.time_signature.denominator, 4);
        assert_eq!(project.channels().len(), 2);
        assert_eq!(project.channels()[0].name(), "Kick");
        assert_eq!(project.channels()[0].mixer_track, Some(1));
        assert_eq!(
            project.channels()[1].channel_type,
            ChannelType::AutomationClip
        );
        assert_eq!(project.patterns().len(), 1);
        assert_eq!(project.patterns()[0].notes.len(), 1);
        assert!(project.patterns()[0].notes[0].is_slide());
        assert_eq!(project.automations().len(), 1);
        assert_eq!(
            project.automations()[0].points[0].mode,
            AutomationCurveMode::Smooth
        );
        assert_eq!(project.arrangements()[0].items.len(), 1);
        assert_eq!(
            project.arrangements()[0].items[0].kind,
            PlaylistClipKind::Pattern(1)
        );
        assert_eq!(project.arrangements()[0].items[0].track_index, Some(1));
    }
}

#[test]
fn supports_fl_2026_2_25_mixer_slots_synthetically() {
    let mut b = FlpBuilder::new(96, 0);
    b.push_ansi(199, "26.2.0.5800");
    b.push_3b(172, [1, 1, 0]);
    b.push_u32(156, 140_000);

    // Master insert with 25 dynamic effect slots (0..24)
    b.push_var(236, &[0u8; 12]);
    b.push_utf16(204, "Master");
    for slot in 0..25u16 {
        b.push_u16(98, slot);
        if slot == 24 {
            b.push_utf16(201, "Pressure");
            b.push_var(213, &[1, 2, 3, 4]);
        }
    }
    b.push_var(235, &[0]);

    let project = Project::from_bytes(&b.build()).unwrap();
    assert_eq!(project.profile.max_mixer_slots, 25);
    assert_eq!(project.mixer.inserts[0].slots.len(), 25);
    let last_slot = &project.mixer.inserts[0].slots[24];
    assert_eq!(last_slot.index, 24);
    assert_eq!(last_slot.plugin.display_name(), "Pressure");
}

#[test]
fn emits_diagnostics_for_post_known_and_missing_version() {
    let mut future = FlpBuilder::new(96, 0);
    future.push_ansi(199, "27.0.0.9999");
    future.push_3b(172, [1, 1, 0]);
    let proj_future = Project::from_bytes(&future.build()).unwrap();
    assert_eq!(proj_future.version_series(), VersionSeries::PostKnown);
    assert!(proj_future
        .diagnostics()
        .iter()
        .any(|d| d.code == DiagnosticCode::PostKnownVersion));

    let mut no_ver = FlpBuilder::new(96, 0);
    no_ver.push_u32(156, 120_000);
    let proj_no_ver = Project::from_bytes(&no_ver.build()).unwrap();
    assert_eq!(proj_no_ver.version_series(), VersionSeries::Unknown);
    assert!(proj_no_ver
        .diagnostics()
        .iter()
        .any(|d| d.code == DiagnosticCode::UnknownVersion));
}
