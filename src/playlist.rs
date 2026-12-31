//! Playlist arrangements, tracks, clip placement items (`32`/`60`/`80`/`88`-byte records), and markers.

use std::sync::Arc;

use crate::channels::RgbColor;
use crate::error::{OpenFlpError, Result};
use crate::versions::PlaylistItemLayout;

/// Default `pattern_base` threshold separating channel clips (`< 0x5000`) from pattern clips (`>= 0x5000`).
pub const DEFAULT_PATTERN_BASE: u16 = 0x5000;

/// Action kind encoded in the upper byte of a time marker (`eid 148`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum TimeMarkerAction {
    /// `0` — Standard section/marker label.
    None,
    /// `1` — Jump to marker.
    Jump,
    /// `2` — Loop marker.
    Loop,
    /// `3` — Pause playback.
    Pause,
    /// `4` — Skip marker.
    Skip,
    /// `5` — Start marker.
    Start,
    /// `6` — Punch in.
    PunchIn,
    /// `7` — Punch out.
    PunchOut,
    /// `8` — Time signature change (`33` / `34`).
    TimeSignature,
    /// `9` — Song start.
    SongStart,
    /// `12` — Key/scale marker (`45`/`46`/`101`/`168`).
    KeySignature,
    /// Other raw action byte.
    Unknown(u8),
}

impl TimeMarkerAction {
    /// Maps raw action byte from `eid 148 >> 24`.
    pub const fn from_u8(val: u8) -> Self {
        match val {
            0 => Self::None,
            1 => Self::Jump,
            2 => Self::Loop,
            3 => Self::Pause,
            4 => Self::Skip,
            5 => Self::Start,
            6 => Self::PunchIn,
            7 => Self::PunchOut,
            8 => Self::TimeSignature,
            9 => Self::SongStart,
            12 => Self::KeySignature,
            other => Self::Unknown(other),
        }
    }

    /// Converts back to the raw action byte stored in `eid 148 >> 24`.
    pub const fn to_u8(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Jump => 1,
            Self::Loop => 2,
            Self::Pause => 3,
            Self::Skip => 4,
            Self::Start => 5,
            Self::PunchIn => 6,
            Self::PunchOut => 7,
            Self::TimeSignature => 8,
            Self::SongStart => 9,
            Self::KeySignature => 12,
            Self::Unknown(v) => v,
        }
    }
}

/// A timeline marker, time signature change, or key/scale marker (`eid 148` + `33`/`34`/`45`/`46`/`101`/`168`/`205`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TimeMarker {
    /// Marker position in ticks (`raw_148 & 0x00FF_FFFF`).
    pub position: u32,
    /// Marker action (`raw_148 >> 24`).
    pub action: TimeMarkerAction,
    /// Marker label (`eid 205`).
    pub name: String,
    /// Numerator when `action == TimeMarkerAction::TimeSignature` (`eid 33`).
    pub numerator: Option<u8>,
    /// Denominator / steps per beat when `action == TimeMarkerAction::TimeSignature` (`eid 34`).
    pub denominator: Option<u8>,
    /// Key marker root note (`eid 46`), if present.
    pub root_note: Option<u8>,
    /// Key marker scale bitmask (`eid 101`), if present.
    pub scale_mask: Option<u16>,
    /// Key marker scale list index (`eid 168`, `-1` Default, `-2` Black notes), if present.
    pub scale_index: Option<i32>,
    /// Key marker flag (`eid 45`), if present.
    pub marker_flag: Option<u8>,
}

/// Kind of clip referenced by a [`PlaylistItem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PlaylistClipKind {
    /// Pattern clip referencing `pattern_index` (typically `1`-based).
    Pattern(u16),
    /// Channel clip (Audio Clip or Automation Clip) referencing `channel_index` (`0`-based).
    Channel(u16),
}

/// Playlist track link to an Audio Mixer insert or Channel Rack instrument (`eid 238`, bytes `49..61`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PlaylistTrackLink {
    /// Link kind (`0` unassigned, `1` audio track, `3` instrument track).
    pub kind: u32,
    /// Linked mixer insert index (`0` = Master), when present (`bytes[53..57] >= 0`).
    pub mixer_insert: Option<u16>,
    /// Linked channel rack index, when present (`bytes[57..61] >= 0`).
    pub channel_index: Option<u16>,
}

/// Performance Mode settings per playlist track (`eid 238`, bytes `22..46`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PlaylistPerfSettings {
    /// Motion mode (`0..=6`: Stay, One shot, March & wrap/stay/stop, Random, Exclusive random).
    pub motion: u8,
    /// Press mode (`0..=3`: Retrigger, Hold & stop, Hold & motion, Latch).
    pub press: u8,
    /// Trigger sync (`0..=6`).
    pub trigger_sync: u8,
    /// Queue trigger toggle.
    pub queue: bool,
    /// Tolerant trigger toggle.
    pub tolerant: bool,
    /// Position sync (`0..=6`).
    pub position_sync: u8,
}

