//! Channel Rack models: samplers, generators, layers, audio clips, and automation channels.
//!
//! Each channel is introduced in `FLdt` by `eid 64` (`NewChannel`), typed via [`ChannelType`],
//! and stores both decoded semantic fields (name, color, volume/pan/pitch, mixer assignment,
//! sample reference, plugin state, envelopes, polyphony) and preserved raw struct blocks (`Arc<[u8]>`).

use std::sync::Arc;

use crate::plugins::PluginState;
use crate::samples::SampleReference;

/// Semantic type of a Channel Rack entry (from event `21`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ChannelType {
    /// `0` — Standard Sampler channel.
    Sampler,
    /// `1` — Legacy TS404 / internal synth (historic FL versions).
    Ts404,
    /// `2` — Instrument / Generator plugin channel.
    Generator,
    /// `3` — Layer channel driving child channels.
    Layer,
    /// `4` — Playlist Audio Clip channel.
    AudioClip,
    /// `5` — Playlist Automation Clip channel.
    AutomationClip,
    /// Unrecognized raw channel type byte.
    Unknown(u8),
}

impl ChannelType {
    /// Maps raw byte from event `21` to `ChannelType`.
    pub const fn from_u8(val: u8) -> Self {
        match val {
            0 => Self::Sampler,
            1 => Self::Ts404,
            2 => Self::Generator,
            3 => Self::Layer,
            4 => Self::AudioClip,
            5 => Self::AutomationClip,
            other => Self::Unknown(other),
        }
    }

    /// Converts `ChannelType` back into its raw event `21` byte.
    pub const fn to_u8(self) -> u8 {
        match self {
            Self::Sampler => 0,
            Self::Ts404 => 1,
            Self::Generator => 2,
            Self::Layer => 3,
            Self::AudioClip => 4,
            Self::AutomationClip => 5,
            Self::Unknown(v) => v,
        }
    }
}

/// RGB color stored in FL Studio's `0x00BBGGRR` integer format (`eid 128`, `149`, `150`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RgbColor {
    /// Red component (`0..=255`).
    pub r: u8,
    /// Green component (`0..=255`).
    pub g: u8,
    /// Blue component (`0..=255`).
    pub b: u8,
    /// Original raw 32-bit FL color integer.
    pub raw: u32,
}

impl RgbColor {
    /// Decodes a little-endian FL Studio `0x00BBGGRR` dword into RGB components.
    pub const fn from_fl_u32(raw: u32) -> Self {
        Self {
            r: (raw & 0xFF) as u8,
            g: ((raw >> 8) & 0xFF) as u8,
            b: ((raw >> 16) & 0xFF) as u8,
            raw,
        }
    }

    /// Constructs an [`RgbColor`] from RGB channels using FL Studio's `0x00BBGGRR` packing.
    pub const fn from_rgb(r: u8, g: u8, b: u8) -> Self {
        let raw = (r as u32) | ((g as u32) << 8) | ((b as u32) << 16);
        Self { r, g, b, raw }
    }
}

/// Channel echo/delay settings decoded from `eid 209` and `eid 138`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChannelEcho {
    /// Feedback level (`bytes[0..4]`).
    pub feed: i32,
    /// Pan offset (`bytes[4..8]`).
    pub pan: i32,
    /// Pitch offset (`bytes[8..12]`).
    pub pitch: i32,
    /// Echo count (`bytes[12..16]`).
    pub count: i32,
    /// Delay time (`bytes[16..20]`).
    pub time: i32,
    /// Mod Y from `eid 138` low word.
    pub mod_y: Option<u16>,
    /// Mod X from `eid 138` high word.
    pub mod_x: Option<u16>,
}

impl ChannelEcho {
    pub(crate) fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < 20 {
            return None;
        }
        let i = |o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        Some(Self {
            feed: i(0),
            pan: i(4),
            pitch: i(8),
            count: i(12),
            time: i(16),
            mod_y: None,
            mod_x: None,
        })
    }

    pub(crate) fn to_bytes(&self, existing: Option<&[u8]>) -> Vec<u8> {
        let mut out = existing
            .filter(|b| b.len() >= 20)
            .map(<[u8]>::to_vec)
            .unwrap_or_else(|| vec![0u8; 20]);
        out[0..4].copy_from_slice(&self.feed.to_le_bytes());
        out[4..8].copy_from_slice(&self.pan.to_le_bytes());
        out[8..12].copy_from_slice(&self.pitch.to_le_bytes());
        out[12..16].copy_from_slice(&self.count.to_le_bytes());
        out[16..20].copy_from_slice(&self.time.to_le_bytes());
        out
    }
}

