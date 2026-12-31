//! Channel Rack models: samplers, generators, layers, audio clips, and automation channels.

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

/// Decoded channel envelope/LFO tab (`eid 218`), preserving original bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChannelEnvelope {
    /// Tab/envelope flags (`bytes[0..4]`).
    pub flags: i32,
    /// Envelope enabled (`flags & 0x01 != 0`, or target-specific).
    pub enabled: bool,
    /// Pre-delay (`bytes[4..8]`).
    pub predelay: i32,
    /// Attack (`bytes[8..12]`).
    pub attack: i32,
    /// Hold (`bytes[12..16]`).
    pub hold: i32,
    /// Decay (`bytes[16..20]`).
    pub decay: i32,
    /// Sustain (`bytes[20..24]`).
    pub sustain: i32,
    /// Release (`bytes[24..28]`).
    pub release: i32,
    /// Amount (`bytes[28..32]`).
    pub amount: i32,
    /// Raw `eid 218` payload preserved verbatim.
    pub raw: Arc<[u8]>,
}

impl ChannelEnvelope {
    pub(crate) fn from_arc(raw: Arc<[u8]>) -> Self {
        let i = |o: usize| {
            if raw.len() >= o + 4 {
                i32::from_le_bytes([raw[o], raw[o + 1], raw[o + 2], raw[o + 3]])
            } else {
                0
            }
        };
        let flags = i(0);
        Self {
            flags,
            enabled: (flags & 0x04) != 0 || (flags & 0x01) != 0,
            predelay: i(4),
            attack: i(8),
            hold: i(12),
            decay: i(16),
            sustain: i(20),
            release: i(24),
            amount: i(28),
            raw,
        }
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
    /// Sample loop start/end points in frames (`eid 251`).
    pub loop_points: Option<(u32, u32)>,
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
    /// Creates an empty channel entry for `index`.
    pub(crate) fn new(index: u16) -> Self {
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
            sample: None,
            plugin: PluginState::from_raw(None, None),
            echo: None,
            adjust: None,
            polyphony: None,
            tracking_volume: None,
            tracking_key: None,
            envelopes: Vec::new(),
            raw_params: None,
            raw_polyphony: None,
            raw_levels: None,
            raw_filter: None,
            raw_envelopes: Vec::new(),
        }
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