/// Metadata for a single Playlist track lane (`eid 238` + optional `eid 239` / `eid 43`).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PlaylistTrack {
    /// Track index (`1`-based as stored in `eid 238[0..4]`).
    pub index: u32,
    /// Optional track display name (`eid 239`).
    pub name: Option<String>,
    /// Track color (`bytes[4..8]` when `len >= 8`).
    pub color: Option<RgbColor>,
    /// Track icon (`bytes[8..12]` when `len >= 12`).
    pub icon: Option<u32>,
    /// Track enabled / unmuted flag (`bytes[12] != 0` when `len >= 13`).
    pub enabled: Option<bool>,
    /// Track height multiplier (`f32` at `bytes[13..17]`).
    pub height: Option<f32>,
    /// Track locked-to-content / color flag (`eid 43`).
    pub locked_flag: Option<u8>,
    /// Grouped with track above (`bytes[46] != 0` when `len >= 47`).
    pub grouped: Option<bool>,
    /// Group lock bit (`bytes[47] != 0` when `len >= 48`).
    pub locked: Option<bool>,
    /// Group collapsed state (`bytes[61] == 0` when `len >= 62`).
    pub collapsed: Option<bool>,
    /// Audio/Instrument track link (`len >= 61`).
    pub track_link: Option<PlaylistTrackLink>,
    /// Performance Mode track configuration (`len >= 46`).
    pub performance: Option<PlaylistPerfSettings>,
    /// Full raw `eid 238` struct bytes preserved verbatim (`47`/`49`/`61`/`62`/`66`/`70` bytes).
    pub raw_info: Arc<[u8]>,
}

impl PlaylistTrack {
    /// Parses a `PlaylistTrackInfo` (`eid 238`) payload conservatively across FL 10 - 26 layouts.
    pub fn from_raw(raw_info: Arc<[u8]>) -> Self {
        let len = raw_info.len();
        let index = if len >= 4 {
            u32::from_le_bytes([raw_info[0], raw_info[1], raw_info[2], raw_info[3]])
        } else {
            0
        };
        let color = (len >= 8).then(|| {
            RgbColor::from_fl_u32(u32::from_le_bytes([
                raw_info[4],
                raw_info[5],
                raw_info[6],
                raw_info[7],
            ]))
        });
        let icon = (len >= 12)
            .then(|| u32::from_le_bytes([raw_info[8], raw_info[9], raw_info[10], raw_info[11]]));
        let enabled = (len >= 13).then(|| raw_info[12] != 0);
        let height = (len >= 17)
            .then(|| f32::from_le_bytes([raw_info[13], raw_info[14], raw_info[15], raw_info[16]]));
        let grouped = (len > 46).then(|| raw_info[46] != 0);
        let locked = (len > 47).then(|| raw_info[47] != 0);
        let collapsed = (len > 61).then(|| raw_info[61] == 0);

        let performance = if len >= 46 {
            let i_at = |o: usize| {
                i32::from_le_bytes([
                    raw_info[o],
                    raw_info[o + 1],
                    raw_info[o + 2],
                    raw_info[o + 3],
                ])
            };
            Some(PlaylistPerfSettings {
                motion: i_at(22).clamp(0, 255) as u8,
                press: i_at(26).clamp(0, 255) as u8,
                trigger_sync: i_at(30).clamp(0, 255) as u8,
                queue: i_at(34) != 0,
                tolerant: i_at(38) != 0,
                position_sync: i_at(42).clamp(0, 255) as u8,
            })
        } else {
            None
        };
        let track_link = if len >= 61 {
            let i_at = |o: usize| {
                i32::from_le_bytes([
                    raw_info[o],
                    raw_info[o + 1],
                    raw_info[o + 2],
                    raw_info[o + 3],
                ])
            };
            let kind = i_at(49) as u32;
            let mixer_insert = match i_at(53) {
                v if v >= 0 => Some(v as u16),
                _ => None,
            };
            let channel_index = match i_at(57) {
                v if v >= 0 => Some(v as u16),
                _ => None,
            };
            Some(PlaylistTrackLink {
                kind,
                mixer_insert,
                channel_index,
            })
        } else {
            None
        };

        Self {
            index,
            name: None,
            color,
            icon,
            enabled,
            height,
            locked_flag: None,
            grouped,
            locked,
            collapsed,
            track_link,
            performance,
            raw_info,
        }
    }