/// Channel misc level adjustments decoded from `eid 229` (`ChannelAdjust`).
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChannelAdjust {
    /// Normalized pan offset (`-1.0..=1.0`, `bytes[0..4] / 6400.0`).
    pub pan_offset: f32,
    /// Normalized volume multiplier offset (`(bytes[4..8] - 12800) / 12800.0`).
    pub volume_offset: f32,
    /// Normalized Mod X offset (`bytes[12..16] / 256.0`).
    pub mod_x_offset: f32,
    /// Normalized Mod Y offset (`bytes[16..20] / 256.0`).
    pub mod_y_offset: f32,
}

impl ChannelAdjust {
    pub(crate) fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < 20 {
            return None;
        }
        let f = |o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as f32;
        Some(Self {
            pan_offset: f(0) / 6400.0,
            volume_offset: (f(4) - 12800.0) / 12800.0,
            mod_x_offset: f(12) / 256.0,
            mod_y_offset: f(16) / 256.0,
        })
    }

    pub(crate) fn to_bytes(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(20);
        let pan_i = (self.pan_offset * 6400.0).round() as i32;
        let vol_i = (self.volume_offset * 12800.0 + 12800.0).round() as i32;
        let mod_x_i = (self.mod_x_offset * 256.0).round() as i32;
        let mod_y_i = (self.mod_y_offset * 256.0).round() as i32;
        out.extend_from_slice(&pan_i.to_le_bytes());
        out.extend_from_slice(&vol_i.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&mod_x_i.to_le_bytes());
        out.extend_from_slice(&mod_y_i.to_le_bytes());
        out
    }
}

/// Channel tracking settings decoded from `eid 228` (`ChannelTracking`, 16 bytes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChannelTracking {
    /// Middle note / pivot value (`bytes[0..4]`).
    pub middle_value: i32,
    /// Pan tracking amount (`bytes[4..8]`).
    pub pan: i32,
    /// Mod X tracking amount (`bytes[8..12]`).
    pub mod_x: i32,
    /// Mod Y tracking amount (`bytes[12..16]`).
    pub mod_y: i32,
}

impl ChannelTracking {
    pub(crate) fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < 16 {
            return None;
        }
        let i = |o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        Some(Self {
            middle_value: i(0),
            pan: i(4),
            mod_x: i(8),
            mod_y: i(12),
        })
    }

    pub(crate) fn to_bytes(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(16);
        out.extend_from_slice(&self.middle_value.to_le_bytes());
        out.extend_from_slice(&self.pan.to_le_bytes());
        out.extend_from_slice(&self.mod_x.to_le_bytes());
        out.extend_from_slice(&self.mod_y.to_le_bytes());
        out
    }
}

/// Channel polyphony and cut-group settings (`eid 221` + `eid 132`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChannelPolyphony {
    /// Maximum simultaneous voices (`0` = unlimited, `bytes[0..4]` of `221`).
    pub max_voices: u32,
    /// Portamento/slide time (`bytes[4..8]` of `221`).
    pub slide_time: u32,
    /// Voice flags byte (`bytes[8]` of `221`: mono / portamento).
    pub flags: u8,
    /// Cut group (`eid 132` low 16 bits).
    pub cut_group: Option<u16>,
    /// Cut-by group (`eid 132` high 16 bits).
    pub cut_by: Option<u16>,
}

impl ChannelPolyphony {
    pub(crate) fn to_bytes(self, existing: Option<&[u8]>) -> Vec<u8> {
        let mut out = existing
            .filter(|b| b.len() >= 9)
            .map(<[u8]>::to_vec)
            .unwrap_or_else(|| vec![0u8; 9]);
        out[0..4].copy_from_slice(&self.max_voices.to_le_bytes());
        out[4..8].copy_from_slice(&self.slide_time.to_le_bytes());
        out[8] = self.flags;
        out
    }
}

