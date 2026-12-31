//! Playlist arrangements, tracks, clip placement items (`32`/`60`/`80`/`88`-byte records), and markers.

use std::sync::Arc;

use crate::channels::RgbColor;
use crate::reader::BinaryReader;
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
        let i32_at = |o: usize| -> Option<i32> {
            raw_info
                .get(o..o + 4)
                .and_then(|s| s.try_into().ok())
                .map(i32::from_le_bytes)
        };
        let index = if raw_info.len() >= 4 {
            u32::from_le_bytes([raw_info[0], raw_info[1], raw_info[2], raw_info[3]])
        } else {
            0
        };
        let color = (raw_info.len() >= 8).then(|| {
            RgbColor::from_fl_u32(u32::from_le_bytes([
                raw_info[4],
                raw_info[5],
                raw_info[6],
                raw_info[7],
            ]))
        });
        let icon = (raw_info.len() >= 12)
            .then(|| u32::from_le_bytes([raw_info[8], raw_info[9], raw_info[10], raw_info[11]]));
        let enabled = (raw_info.len() >= 13).then(|| raw_info[12] != 0);
        let height = (raw_info.len() >= 17)
            .then(|| f32::from_le_bytes([raw_info[13], raw_info[14], raw_info[15], raw_info[16]]));
        let grouped = raw_info.get(46).map(|&b| b != 0);
        let locked = raw_info.get(47).map(|&b| b != 0);
        let collapsed = raw_info.get(61).map(|&b| b == 0);
        let performance = if raw_info.len() >= 46 {
            Some(PlaylistPerfSettings {
                motion: i32_at(22).unwrap_or(0).clamp(0, 255) as u8,
                press: i32_at(26).unwrap_or(0).clamp(0, 255) as u8,
                trigger_sync: i32_at(30).unwrap_or(5).clamp(0, 255) as u8,
                queue: i32_at(34).unwrap_or(0) != 0,
                tolerant: i32_at(38).unwrap_or(1) != 0,
                position_sync: i32_at(42).unwrap_or(0).clamp(0, 255) as u8,
            })
        } else {
            None
        };
        let track_link = if raw_info.len() >= 61 {
            let kind = i32_at(49).unwrap_or(0) as u32;
            let mixer_insert = i32_at(53).filter(|&v| v >= 0).map(|v| v as u16);
            let channel_index = i32_at(57).filter(|&v| v >= 0).map(|v| v as u16);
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

    let mut items = Vec::with_capacity(count);
    for idx in 0..count {
        let slice = &bytes[idx * rec_len..(idx + 1) * rec_len];
        let mut reader = BinaryReader::new(slice);
        let Ok(position) = reader.read_i32_le("playlist item pos") else {
            break;
        };
        let Ok(pattern_base) = reader.read_u16_le("playlist item pattern_base") else {
            break;
        };
        let Ok(raw_item_id) = reader.read_u16_le("playlist item id") else {
            break;
        };
        let Ok(length) = reader.read_u32_le("playlist item len") else {
            break;
        };
        let Ok(raw_track_index) = reader.read_i32_le("playlist item track") else {
            break;
        };
        let Ok(group) = reader.read_u16_le("playlist item group") else {
            break;
        };
        let Ok(flags) = reader.read_u16_le("playlist item flags") else {
            break;
        };
        let Ok(_unknown_20_24) = reader.read_u32_le("playlist item unknown") else {
            break;
        };
        let Ok(start_offset) = reader.read_f32_le("playlist item start_offset") else {
            break;
        };
        let Ok(end_offset) = reader.read_f32_le("playlist item end_offset") else {
            break;
        };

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

        let track_index =
            if raw_track_index >= 0 && (raw_track_index as usize) < default_playlist_tracks {
                Some((default_playlist_tracks - raw_track_index as usize) as u32)
            } else {
                None
            };

        let f32_at = |o: usize| {
            (slice.len() >= o + 4)
                .then(|| f32::from_le_bytes([slice[o], slice[o + 1], slice[o + 2], slice[o + 3]]))
        };
        let u32_at = |o: usize| {
            (slice.len() >= o + 4)
                .then(|| u32::from_le_bytes([slice[o], slice[o + 1], slice[o + 2], slice[o + 3]]))
        };

        let unique_id = u32_at(32);
        let fade_in = f32_at(36);
        let fade_in_tension = f32_at(40);
        let fade_out = f32_at(44);
        let fade_out_tension = f32_at(48);
        let gain = f32_at(52);
        let fade_flags = u32_at(56);
        let stretch_ratio = (slice.len() >= 72).then(|| {
            f64::from_le_bytes([
                slice[64], slice[65], slice[66], slice[67], slice[68], slice[69], slice[70],
                slice[71],
            ])
        });
        let crossfade_target = (slice.len() >= 80)
            .then(|| i32::from_le_bytes([slice[76], slice[77], slice[78], slice[79]]));
        let raw_extended = slice[32..].to_vec();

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
    pub fn from_arc(raw: Arc<[u8]>) -> Self {
        let scroll_x = if raw.len() >= 4 {
            i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]])
        } else {
            0
        };
        let scroll_y = if raw.len() >= 8 {
            i32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]])
        } else {
            0
        };
        let zoom_x = (raw.len() >= 24).then(|| {
            f64::from_le_bytes([
                raw[16], raw[17], raw[18], raw[19], raw[20], raw[21], raw[22], raw[23],
            ])
        });
        Self {
            scroll_x,
            scroll_y,
            zoom_x,
            raw,
        }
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
    pub(crate) fn new(index: u16) -> Self {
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