    /// Creates a new `PlaylistTrack` with canonical FL Studio defaults for 1-based `index`.
    pub fn new(index: u32) -> Self {
        let mut raw = vec![0u8; 70];
        raw[0..4].copy_from_slice(&index.to_le_bytes());
        raw[4..8].copy_from_slice(&0x0056_5148u32.to_le_bytes());
        raw[12] = 1;
        raw[13..17].copy_from_slice(&1.0f32.to_le_bytes());
        raw[17..21].copy_from_slice(&(-16i32).to_le_bytes());
        raw[30..34].copy_from_slice(&5i32.to_le_bytes());
        raw[38..42].copy_from_slice(&1i32.to_le_bytes());
        raw[53..57].copy_from_slice(&(-1i32).to_le_bytes());
        raw[57..61].copy_from_slice(&(-1i32).to_le_bytes());
        raw[61..65].copy_from_slice(&1i32.to_le_bytes());
        Self::from_raw(Arc::from(raw))
    }

    /// Serializes `eid 238` (`PlaylistTrackInfo`) for the target `track_bytes` layout (`16..=70`).
    pub fn to_bytes(&self, track_bytes: usize) -> Result<Vec<u8>> {
        let target_len = track_bytes.max(16);
        let mut out = if self.raw_info.len() >= target_len {
            self.raw_info[..target_len].to_vec()
        } else {
            let mut base = Self::new(self.index).raw_info[..target_len.min(70)].to_vec();
            if base.len() < target_len {
                base.resize(target_len, 0);
            }
            let copy_len = self.raw_info.len().min(target_len);
            base[..copy_len].copy_from_slice(&self.raw_info[..copy_len]);
            base
        };

        out[0..4].copy_from_slice(&self.index.to_le_bytes());
        if let Some(c) = self.color {
            out[4..8].copy_from_slice(&c.raw.to_le_bytes());
        }
        if let Some(icon) = self.icon {
            out[8..12].copy_from_slice(&icon.to_le_bytes());
        }
        if let Some(en) = self.enabled {
            out[12] = u8::from(en);
        }
        if let Some(h) = self.height {
            if out.len() >= 17 {
                out[13..17].copy_from_slice(&h.to_le_bytes());
            }
        }
        if let Some(perf) = self.performance {
            if out.len() >= 46 {
                out[22..26].copy_from_slice(&i32::from(perf.motion).to_le_bytes());
                out[26..30].copy_from_slice(&i32::from(perf.press).to_le_bytes());
                out[30..34].copy_from_slice(&i32::from(perf.trigger_sync).to_le_bytes());
                out[34..38].copy_from_slice(&i32::from(perf.queue).to_le_bytes());
                out[38..42].copy_from_slice(&i32::from(perf.tolerant).to_le_bytes());
                out[42..46].copy_from_slice(&i32::from(perf.position_sync).to_le_bytes());
            }
        }
        if let Some(grouped) = self.grouped {
            if out.len() > 46 {
                out[46] = u8::from(grouped);
            }
        }
        if let Some(locked) = self.locked {
            if out.len() > 47 {
                out[47] = u8::from(locked);
            } else if locked {
                return Err(OpenFlpError::UnsupportedWrite {
                    feature: "PlaylistTrack::locked",
                    reason: "pre-FL 12 track struct (< 48 bytes) cannot store lock bit".to_string(),
                });
            }
        }
        if let Some(link) = self.track_link {
            if out.len() >= 61 {
                out[49..53].copy_from_slice(&(link.kind as i32).to_le_bytes());
                let ins = link.mixer_insert.map(i32::from).unwrap_or(-1);
                let ch = link.channel_index.map(i32::from).unwrap_or(-1);
                out[53..57].copy_from_slice(&ins.to_le_bytes());
                out[57..61].copy_from_slice(&ch.to_le_bytes());
            } else if link.kind != 0 || link.mixer_insert.is_some() || link.channel_index.is_some()
            {
                return Err(OpenFlpError::UnsupportedWrite {
                    feature: "PlaylistTrack::track_link",
                    reason: "requires FL >= 12.9 track layout (>= 61 bytes)".to_string(),
                });
            }
        }
        if let Some(collapsed) = self.collapsed {
            if out.len() > 61 {
                out[61] = u8::from(!collapsed);
            } else if collapsed {
                return Err(OpenFlpError::UnsupportedWrite {
                    feature: "PlaylistTrack::collapsed",
                    reason: "requires FL >= 20.0 track layout (>= 62 bytes)".to_string(),
                });
            }
        }
        Ok(out)
    }
}

fn default_playlist_reserved() -> [u8; 4] {
    0x0000_FFFFu32.to_le_bytes()
}