/// Decoded channel envelope/LFO tab (`eid 218`, 68 bytes), preserving original bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChannelEnvelope {
    /// Tab/envelope flags (`bytes[0..4]`).
    pub flags: i32,
    /// Envelope enabled (`bytes[4..8] != 0`, stored as `-1` when on, `0` when off).
    pub enabled: bool,
    /// Pre-delay (`bytes[8..12]`).
    pub predelay: i32,
    /// Attack (`bytes[12..16]`).
    pub attack: i32,
    /// Hold (`bytes[16..20]`).
    pub hold: i32,
    /// Decay (`bytes[20..24]`).
    pub decay: i32,
    /// Sustain (`bytes[24..28]`, `0..=128`).
    pub sustain: i32,
    /// Release (`bytes[28..32]`).
    pub release: i32,
    /// Amount (`bytes[32..36]`).
    pub amount: i32,
    /// LFO pre-delay (`bytes[36..40]`).
    pub lfo_delay: i32,
    /// LFO attack (`bytes[40..44]`).
    pub lfo_attack: i32,
    /// LFO amount (`bytes[44..48]`, `-128..=128`).
    pub lfo_amount: i32,
    /// LFO speed (`bytes[48..52]`).
    pub lfo_speed: i32,
    /// LFO shape (`bytes[52..56]`: `0` sine, `1` triangle, `2` square).
    pub lfo_shape: i32,
    /// Attack curve tension (`bytes[56..60]`, `-128..=128`).
    pub attack_tension: i32,
    /// Decay curve tension (`bytes[60..64]`, `-128..=128`).
    pub decay_tension: i32,
    /// Release curve tension (`bytes[64..68]`, `-128..=128`).
    pub release_tension: i32,
    /// Raw `eid 218` payload preserved verbatim.
    pub raw: Arc<[u8]>,
}

impl ChannelEnvelope {
    pub(crate) fn from_arc(raw: Arc<[u8]>) -> Self {
        if raw.len() >= 68 {
            let b = &raw[..68];
            let i = |o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
            return Self {
                flags: i(0),
                enabled: i(4) != 0,
                predelay: i(8),
                attack: i(12),
                hold: i(16),
                decay: i(20),
                sustain: i(24),
                release: i(28),
                amount: i(32),
                lfo_delay: i(36),
                lfo_attack: i(40),
                lfo_amount: i(44),
                lfo_speed: i(48),
                lfo_shape: i(52),
                attack_tension: i(56),
                decay_tension: i(60),
                release_tension: i(64),
                raw,
            };
        }
        let i = |o: usize| {
            if raw.len() >= o + 4 {
                i32::from_le_bytes([raw[o], raw[o + 1], raw[o + 2], raw[o + 3]])
            } else {
                0
            }
        };
        Self {
            flags: i(0),
            enabled: i(4) != 0,
            predelay: i(8),
            attack: i(12),
            hold: i(16),
            decay: i(20),
            sustain: i(24),
            release: i(28),
            amount: i(32),
            lfo_delay: i(36),
            lfo_attack: i(40),
            lfo_amount: i(44),
            lfo_speed: i(48),
            lfo_shape: i(52),
            attack_tension: i(56),
            decay_tension: i(60),
            release_tension: i(64),
            raw,
        }
    }

    /// Serializes this envelope tab back into a 68-byte `eid 218` payload, preserving unknown bytes in `raw`.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = if self.raw.len() >= 68 {
            self.raw.to_vec()
        } else {
            DEFAULT_ENVELOPE_68.to_vec()
        };
        let fields = [
            self.flags,
            if self.enabled { -1 } else { 0 },
            self.predelay,
            self.attack,
            self.hold,
            self.decay,
            self.sustain,
            self.release,
            self.amount,
            self.lfo_delay,
            self.lfo_attack,
            self.lfo_amount,
            self.lfo_speed,
            self.lfo_shape,
            self.attack_tension,
            self.decay_tension,
            self.release_tension,
        ];
        for (idx, val) in fields.iter().enumerate() {
            let off = idx * 4;
            out[off..off + 4].copy_from_slice(&val.to_le_bytes());
        }
        out
    }
}

pub(crate) const DEFAULT_ENVELOPE_68: [u8; 68] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x64, 0x00, 0x00, 0x00, 0x20, 0x4e, 0x00, 0x00,
    0x20, 0x4e, 0x00, 0x00, 0x30, 0x75, 0x00, 0x00, 0x32, 0x00, 0x00, 0x00, 0x20, 0x4e, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x64, 0x00, 0x00, 0x00, 0x20, 0x4e, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xb6, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
];

pub(crate) const DEFAULT_CHANNEL_PARAMS_168: [u8; 168] = [
    0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0xff, 0xff, 0xff, 0xff,
    0x3c, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x3f, 0x00, 0x00, 0x80, 0x3f, 0x00, 0x00, 0x80, 0x3f,
    0x00, 0x00, 0x80, 0x3f, 0x00, 0x00, 0x80, 0x3f, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
    0xff, 0xff, 0xff, 0xff, 0x00, 0x04, 0x00, 0x00, 0x30, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xa7, 0x05, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x02, 0x00, 0x00, 0x00, 0xfe, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf0, 0x3f,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0x00, 0x01, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xe0, 0x3f,
];

