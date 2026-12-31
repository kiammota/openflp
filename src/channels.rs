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
    /// Channel color (`eid 128`), if set.
    pub color: Option<RgbColor>,
    /// Channel icon index (`eid 143` or `155`).
    pub icon: Option<u32>,
    /// Target mixer insert index (`eid 104`), if routed explicitly (`0` = Master).
    pub mixer_track: Option<u16>,
    /// Filter group name active when this channel was emitted (`eid 231`).
    pub group_name: Option<String>,
    /// Raw volume word (`eid 71`, typically `0..=12800` where `10000`/`12800` are nominal) or legacy byte (`eid 32`).
    pub raw_volume: Option<u16>,
    /// Normalized channel volume (`0.0..=1.0`, derived from `raw_volume / 12800.0` when word or `raw / 128.0`).
    pub volume: Option<f32>,
    /// Raw pan word (`eid 69`, `6400` center, `0..=12800`) or legacy byte (`eid 22`).
    pub raw_pan: Option<u16>,
    /// Normalized pan (`-1.0` left .. `0.0` center .. `+1.0` right).
    pub pan: Option<f32>,
    /// Raw pitch word (`eid 70`).
    pub raw_pitch: Option<i16>,
    /// Pitch bend range in semitones (`eid 145`).
    pub pitch_range: Option<u32>,
    /// Associated sample reference (`eid 196`), if any.
    pub sample: Option<SampleReference>,
    /// Instrument/generator plugin identity and opaque state (`eid 201` + `eid 213`).
    pub plugin: PluginState,
    /// Raw `ChannelParams` struct (`eid 215`), preserved for non-destructive inspection.
    pub raw_params: Option<Arc<[u8]>>,
    /// Raw `ChannelPolyphony` struct (`eid 209`).
    pub raw_polyphony: Option<Arc<[u8]>>,
    /// Raw `ChannelLevels` struct (`eid 219`).
    pub raw_levels: Option<Arc<[u8]>>,
    /// Raw `ChannelFilter` struct (`eid 221`).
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
            color: None,
            icon: None,
            mixer_track: None,
            group_name: None,
            raw_volume: None,
            volume: None,
            raw_pan: None,
            pan: None,
            raw_pitch: None,
            pitch_range: None,
            sample: None,
            plugin: PluginState::from_raw(None, None),
            raw_params: None,
            raw_polyphony: None,
            raw_levels: None,
            raw_filter: None,
            raw_envelopes: Vec::new(),
        }
    }

    /// Returns the display name of the channel (falling back to plugin name or `"Channel {index}"`).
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