/// A single placed clip on the Playlist timeline (`eid 233`).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PlaylistItem {
    /// Start position in project ticks.
    pub position: i32,
    /// Pattern base threshold (`0x5000` / `20480`).
    pub pattern_base: u16,
    /// Raw item reference word (`< pattern_base` = channel index, `>= pattern_base` = pattern index + base).
    pub raw_item_id: u16,
    /// Resolved clip kind (`Pattern` or `Channel`).
    pub kind: PlaylistClipKind,
    /// Clip length in ticks.
    pub length: u32,
    /// Raw track index stored in the record (`total_tracks - track` in FL Studio).
    pub raw_track_index: i32,
    /// Normalized 1-based track index (`default_tracks.saturating_sub(raw_track_index)` when in range).
    pub track_index: Option<u32>,
    /// Clip group identifier (`bytes[16..18]`).
    pub group: u16,
    /// Raw item flags (`bytes[18..20]`, e.g., muted bit `0x2000`, locked bit `0x0001`).
    pub flags: u16,
    /// Uninterpreted bytes at `20..24`, retained when a clip is edited.
    #[cfg_attr(feature = "serde", serde(default = "default_playlist_reserved"))]
    pub reserved: [u8; 4],
    /// Clip start trim/offset (`f32` at `bytes[24..28]`, `-1.0` when unset).
    pub start_offset: f32,
    /// Clip end trim/offset (`f32` at `bytes[28..32]`, `-1.0` when unset).
    pub end_offset: f32,
    /// Unique clip instance ID (`bytes[32..36]`, present in 60/80/88-byte records).
    pub unique_id: Option<u32>,
    /// Fade-in duration (`f32` at `bytes[36..40]`, present in 60/80/88-byte records).
    pub fade_in: Option<f32>,
    /// Fade-in curve tension (`f32` at `bytes[40..44]`, present in 60/80/88-byte records).
    pub fade_in_tension: Option<f32>,
    /// Fade-out duration (`f32` at `bytes[44..48]`, present in 60/80/88-byte records).
    pub fade_out: Option<f32>,
    /// Fade-out curve tension (`f32` at `bytes[48..52]`, present in 60/80/88-byte records).
    pub fade_out_tension: Option<f32>,
    /// Linear clip gain/volume multiplier (`f32` at `bytes[52..56]`, `1.0` unity, present in 60/80/88-byte records).
    pub gain: Option<f32>,
    /// Fade / crossfade mode flags (`u32` at `bytes[56..60]`, present in 60/80/88-byte records).
    pub fade_flags: Option<u32>,
    /// Clip pitch/stretch ratio (`f64` at `bytes[64..72]`, `1.0` default, present in 80/88-byte records).
    pub stretch_ratio: Option<f64>,
    /// Auto-crossfade / linked target index (`i32` at `bytes[76..80]`, `-1` unset, present in 80/88-byte records).
    pub crossfade_target: Option<i32>,
    /// Trailing extended bytes beyond byte `32` (`28`, `48`, or `56` bytes) preserved verbatim.
    pub raw_extended: Vec<u8>,
}

impl PlaylistItem {
    /// Returns `true` if the item's `flags` indicate a muted clip (`0x2000`).
    #[inline]
    pub const fn is_muted(&self) -> bool {
        (self.flags & 0x2000) != 0
    }

    /// Returns `true` if the item's `flags` indicate a locked clip (`0x0001`).
    #[inline]
    pub const fn is_locked(&self) -> bool {
        (self.flags & 0x0001) != 0
    }

    /// Returns linear clip gain (`1.0` if omitted in legacy 32B records).
    #[inline]
    pub fn effective_gain(&self) -> f32 {
        self.gain.unwrap_or(1.0)
    }

    /// Creates a Pattern clip placement record on `track_index` (`1`-based).
    pub fn new_pattern(
        pattern_index: u16,
        position: i32,
        length: u32,
        track_index: u32,
        default_playlist_tracks: usize,
    ) -> Self {
        let raw_track_index = default_playlist_tracks.saturating_sub(track_index as usize) as i32;
        Self {
            position,
            pattern_base: DEFAULT_PATTERN_BASE,
            raw_item_id: DEFAULT_PATTERN_BASE.saturating_add(pattern_index),
            kind: PlaylistClipKind::Pattern(pattern_index),
            length,
            raw_track_index,
            track_index: Some(track_index),
            group: 0,
            flags: 0x0040,
            reserved: default_playlist_reserved(),
            start_offset: -1.0,
            end_offset: -1.0,
            unique_id: Some(0),
            fade_in: Some(0.0),
            fade_in_tension: Some(0.0),
            fade_out: Some(0.0),
            fade_out_tension: Some(0.0),
            gain: Some(1.0),
            fade_flags: Some(0),
            stretch_ratio: Some(1.0),
            crossfade_target: Some(-1),
            raw_extended: Vec::new(),
        }
    }

    /// Creates a Channel (Audio/Automation) clip placement record on `track_index` (`1`-based).
    pub fn new_channel(
        channel_index: u16,
        position: i32,
        length: u32,
        track_index: u32,
        default_playlist_tracks: usize,
    ) -> Self {
        let raw_track_index = default_playlist_tracks.saturating_sub(track_index as usize) as i32;
        Self {
            position,
            pattern_base: DEFAULT_PATTERN_BASE,
            raw_item_id: channel_index,
            kind: PlaylistClipKind::Channel(channel_index),
            length,
            raw_track_index,
            track_index: Some(track_index),
            group: 0,
            flags: 0x0040,
            reserved: default_playlist_reserved(),
            start_offset: -1.0,
            end_offset: -1.0,
            unique_id: Some(0),
            fade_in: Some(0.0),
            fade_in_tension: Some(0.0),
            fade_out: Some(0.0),
            fade_out_tension: Some(0.0),
            gain: Some(1.0),
            fade_flags: Some(0),
            stretch_ratio: Some(1.0),
            crossfade_target: Some(-1),
            raw_extended: Vec::new(),
        }
    }