/// Empirically confirmed structured fields inside `eid 215` (`ChannelParams`, `112B`..`168B`).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChannelParams {
    /// Remove DC offset (`byte 9 != 0`).
    pub remove_dc: Option<bool>,
    /// Ping-pong echo (`byte 10 & 0x02 != 0`).
    pub echo_ping_pong: Option<bool>,
    /// Fat mode echo (`byte 10 & 0x04 != 0`).
    pub echo_fat: Option<bool>,
    /// Follow project main pitch (`byte 11 != 0`).
    pub follow_main_pitch: Option<bool>,
    /// Arpeggiator direction (`i32 @ 40`: `0` off, `1` up, `2` down, `3` bounce, `4` sticky, `5` random).
    pub arp_direction: Option<i32>,
    /// Arpeggiator octave range (`i32 @ 44`).
    pub arp_range: Option<i32>,
    /// Arpeggiator chord index (`i32 @ 48`: `-1` held notes).
    pub arp_chord: Option<i32>,
    /// Arpeggiator raw time knob (`i32 @ 52`).
    pub arp_time_raw: Option<i32>,
    /// Arpeggiator raw gate (`i32 @ 56`: `0..=48`).
    pub arp_gate_raw: Option<i32>,
    /// Arpeggiator slide toggle (`byte 60 != 0`).
    pub arp_slide: Option<bool>,
    /// Add root note to played MIDI keys (`byte 63 != 0`).
    pub add_to_key: Option<bool>,
    /// Misc note gate knob (`i32 @ 64`).
    pub gate_raw: Option<i32>,
    /// Key zone `(low, high)` (`i32 @ 68`, `i32 @ 72`).
    pub key_range: Option<[i32; 2]>,
    /// Layer crossfade knob (`i32 @ 76`, `0..=256`).
    pub layer_crossfade: Option<i32>,
    /// Normalize sample (`byte 80 != 0`).
    pub normalize: Option<bool>,
    /// Reverse sample polarity (`byte 81 != 0`).
    pub reverse_polarity: Option<bool>,
    /// Declicking mode (`byte 83`: `0..=6`).
    pub declick_mode: Option<u8>,
    /// Sample loop crossfade (`u32 @ 84`).
    pub crossfade: Option<u32>,
    /// Sample silence trim threshold (`u32 @ 88`).
    pub trim_threshold: Option<u32>,
    /// Arpeggiator repeat count (`i32 @ 92`).
    pub arp_repeat: Option<i32>,
    /// Time stretch duration in `1/192` beats (`f32 @ 96`).
    pub stretch_time_192: Option<f32>,
    /// Time stretch pitch shift in cents (`i32 @ 100`).
    pub stretch_pitch_cents: Option<i32>,
    /// Raw stretch multiplier (`i32 @ 104`: `2^(raw / 10000)`).
    pub stretch_multiplier_raw: Option<i32>,
    /// Stretch algorithm (`i32 @ 108`: `0` resample, `-1` Stretch, `-2` Stretch Pro, `1..=9` elastique/slice).
    pub stretch_mode: Option<i32>,
    /// Sample start fraction (`f64 @ 128`, `0.0..=1.0`).
    pub sample_start: Option<f64>,
    /// Sample length fraction (`f64 @ 136`, `0.0..=1.0`).
    pub sample_length: Option<f64>,
    /// Sample start offset fraction (`f64 @ 144`, `0.0..=1.0`).
    pub sample_start_offset: Option<f64>,
    /// Loop follows reverse toggle (`byte 156 != 0`).
    pub loop_follows_reverse: Option<bool>,
}

