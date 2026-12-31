//! Playlist arrangements, tracks, and clip placement items (`32`/`60`/`80`/`88`-byte records).

use std::sync::Arc;

use crate::channels::RgbColor;
use crate::reader::BinaryReader;
use crate::versions::PlaylistItemLayout;

/// Default `pattern_base` threshold separating channel clips (`< 0x5000`) from pattern clips (`>= 0x5000`).
pub const DEFAULT_PATTERN_BASE: u16 = 0x5000;

/// Kind of clip referenced by a [`PlaylistItem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PlaylistClipKind {
    /// Pattern clip referencing `pattern_index` (typically `1`-based).
    Pattern(u16),
    /// Channel clip (Audio Clip or Automation Clip) referencing `channel_index` (`0`-based).
    Channel(u16),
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
    /// Track height multiplier (`f32` at `bytes[13..17]` or `bytes[16..20]` depending on version; preserved via raw).
    pub height: Option<f32>,
    /// Track locked-to-content / grouping flag (`eid 43`).
    pub locked_flag: Option<u8>,
    /// Full raw `eid 238` struct bytes preserved verbatim (`47`/`49`/`61`/`62`/`66`/`70` bytes).
    pub raw_info: Arc<[u8]>,
}

impl PlaylistTrack {
    /// Parses a `PlaylistTrackInfo` (`eid 238`) payload conservatively across FL 10 - 26 layouts.
    pub fn from_raw(raw_info: Arc<[u8]>) -> Self {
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

        Self {
            index,
            name: None,
            color,
            icon,
            enabled,
            height,
            locked_flag: None,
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
    /// Raw item flags (`bytes[18..20]`, e.g., muted bit `0x2000` / `0x0040`).
    pub flags: u16,
    /// Clip start trim/offset (`f32` at `bytes[24..28]`, `-1.0` when unset).
    pub start_offset: f32,
    /// Clip end trim/offset (`f32` at `bytes[28..32]`, `-1.0` when unset).
    pub end_offset: f32,
    /// Unique clip instance ID (`bytes[32..36]`, present in 60/80/88-byte records).
    pub unique_id: Option<u32>,
    /// Clip gain/stretch multiplier (`f32` at `bytes[52..56]`, present in 60/80/88-byte records).
    pub gain_or_scale: Option<f32>,
    /// Trailing extended bytes beyond byte `32` (`28`, `48`, or `56` bytes) preserved verbatim.
    pub raw_extended: Vec<u8>,
}

impl PlaylistItem {
    /// Returns `true` if the item's `flags` indicate a muted clip (`0x2000`).
    #[inline]
    pub const fn is_muted(&self) -> bool {
        (self.flags & 0x2000) != 0
    }
}

/// Decodes playlist clip records from an `eid 233` (`PlaylistItems`) payload.
///
/// Uses `layout` (`32`, `60`, `80`, or `88` bytes) and `default_playlist_tracks` (`199` or `500`)
/// to compute 1-based track numbers while preserving `raw_track_index` and any extended trailing bytes.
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

        let unique_id = (slice.len() >= 36)
            .then(|| u32::from_le_bytes([slice[32], slice[33], slice[34], slice[35]]));
        let gain_or_scale = (slice.len() >= 56)
            .then(|| f32::from_le_bytes([slice[52], slice[53], slice[54], slice[55]]));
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
            gain_or_scale,
            raw_extended,
        });
    }

    (items, remainder, truncated)
}

/// A Playlist Arrangement containing tracks, placed clip items, and arrangement-scoped time markers.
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
            raw_summary: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_88_byte_playlist_items() {
        let mut rec = vec![0u8; 88];
        rec[0..4].copy_from_slice(&384i32.to_le_bytes()); // pos
        rec[4..6].copy_from_slice(&0x5000u16.to_le_bytes()); // pattern_base
        rec[6..8].copy_from_slice(&0x5003u16.to_le_bytes()); // pattern 3
        rec[8..12].copy_from_slice(&768u32.to_le_bytes()); // len
        rec[12..16].copy_from_slice(&498i32.to_le_bytes()); // track 2 of 500
        rec[24..28].copy_from_slice(&(-1.0f32).to_le_bytes());
        rec[28..32].copy_from_slice(&(-1.0f32).to_le_bytes());
        rec[32..36].copy_from_slice(&42u32.to_le_bytes()); // unique id

        let (items, rem, trunc) = parse_playlist_items(&rec, PlaylistItemLayout::V88, 500, 100);
        assert_eq!(rem, 0);
        assert!(!trunc);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].kind, PlaylistClipKind::Pattern(3));
        assert_eq!(items[0].track_index, Some(2));
        assert_eq!(items[0].unique_id, Some(42));
    }
}