    /// Appends this item's serialized `32`, `60`, `80`, or `88`-byte record to `out`.
    ///
    /// # Compatibility & Errors
    /// - Rejects custom clip fades (`fade_in`, `fade_out`) or non-unity `gain` when targeting
    ///   [`PlaylistItemLayout::V32`] (FL `10–20.8`) with [`OpenFlpError::UnsupportedWrite`].
    /// - Rejects non-unity `stretch_ratio` or active `crossfade_target` on `V32`/`V60` (`< 24.2`).
    /// - Rejects out-of-range `track_index` (`0` or `> default_playlist_tracks`) or pattern/channel
    ///   indices incompatible with `pattern_base` using [`OpenFlpError::InvalidWriteValue`].
    pub fn encode_into(
        &self,
        layout: PlaylistItemLayout,
        default_playlist_tracks: usize,
        out: &mut Vec<u8>,
    ) -> Result<()> {
        let base = if self.pattern_base == 0 {
            DEFAULT_PATTERN_BASE
        } else {
            self.pattern_base
        };
        let raw_item_id = match self.kind {
            PlaylistClipKind::Pattern(p) => {
                base.checked_add(p)
                    .ok_or_else(|| OpenFlpError::InvalidWriteValue {
                        field: "playlist_item.pattern",
                        reason: "pattern index overflows pattern_base".to_string(),
                    })?
            }
            PlaylistClipKind::Channel(c) => {
                if c >= base {
                    return Err(OpenFlpError::InvalidWriteValue {
                        field: "playlist_item.channel",
                        reason: "channel index exceeds pattern_base".to_string(),
                    });
                }
                c
            }
        };
        let raw_track_index = match self.track_index {
            Some(t) => {
                if (t as usize) > default_playlist_tracks || t == 0 {
                    return Err(OpenFlpError::InvalidWriteValue {
                        field: "playlist_item.track_index",
                        reason: "playlist track index out of valid range for version".to_string(),
                    });
                }
                let lo = (default_playlist_tracks - t as usize) as u32;
                let hi = if self.raw_track_index >= 0 {
                    (self.raw_track_index as u32) & 0xFFFF_0000
                } else {
                    0
                };
                (hi | (lo & 0xFFFF)) as i32
            }
            None => self.raw_track_index,
        };

        let rec_len = layout.byte_len();
        let mut rec = vec![0u8; rec_len];
        rec[0..4].copy_from_slice(&self.position.to_le_bytes());
        rec[4..6].copy_from_slice(&base.to_le_bytes());
        rec[6..8].copy_from_slice(&raw_item_id.to_le_bytes());
        rec[8..12].copy_from_slice(&self.length.to_le_bytes());
        rec[12..16].copy_from_slice(&raw_track_index.to_le_bytes());
        rec[16..18].copy_from_slice(&self.group.to_le_bytes());
        rec[18..20].copy_from_slice(&self.flags.to_le_bytes());
        rec[20..24].copy_from_slice(&self.reserved);
        rec[24..28].copy_from_slice(&self.start_offset.to_le_bytes());
        rec[28..32].copy_from_slice(&self.end_offset.to_le_bytes());

        if rec_len > 32 {
            let ext_dst = &mut rec[32..];
            let copy_len = self.raw_extended.len().min(ext_dst.len());
            ext_dst[..copy_len].copy_from_slice(&self.raw_extended[..copy_len]);
            if self.raw_extended.is_empty() {
                if ext_dst.len() >= 24 {
                    ext_dst[20..24].copy_from_slice(&1.0f32.to_le_bytes());
                }
                if ext_dst.len() >= 48 {
                    ext_dst[32..40].copy_from_slice(&1.0f64.to_le_bytes());
                    ext_dst[44..48].copy_from_slice(&(-1i32).to_le_bytes());
                }
            }
        }

        if layout == PlaylistItemLayout::V32 {
            let has_v60_custom = self.fade_in.is_some_and(|v| v != 0.0)
                || self.fade_out.is_some_and(|v| v != 0.0)
                || self.gain.is_some_and(|v| (v - 1.0).abs() > 1e-6);
            if has_v60_custom {
                return Err(OpenFlpError::UnsupportedWrite {
                    feature: "PlaylistItem fades/gain",
                    reason: "FL 10-20.8 (32-byte layout) does not support clip fades or gain"
                        .to_string(),
                });
            }
        }
        if layout == PlaylistItemLayout::V32 || layout == PlaylistItemLayout::V60 {
            let has_v80_custom = self.stretch_ratio.is_some_and(|v| (v - 1.0).abs() > 1e-6)
                || self.crossfade_target.is_some_and(|v| v != -1);
            if has_v80_custom {
                return Err(OpenFlpError::UnsupportedWrite {
                    feature: "PlaylistItem stretch_ratio/crossfade_target",
                    reason: "FL < 24.2 (32/60-byte layout) does not support clip stretch_ratio or crossfade_target".to_string(),
                });
            }
        }

        if rec_len >= 60 {
            if let Some(uid) = self.unique_id {
                rec[32..36].copy_from_slice(&uid.to_le_bytes());
            }
            if let Some(v) = self.fade_in {
                rec[36..40].copy_from_slice(&v.to_le_bytes());
            }
            if let Some(v) = self.fade_in_tension {
                rec[40..44].copy_from_slice(&v.to_le_bytes());
            }
            if let Some(v) = self.fade_out {
                rec[44..48].copy_from_slice(&v.to_le_bytes());
            }
            if let Some(v) = self.fade_out_tension {
                rec[48..52].copy_from_slice(&v.to_le_bytes());
            }
            if let Some(v) = self.gain {
                rec[52..56].copy_from_slice(&v.to_le_bytes());
            }
            if let Some(v) = self.fade_flags {
                rec[56..60].copy_from_slice(&v.to_le_bytes());
            }
        }
        if rec_len >= 80 {
            if let Some(v) = self.stretch_ratio {
                rec[64..72].copy_from_slice(&v.to_le_bytes());
            }
            if let Some(v) = self.crossfade_target {
                rec[76..80].copy_from_slice(&v.to_le_bytes());
            }
        }

        out.extend_from_slice(&rec);
        Ok(())
    }
}