impl ChannelParams {
    /// Decodes confirmed fields from an `eid 215` payload (`112B`..`168B`).
    pub fn from_bytes(b: &[u8]) -> Self {
        if b.len() >= 157 {
            let i = |o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
            let u = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
            let f32_at = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
            let f64_at = |o: usize| {
                f64::from_le_bytes([
                    b[o],
                    b[o + 1],
                    b[o + 2],
                    b[o + 3],
                    b[o + 4],
                    b[o + 5],
                    b[o + 6],
                    b[o + 7],
                ])
            };
            return Self {
                remove_dc: Some(b[9] != 0),
                echo_ping_pong: Some((b[10] & 0x02) != 0),
                echo_fat: Some((b[10] & 0x04) != 0),
                follow_main_pitch: Some(b[11] != 0),
                arp_direction: Some(i(40)),
                arp_range: Some(i(44)),
                arp_chord: Some(i(48)),
                arp_time_raw: Some(i(52)),
                arp_gate_raw: Some(i(56)),
                arp_slide: Some(b[60] != 0),
                add_to_key: Some(b[63] != 0),
                gate_raw: Some(i(64)),
                key_range: Some([i(68), i(72)]),
                layer_crossfade: Some(i(76)),
                normalize: Some(b[80] != 0),
                reverse_polarity: Some(b[81] != 0),
                declick_mode: Some(b[83]),
                crossfade: Some(u(84)),
                trim_threshold: Some(u(88)),
                arp_repeat: Some(i(92)),
                stretch_time_192: Some(f32_at(96)),
                stretch_pitch_cents: Some(i(100)),
                stretch_multiplier_raw: Some(i(104)),
                stretch_mode: Some(i(108)),
                sample_start: Some(f64_at(128)),
                sample_length: Some(f64_at(136)),
                sample_start_offset: Some(f64_at(144)),
                loop_follows_reverse: Some(b[156] != 0),
            };
        }
        let i = |o: usize| -> Option<i32> {
            (b.len() >= o + 4).then(|| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]))
        };
        let u = |o: usize| -> Option<u32> {
            (b.len() >= o + 4).then(|| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]))
        };
        let f32_at = |o: usize| -> Option<f32> {
            (b.len() >= o + 4).then(|| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]))
        };
        let f64_at = |o: usize| -> Option<f64> {
            (b.len() >= o + 8).then(|| {
                f64::from_le_bytes([
                    b[o],
                    b[o + 1],
                    b[o + 2],
                    b[o + 3],
                    b[o + 4],
                    b[o + 5],
                    b[o + 6],
                    b[o + 7],
                ])
            })
        };
        let key_range = match (i(68), i(72)) {
            (Some(lo), Some(hi)) => Some([lo, hi]),
            _ => None,
        };
        Self {
            remove_dc: b.get(9).map(|&v| v != 0),
            echo_ping_pong: b.get(10).map(|&v| (v & 0x02) != 0),
            echo_fat: b.get(10).map(|&v| (v & 0x04) != 0),
            follow_main_pitch: b.get(11).map(|&v| v != 0),
            arp_direction: i(40),
            arp_range: i(44),
            arp_chord: i(48),
            arp_time_raw: i(52),
            arp_gate_raw: i(56),
            arp_slide: b.get(60).map(|&v| v != 0),
            add_to_key: b.get(63).map(|&v| v != 0),
            gate_raw: i(64),
            key_range,
            layer_crossfade: i(76),
            normalize: b.get(80).map(|&v| v != 0),
            reverse_polarity: b.get(81).map(|&v| v != 0),
            declick_mode: b.get(83).copied(),
            crossfade: u(84),
            trim_threshold: u(88),
            arp_repeat: i(92),
            stretch_time_192: f32_at(96),
            stretch_pitch_cents: i(100),
            stretch_multiplier_raw: i(104),
            stretch_mode: i(108),
            sample_start: f64_at(128),
            sample_length: f64_at(136),
            sample_start_offset: f64_at(144),
            loop_follows_reverse: b.get(156).map(|&v| v != 0),
        }
    }

    /// Patches confirmed fields onto `existing` (or the canonical 168-byte default template).
    pub fn to_bytes(&self, existing: Option<&[u8]>) -> Vec<u8> {
        let mut out = existing
            .map(<[u8]>::to_vec)
            .unwrap_or_else(|| DEFAULT_CHANNEL_PARAMS_168.to_vec());

        if let (Some(v), Some(slot)) = (self.remove_dc, out.get_mut(9)) {
            *slot = u8::from(v);
        }
        if out.len() > 10 {
            if let Some(v) = self.echo_ping_pong {
                if v {
                    out[10] |= 0x02;
                } else {
                    out[10] &= !0x02;
                }
            }
            if let Some(v) = self.echo_fat {
                if v {
                    out[10] |= 0x04;
                } else {
                    out[10] &= !0x04;
                }
            }
        }
        if let (Some(v), Some(slot)) = (self.follow_main_pitch, out.get_mut(11)) {
            *slot = u8::from(v);
        }
        let write_i32 = |buf: &mut [u8], o: usize, val: Option<i32>| {
            if let (Some(v), Some(dst)) = (val, buf.get_mut(o..o + 4)) {
                dst.copy_from_slice(&v.to_le_bytes());
            }
        };
        let write_u32 = |buf: &mut [u8], o: usize, val: Option<u32>| {
            if let (Some(v), Some(dst)) = (val, buf.get_mut(o..o + 4)) {
                dst.copy_from_slice(&v.to_le_bytes());
            }
        };
        write_i32(&mut out, 40, self.arp_direction);
        write_i32(&mut out, 44, self.arp_range);
        write_i32(&mut out, 48, self.arp_chord);
        write_i32(&mut out, 52, self.arp_time_raw);
        write_i32(&mut out, 56, self.arp_gate_raw);
        if let (Some(v), Some(slot)) = (self.arp_slide, out.get_mut(60)) {
            *slot = u8::from(v);
        }
        if let (Some(v), Some(slot)) = (self.add_to_key, out.get_mut(63)) {
            *slot = u8::from(v);
        }
        write_i32(&mut out, 64, self.gate_raw);
        if let Some([lo, hi]) = self.key_range {
            write_i32(&mut out, 68, Some(lo));
            write_i32(&mut out, 72, Some(hi));
        }
        write_i32(&mut out, 76, self.layer_crossfade);
        if let (Some(v), Some(slot)) = (self.normalize, out.get_mut(80)) {
            *slot = u8::from(v);
        }
        if let (Some(v), Some(slot)) = (self.reverse_polarity, out.get_mut(81)) {
            *slot = u8::from(v);
        }
        if let (Some(v), Some(slot)) = (self.declick_mode, out.get_mut(83)) {
            *slot = v;
        }
        write_u32(&mut out, 84, self.crossfade);
        write_u32(&mut out, 88, self.trim_threshold);
        write_i32(&mut out, 92, self.arp_repeat);
        if let (Some(v), Some(dst)) = (self.stretch_time_192, out.get_mut(96..100)) {
            dst.copy_from_slice(&v.to_le_bytes());
        }
        write_i32(&mut out, 100, self.stretch_pitch_cents);
        write_i32(&mut out, 104, self.stretch_multiplier_raw);
        write_i32(&mut out, 108, self.stretch_mode);
        let write_f64 = |buf: &mut [u8], o: usize, val: Option<f64>| {
            if let (Some(v), Some(dst)) = (val, buf.get_mut(o..o + 8)) {
                dst.copy_from_slice(&v.to_le_bytes());
            }
        };
        write_f64(&mut out, 128, self.sample_start);
        write_f64(&mut out, 136, self.sample_length);
        write_f64(&mut out, 144, self.sample_start_offset);
        if let (Some(v), Some(slot)) = (self.loop_follows_reverse, out.get_mut(156)) {
            *slot = u8::from(v);
        }
        out
    }
}