/// Encodes playlist clip records into `eid 233` (`PlaylistItems`).
pub fn encode_playlist_items(
    items: &[PlaylistItem],
    layout: PlaylistItemLayout,
    default_playlist_tracks: usize,
) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(items.len() * layout.byte_len());
    for item in items {
        item.encode_into(layout, default_playlist_tracks, &mut out)?;
    }
    Ok(out)
}

fn parse_items_stride<const STRIDE: usize, const HAS_V60: bool, const HAS_V80: bool>(
    bytes: &[u8],
    count: usize,
    default_playlist_tracks: usize,
) -> Vec<PlaylistItem> {
    let mut items = Vec::with_capacity(count);
    for slice in bytes[..count * STRIDE].chunks_exact(STRIDE) {
        let position = i32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
        let pattern_base = u16::from_le_bytes([slice[4], slice[5]]);
        let raw_item_id = u16::from_le_bytes([slice[6], slice[7]]);
        let length = u32::from_le_bytes([slice[8], slice[9], slice[10], slice[11]]);
        let raw_track_index = i32::from_le_bytes([slice[12], slice[13], slice[14], slice[15]]);
        let group = u16::from_le_bytes([slice[16], slice[17]]);
        let flags = u16::from_le_bytes([slice[18], slice[19]]);
        let start_offset = f32::from_le_bytes([slice[24], slice[25], slice[26], slice[27]]);
        let end_offset = f32::from_le_bytes([slice[28], slice[29], slice[30], slice[31]]);

        let base = if pattern_base == 0 {
            DEFAULT_PATTERN_BASE
        } else {
            pattern_base
        };
        let kind = if raw_item_id >= base {
            PlaylistClipKind::Pattern(raw_item_id - base)
        } else {
            PlaylistClipKind::Channel(raw_item_id)
        };
        let raw_lo = (raw_track_index as u32 & 0xFFFF) as usize;
        let track_index = if raw_track_index >= 0 && raw_lo < default_playlist_tracks {
            Some((default_playlist_tracks - raw_lo) as u32)
        } else {
            None
        };

        let (
            unique_id,
            fade_in,
            fade_in_tension,
            fade_out,
            fade_out_tension,
            gain,
            fade_flags,
            stretch_ratio,
            crossfade_target,
            raw_extended,
        ) = if HAS_V60 {
            let unique_id = Some(u32::from_le_bytes([
                slice[32], slice[33], slice[34], slice[35],
            ]));
            let fade_in = Some(f32::from_le_bytes([
                slice[36], slice[37], slice[38], slice[39],
            ]));
            let fade_in_tension = Some(f32::from_le_bytes([
                slice[40], slice[41], slice[42], slice[43],
            ]));
            let fade_out = Some(f32::from_le_bytes([
                slice[44], slice[45], slice[46], slice[47],
            ]));
            let fade_out_tension = Some(f32::from_le_bytes([
                slice[48], slice[49], slice[50], slice[51],
            ]));
            let gain = Some(f32::from_le_bytes([
                slice[52], slice[53], slice[54], slice[55],
            ]));
            let fade_flags = Some(u32::from_le_bytes([
                slice[56], slice[57], slice[58], slice[59],
            ]));
            let (stretch_ratio, crossfade_target) = if HAS_V80 {
                (
                    Some(f64::from_le_bytes([
                        slice[64], slice[65], slice[66], slice[67], slice[68], slice[69],
                        slice[70], slice[71],
                    ])),
                    Some(i32::from_le_bytes([
                        slice[76], slice[77], slice[78], slice[79],
                    ])),
                )
            } else {
                (None, None)
            };
            (
                unique_id,
                fade_in,
                fade_in_tension,
                fade_out,
                fade_out_tension,
                gain,
                fade_flags,
                stretch_ratio,
                crossfade_target,
                slice[32..].to_vec(),
            )
        } else {
            (
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Vec::new(),
            )
        };

        items.push(PlaylistItem {
            position,
            pattern_base,
            raw_item_id,
            kind,
            length,
            raw_track_index,
            track_index,
            group,
            flags,
            reserved: slice[20..24].try_into().unwrap(),
            start_offset,
            end_offset,
            unique_id,
            fade_in,
            fade_in_tension,
            fade_out,
            fade_out_tension,
            gain,
            fade_flags,
            stretch_ratio,
            crossfade_target,
            raw_extended,
        });
    }
    items
}