/// A Channel Rack entry with decoded common properties and preserved raw blocks.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Channel {
    /// Zero-based channel index from event `64` (`NewChannel`).
    pub index: u16,
    /// Channel kind from event `21` (`ChannelType`).
    pub channel_type: ChannelType,
    /// Channel display name (`eid 203` in FL 12+, `eid 192` in FL 10-11, falling back to plugin name).
    pub name: String,
    /// Channel enabled/unmuted flag (`eid 0`).
    pub enabled: bool,
    /// Zipped in Channel Rack (`eid 15`).
    pub zipped: bool,
    /// Locked in Channel Rack (`eid 32` in modern FL).
    pub locked: bool,
    /// Channel color (`eid 128`), if set.
    pub color: Option<RgbColor>,
    /// Channel icon index (`eid 143` or `155`).
    pub icon: Option<u32>,
    /// Target mixer insert index (`eid 104`), if routed explicitly (`0` = Master).
    pub mixer_track: Option<u16>,
    /// Filter group index (`eid 145`).
    pub group_index: Option<u32>,
    /// Filter group name active when this channel was emitted (`eid 231`).
    pub group_name: Option<String>,
    /// Raw volume word (`eid 219` / `0..=12800`) or legacy byte (`eid 32`).
    pub raw_volume: Option<u16>,
    /// Normalized channel volume (`0.0..=1.0`, derived from `raw_volume / 12800.0`).
    pub volume: Option<f32>,
    /// Raw pan word (`eid 219` / `6400` center, `0..=12800`).
    pub raw_pan: Option<u16>,
    /// Normalized pan (`-1.0` left .. `0.0` center .. `+1.0` right).
    pub pan: Option<f32>,
    /// Channel pitch offset in cents (`eid 219` bytes `8..12`).
    pub raw_pitch: Option<i16>,
    /// Channel fine tune in cents (`eid 142`).
    pub fine_tune_cents: Option<i32>,
    /// Root note (`eid 135`, `60` = C5).
    pub root_note: Option<u8>,
    /// Pitch bend range (`eid 145` legacy / `eid 215`).
    pub pitch_range: Option<u32>,
    /// Time shift (`eid 89`, `0..=1024`).
    pub time_shift: Option<u16>,
    /// Swing share (`eid 97`, `0..=128`).
    pub swing_share: Option<u16>,
    /// Child channel indices when `channel_type == ChannelType::Layer` (`eid 94`).
    pub layer_children: Vec<u16>,
    /// Legacy 32-bit sample loop start/end points (`eid 251` when 8 bytes).
    pub loop_points: Option<(u32, u32)>,
    /// Signed 64-bit sample loop start/end frames (`eid 251` `bytes[4..20]` or promoted from legacy 8B).
    pub loop_points_i64: Option<(i64, i64)>,
    /// Sampler flags (`eid 143`: `RESAMPLE`, `LOAD_REGIONS`, `LOAD_SLICES`, `USE_LOOP`, `KEEP_ON_DISK`).
    pub sampler_flags: Option<u32>,
    /// Layer channel mode flags (`eid 144`: random/crossfade/in-turn).
    pub layer_flags: Option<u32>,
    /// Truncate swing notes (`eid 48`).
    pub truncate_swing: Option<bool>,
    /// Custom channel color flag (`eid 41`).
    pub custom_color: Option<bool>,
    /// Associated sample reference (`eid 196`), if any.
    pub sample: Option<SampleReference>,
    /// Instrument/generator plugin identity and opaque state (`eid 201` + `eid 213`).
    pub plugin: PluginState,
    /// Decoded echo delay settings (`eid 209` + `eid 138`).
    pub echo: Option<ChannelEcho>,
    /// Decoded misc level adjustments (`eid 229`).
    pub adjust: Option<ChannelAdjust>,
    /// Decoded polyphony & cut groups (`eid 221` + `eid 132`).
    pub polyphony: Option<ChannelPolyphony>,
    /// Volume tracking (`eid 228`, first occurrence).
    pub tracking_volume: Option<ChannelTracking>,
    /// Key tracking (`eid 228`, second occurrence).
    pub tracking_key: Option<ChannelTracking>,
    /// Decoded envelope/LFO tabs (`eid 218`).
    pub envelopes: Vec<ChannelEnvelope>,
    /// Decoded `eid 215` parameters (`ChannelParams`).
    pub params: Option<ChannelParams>,
    /// Raw `ChannelParams` struct (`eid 215`), preserved for non-destructive inspection.
    pub raw_params: Option<Arc<[u8]>>,
    /// Raw `ChannelEcho` struct (`eid 209`).
    pub raw_polyphony: Option<Arc<[u8]>>,
    /// Raw `ChannelLevels` struct (`eid 219`).
    pub raw_levels: Option<Arc<[u8]>>,
    /// Raw `ChannelPolyphony` struct (`eid 221`).
    pub raw_filter: Option<Arc<[u8]>>,
    /// Raw `ChannelEnvelope` structs (`eid 218`), one per envelope/LFO tab.
    pub raw_envelopes: Vec<Arc<[u8]>>,
}