/// Decodes playlist clip records from an `eid 233` (`PlaylistItems`) payload.
pub fn parse_playlist_items(
    bytes: &[u8],
    layout: PlaylistItemLayout,
    default_playlist_tracks: usize,
    max_records: usize,
) -> (Vec<PlaylistItem>, usize, bool) {
    let rec_len = layout.byte_len();
    if bytes.is_empty() || rec_len < 32 {
        return (Vec::new(), bytes.len(), false);
    }

    let total = bytes.len() / rec_len;
    let remainder = bytes.len() % rec_len;
    let truncated = total > max_records;
    let count = total.min(max_records);

    let items = match layout {
        PlaylistItemLayout::V32 => {
            parse_items_stride::<32, false, false>(bytes, count, default_playlist_tracks)
        }
        PlaylistItemLayout::V60 => {
            parse_items_stride::<60, true, false>(bytes, count, default_playlist_tracks)
        }
        PlaylistItemLayout::V80 => {
            parse_items_stride::<80, true, true>(bytes, count, default_playlist_tracks)
        }
        PlaylistItemLayout::V88 => {
            parse_items_stride::<88, true, true>(bytes, count, default_playlist_tracks)
        }
    };

    (items, remainder, truncated)
}

/// Playlist view viewport metadata (`eid 242`).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PlaylistView {
    /// Horizontal scroll position.
    pub scroll_x: i32,
    /// Vertical scroll position.
    pub scroll_y: i32,
    /// Horizontal zoom factor.
    pub zoom_x: Option<f64>,
    /// Raw `eid 242` payload preserved verbatim.
    pub raw: Arc<[u8]>,
}

impl PlaylistView {
    /// Parses a `PlaylistView` (`eid 242`) payload.
    ///
    /// Confirmed 28-byte layout (FL Studio 20-26):
    /// - `bytes[4..12]`: horizontal scroll (`f64`, stored rounded in [`Self::scroll_x`]; see [`Self::scroll_x_exact`])
    /// - `bytes[12..20]`: horizontal zoom factor (`f64`, [`Self::zoom_x`])
    /// - `bytes[20..24]`: vertical scroll offset (`i32`, [`Self::scroll_y`])
    /// - `bytes[24..28]`: vertical track height (`i32`, see [`Self::track_height`])
    pub fn from_arc(raw: Arc<[u8]>) -> Self {
        let (scroll_x, scroll_y) = if raw.len() >= 24 {
            let sx = f64::from_le_bytes([
                raw[4], raw[5], raw[6], raw[7], raw[8], raw[9], raw[10], raw[11],
            ]);
            let sx_i32 = if sx.is_finite() {
                sx.round().clamp(i32::MIN as f64, i32::MAX as f64) as i32
            } else {
                0
            };
            let sy = i32::from_le_bytes([raw[20], raw[21], raw[22], raw[23]]);
            (sx_i32, sy)
        } else {
            let sx = if raw.len() >= 4 {
                i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]])
            } else {
                0
            };
            let sy = if raw.len() >= 8 {
                i32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]])
            } else {
                0
            };
            (sx, sy)
        };
        let zoom_x = (raw.len() >= 20).then(|| {
            f64::from_le_bytes([
                raw[12], raw[13], raw[14], raw[15], raw[16], raw[17], raw[18], raw[19],
            ])
        });
        Self {
            scroll_x,
            scroll_y,
            zoom_x,
            raw,
        }
    }

    /// Returns the exact floating-point horizontal scroll position (`f64` at `bytes[4..12]`) when `raw.len() >= 12`.
    pub fn scroll_x_exact(&self) -> Option<f64> {
        (self.raw.len() >= 12).then(|| {
            f64::from_le_bytes([
                self.raw[4],
                self.raw[5],
                self.raw[6],
                self.raw[7],
                self.raw[8],
                self.raw[9],
                self.raw[10],
                self.raw[11],
            ])
        })
    }

    /// Returns the playlist vertical track height (`i32` at `bytes[24..28]`) when `raw.len() >= 28`.
    pub fn track_height(&self) -> Option<i32> {
        (self.raw.len() >= 28)
            .then(|| i32::from_le_bytes([self.raw[24], self.raw[25], self.raw[26], self.raw[27]]))
    }
}