impl Channel {
    /// Creates a new empty channel entry for `index`.
    pub fn new(index: u16) -> Self {
        Self {
            index,
            channel_type: ChannelType::Sampler,
            name: String::new(),
            enabled: true,
            zipped: false,
            locked: false,
            color: None,
            icon: None,
            mixer_track: None,
            group_index: None,
            group_name: None,
            raw_volume: None,
            volume: None,
            raw_pan: None,
            pan: None,
            raw_pitch: None,
            fine_tune_cents: None,
            root_note: None,
            pitch_range: None,
            time_shift: None,
            swing_share: None,
            layer_children: Vec::new(),
            loop_points: None,
            loop_points_i64: None,
            sampler_flags: None,
            layer_flags: None,
            truncate_swing: None,
            custom_color: None,
            sample: None,
            plugin: PluginState::from_raw(None, None),
            echo: None,
            adjust: None,
            polyphony: None,
            tracking_volume: None,
            tracking_key: None,
            envelopes: Vec::new(),
            params: None,
            raw_params: None,
            raw_polyphony: None,
            raw_levels: None,
            raw_filter: None,
            raw_envelopes: Vec::new(),
        }
    }

    /// Creates a Sampler channel with canonical FL Studio defaults (`pan = 0.0`, `volume = 10000/12800`, root C5).
    pub fn new_sampler(index: u16, name: impl Into<String>) -> Self {
        let mut ch = Self::new(index);
        ch.channel_type = ChannelType::Sampler;
        ch.name = name.into();
        ch.color = Some(RgbColor::from_fl_u32(0x006A_6664));
        ch.mixer_track = Some(0);
        ch.raw_pan = Some(6400);
        ch.pan = Some(0.0);
        ch.raw_volume = Some(10000);
        ch.volume = Some(10000.0 / 12800.0);
        ch.raw_pitch = Some(0);
        ch.root_note = Some(60);
        ch.swing_share = Some(128);
        ch.sampler_flags = Some(3);
        ch
    }

    /// Creates an Automation Clip channel for `index`.
    pub fn new_automation(index: u16, name: impl Into<String>) -> Self {
        let mut ch = Self::new_sampler(index, name);
        ch.channel_type = ChannelType::AutomationClip;
        ch.pan = Some(-1.0);
        ch.raw_pan = Some(0);
        ch.volume = Some(1.0);
        ch.raw_volume = Some(12800);
        ch
    }

    /// Sets normalized pan in `-1.0..=1.0` (`0.0` center) and synchronizes `raw_pan` (`0..=12800`).
    ///
    /// Out-of-range inputs are clamped to `[-1.0, 1.0]`.
    pub fn set_pan(&mut self, pan: f32) {
        let clamped = pan.clamp(-1.0, 1.0);
        self.pan = Some(clamped);
        self.raw_pan = Some((clamped * 6400.0 + 6400.0).round().clamp(0.0, 12800.0) as u16);
    }

    /// Sets normalized channel volume in `0.0..=2.0` (`1.0` = `12800`) and synchronizes `raw_volume` (`0..=25600`).
    ///
    /// Out-of-range inputs are clamped to `[0.0, 2.0]`. FL Studio Sampler defaults use `10000 / 12800` (~`0.781`).
    pub fn set_volume(&mut self, volume: f32) {
        let clamped = volume.clamp(0.0, 2.0);
        self.volume = Some(clamped);
        self.raw_volume = Some((clamped * 12800.0).round().clamp(0.0, 25600.0) as u16);
    }

    /// Sets channel pitch offset in cents (`raw_pitch`).
    pub fn set_pitch_cents(&mut self, cents: i16) {
        self.raw_pitch = Some(cents);
    }

    /// Sets or replaces the attached audio sample path (`eid 196`) and updates [`SampleReference::macro_prefix`].
    pub fn set_sample_path(&mut self, path: impl Into<String>) {
        self.sample = Some(SampleReference::new(self.index, path.into()));
    }

    /// Encodes `eid 219` (`ChannelLevels`) using `raw_levels` as base when available.
    pub(crate) fn encode_levels_bytes(
        &self,
        pan_raw: u16,
        vol_raw: u16,
        pitch_raw: i16,
    ) -> Vec<u8> {
        let mut out = self
            .raw_levels
            .as_deref()
            .filter(|b| b.len() >= 12)
            .map(<[u8]>::to_vec)
            .unwrap_or_else(|| {
                let mut v = vec![0u8; 24];
                v[12..16].copy_from_slice(&256i32.to_le_bytes());
                v
            });
        out[0..4].copy_from_slice(&i32::from(pan_raw).to_le_bytes());
        out[4..8].copy_from_slice(&i32::from(vol_raw).to_le_bytes());
        out[8..12].copy_from_slice(&i32::from(pitch_raw).to_le_bytes());
        out
    }

    /// Returns the display name of the channel (falling back to plugin name when empty).
    pub fn name(&self) -> &str {
        if !self.name.is_empty() {
            &self.name
        } else if !self.plugin.display_name().is_empty() {
            self.plugin.display_name()
        } else {
            ""
        }
    }
}

#[cfg(test)]
mod params_tests {
    use super::ChannelParams;

    #[test]
    fn echo_flags_preserve_other_bits_in_short_and_long_records() {
        for length in [112, 168] {
            for flags in [0x01, 0x03, 0x05, 0x07] {
                let mut bytes = vec![0; length];
                bytes[10] = flags;
                let mut params = ChannelParams::from_bytes(&bytes);
                assert_eq!(params.echo_ping_pong, Some(flags & 0x02 != 0));
                assert_eq!(params.echo_fat, Some(flags & 0x04 != 0));
                params.echo_ping_pong = Some(false);
                params.echo_fat = Some(true);
                assert_eq!(params.to_bytes(Some(&bytes))[10], (flags & !0x02) | 0x04);
            }
        }
    }
}