/// A Playlist Arrangement containing tracks, placed clip items, and arrangement-scoped markers.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Arrangement {
    /// Arrangement index (`eid 99`), `0` for the primary arrangement.
    pub index: u16,
    /// Arrangement display name (`eid 241`).
    pub name: String,
    /// Playlist tracks (`eid 238`).
    pub tracks: Vec<PlaylistTrack>,
    /// Placed clips (`eid 233`).
    pub items: Vec<PlaylistItem>,
    /// Markers scoped to this arrangement (`eid 148`/`33`/`34`/`205`).
    pub markers: Vec<TimeMarker>,
    /// Raw arrangement summary (`eid 242`), if present.
    pub raw_summary: Option<Arc<[u8]>>,
}

impl Arrangement {
    /// Creates an empty playlist arrangement with index `index`.
    pub fn new(index: u16) -> Self {
        Self {
            index,
            name: String::new(),
            tracks: Vec::new(),
            items: Vec::new(),
            markers: Vec::new(),
            raw_summary: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_reserved_clip_bytes_when_editing() {
        let mut bytes = [0u8; 32];
        bytes[4..6].copy_from_slice(&DEFAULT_PATTERN_BASE.to_le_bytes());
        bytes[20..24].copy_from_slice(&[0x12, 0x34, 0x56, 0x78]);
        let (mut items, _, _) = parse_playlist_items(&bytes, PlaylistItemLayout::V32, 500, 1);
        items[0].position = 192;
        let mut encoded = Vec::new();
        items[0]
            .encode_into(PlaylistItemLayout::V32, 500, &mut encoded)
            .unwrap();
        assert_eq!(&encoded[20..24], &[0x12, 0x34, 0x56, 0x78]);
    }

    #[test]
    fn parses_88_byte_playlist_items_with_fades_and_gain() {
        let mut rec = vec![0u8; 88];
        rec[0..4].copy_from_slice(&384i32.to_le_bytes());
        rec[4..6].copy_from_slice(&0x5000u16.to_le_bytes());
        rec[6..8].copy_from_slice(&0x5003u16.to_le_bytes());
        rec[8..12].copy_from_slice(&768u32.to_le_bytes());
        rec[12..16].copy_from_slice(&498i32.to_le_bytes());
        rec[18..20].copy_from_slice(&0x2001u16.to_le_bytes()); // muted + locked
        rec[24..28].copy_from_slice(&(-1.0f32).to_le_bytes());
        rec[28..32].copy_from_slice(&(-1.0f32).to_le_bytes());
        rec[32..36].copy_from_slice(&42u32.to_le_bytes());
        rec[36..40].copy_from_slice(&25.5f32.to_le_bytes()); // fade_in
        rec[44..48].copy_from_slice(&120.0f32.to_le_bytes()); // fade_out
        rec[52..56].copy_from_slice(&0.75f32.to_le_bytes()); // gain
        rec[56..60].copy_from_slice(&2u32.to_le_bytes()); // fade_flags
        rec[64..72].copy_from_slice(&1.5f64.to_le_bytes()); // stretch_ratio
        rec[76..80].copy_from_slice(&(-1i32).to_le_bytes());

        let (items, rem, trunc) = parse_playlist_items(&rec, PlaylistItemLayout::V88, 500, 100);
        assert_eq!(rem, 0);
        assert!(!trunc);
        assert_eq!(items.len(), 1);
        let it = &items[0];
        assert_eq!(it.kind, PlaylistClipKind::Pattern(3));
        assert_eq!(it.track_index, Some(2));
        assert_eq!(it.unique_id, Some(42));
        assert!(it.is_muted());
        assert!(it.is_locked());
        assert!((it.fade_in.unwrap() - 25.5).abs() < 1e-4);
        assert!((it.fade_out.unwrap() - 120.0).abs() < 1e-4);
        assert!((it.gain.unwrap() - 0.75).abs() < 1e-4);
        assert_eq!(it.fade_flags, Some(2));
        assert!((it.stretch_ratio.unwrap() - 1.5).abs() < 1e-9);
        assert_eq!(it.crossfade_target, Some(-1));
    }
}
