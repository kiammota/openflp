//! FL Studio version identification, format profile selection, and compatibility matrix.

use crate::reader::StringEncoding;
use std::fmt;

/// Maximum FL Studio version validated or explicitly profiled by this library.
pub const MAX_KNOWN_VERSION: (u16, u16, u16) = (26, 2, 999);

/// Parsed FL Studio version tuple extracted from event `199` (`ProjectVersion`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FlVersion {
    /// Original raw string stored in event `199` (e.g., `"26.1.7.5654"` or `"11.1.0"`).
    pub raw: String,
    /// Major version component (e.g., `10`, `11`, `12`, `20`, `21`, `24`, `25`, `26`).
    pub major: u16,
    /// Minor version component.
    pub minor: u16,
    /// Patch version component.
    pub patch: u16,
    /// Optional build number component.
    pub build: Option<u32>,
}

impl FlVersion {
    /// Parses a version string from event `199`. Returns `None` if no numeric major version can be extracted.
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().trim_end_matches('\0');
        if trimmed.is_empty() {
            return None;
        }
        let mut parts = trimmed.split('.');
        let major: u16 = parts.next()?.parse().ok()?;
        let minor: u16 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let patch: u16 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        let build: Option<u32> = parts.next().and_then(|s| s.parse().ok());
        Some(Self {
            raw: trimmed.to_string(),
            major,
            minor,
            patch,
            build,
        })
    }

    /// Returns `(major, minor, patch)` for range comparisons.
    #[inline]
    pub const fn triplet(&self) -> (u16, u16, u16) {
        (self.major, self.minor, self.patch)
    }

    /// Returns a canonical representative [`FlVersion`] for a supported release series.
    pub fn for_series(series: VersionSeries) -> Option<Self> {
        let raw = match series {
            VersionSeries::Fl10 => "10.0.9",
            VersionSeries::Fl11 => "11.1.1",
            VersionSeries::Fl12 => "12.5.1",
            VersionSeries::Fl20 => "20.8.4",
            VersionSeries::Fl21 => "21.2.3",
            VersionSeries::Fl2024 => "24.2.0",
            VersionSeries::Fl2025 => "25.2.3",
            VersionSeries::Fl2026 => "26.1.7",
            VersionSeries::LegacyPre10 | VersionSeries::PostKnown | VersionSeries::Unknown => {
                return None;
            }
        };
        Self::parse(raw)
    }

    /// Maps the numeric version onto an FL Studio era/series.
    pub const fn series(&self) -> VersionSeries {
        match self.major {
            10 => VersionSeries::Fl10,
            11 => {
                if self.minor >= 5 {
                    VersionSeries::Fl12 // FL 11.5.x betas already use FL 12 UTF-16LE + 8-byte mixer params
                } else {
                    VersionSeries::Fl11
                }
            }
            12 => {
                if self.minor >= 9 {
                    VersionSeries::Fl20 // FL 12.9.x betas already use FL 20 127-insert mixer & 12B params
                } else {
                    VersionSeries::Fl12
                }
            }
            20 => {
                if self.minor >= 99 {
                    VersionSeries::Fl21 // FL 20.99.x betas already use 60-byte playlist items
                } else {
                    VersionSeries::Fl20
                }
            }
            21 => VersionSeries::Fl21,
            24 => VersionSeries::Fl2024,
            25 => VersionSeries::Fl2025,
            26 => VersionSeries::Fl2026,
            _ if self.major > 26 => VersionSeries::PostKnown,
            _ => VersionSeries::LegacyPre10,
        }
    }

    /// Returns `true` if the version exceeds `MAX_KNOWN_VERSION`.
    #[inline]
    pub const fn is_post_known(&self) -> bool {
        self.major > MAX_KNOWN_VERSION.0
            || (self.major == MAX_KNOWN_VERSION.0 && self.minor > MAX_KNOWN_VERSION.1)
    }

    /// Returns `true` if FL Studio stored project tempo as integer `u16` BPM (`eid 66`) instead of
    /// `eid 156` (`TempoMillis`), i.e., pre-FL 11 releases (`major < 11`).
    ///
    /// Confirmed against FL Studio `10.0.0.9` (`FL.exe`), which ignores `eid 156` and reads/writes `eid 66`.
    #[inline]
    pub const fn uses_legacy_tempo(&self) -> bool {
        self.major < 11
    }

    /// Returns `true` if mixer inserts emit `eid 201` + `eid 212` slot triplets without `eid 98`
    /// (`MixerSlotIndex`), confirmed on FL Studio `10.0.x`, `11.1.0`, and `12.1.0` (`< 12.5`).
    #[inline]
    pub const fn uses_legacy_mixer_slots(&self) -> bool {
        self.major < 12 || (self.major == 12 && self.minor < 5)
    }

    /// Returns `true` if mixer inserts declare per-insert dynamic slot count via `eid 53` (`>= 26.2`).
    #[inline]
    pub const fn uses_dynamic_slot_count(&self) -> bool {
        self.major > 26 || (self.major == 26 && self.minor >= 2)
    }
}

impl fmt::Display for FlVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

/// Logical FL Studio release era affecting binary `.flp` structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum VersionSeries {
    /// Earlier than FL Studio 10.
    LegacyPre10,
    /// FL Studio 10.x.
    Fl10,
    /// FL Studio 11.0 - 11.1.x.
    Fl11,
    /// FL Studio 11.5 (beta) through 12.5.x.
    Fl12,
    /// FL Studio 12.9 (beta) through 20.9.x.
    Fl20,
    /// FL Studio 20.99 (beta) through 21.x.
    Fl21,
    /// FL Studio 2024 (24.x).
    Fl2024,
    /// FL Studio 2025 (25.x).
    Fl2025,
    /// FL Studio 2026 (26.x, including 26.2).
    Fl2026,
    /// Newer than the highest version profiled by this crate.
    PostKnown,
    /// Version could not be determined from the file.
    Unknown,
}

/// Playlist item struct byte size (`eid 233`) across FL Studio eras.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PlaylistItemLayout {
    /// 32-byte record (FL 10.x through FL 20.8.x).
    V32,
    /// 60-byte record (FL 20.99 beta through FL 24.1.x).
    V60,
    /// 80-byte record (FL 24.2 beta / 2024.2 through FL 2025 / 25.2.x).
    V80,
    /// 88-byte record (FL 2026 / 26.1+).
    V88,
}

impl PlaylistItemLayout {
    /// Returns the record size in bytes.
    #[inline]
    pub const fn byte_len(self) -> usize {
        match self {
            Self::V32 => 32,
            Self::V60 => 60,
            Self::V80 => 80,
            Self::V88 => 88,
        }
    }
}

/// Mixer routing array encoding (`eid 235`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum MixerRoutingLayout {
    /// Fixed 105-byte routing array (FL 10 - 12.5).
    Fixed105,
    /// Fixed 127-byte routing array (FL 12.9 - 24.1).
    Fixed127,
    /// Variable-length trailing-zero-trimmed routing array for dynamic mixer tracks (FL 24.2+).
    DynamicTrimmed,
}

/// Wire and structural decoding profile resolved for a specific project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FormatProfile {
    /// String encoding used by text events (except ASCII event `199`).
    pub string_encoding: StringEncoding,
    /// Payload size in bytes for event `172` (`0xAC`): `4` classically, `3` in FL 25.2+.
    pub event_172_bytes: usize,
    /// Expected playlist item struct size (`eid 233`).
    pub playlist_item_layout: PlaylistItemLayout,
    /// Expected playlist track struct size (`eid 238`).
    pub playlist_track_bytes: usize,
    /// Expected mixer insert params struct size (`eid 236`).
    pub mixer_params_bytes: usize,
    /// Expected mixer routing layout (`eid 235`).
    pub mixer_routing_layout: MixerRoutingLayout,
    /// Default number of playlist tracks (`199` in FL 10-12, `500` in FL 20+).
    pub default_playlist_tracks: usize,
    /// Number of mixer effect slots per insert (`10` historically, up to `25` dynamic in 2026.2+).
    pub max_mixer_slots: usize,
    /// Mixer place base in `eid 225`/`227`/`216` (`0x2000` in `< 24.2`, `0x7000` in `>= 24.2`).
    pub mixer_place_base: u32,
}

impl FormatProfile {
    /// Derives the empirically verified `FormatProfile` from a parsed `FlVersion`.
    pub fn for_version(ver: Option<&FlVersion>) -> Self {
        let Some(v) = ver else {
            return Self::modern_default();
        };

        let triplet = v.triplet();
        let string_encoding = if triplet >= (11, 5, 0) {
            StringEncoding::Utf16Le
        } else {
            StringEncoding::Ansi
        };

        // Empirically observed: FL 25.2.3+ emits 0xAC (172) as a 3-byte payload.
        let event_172_bytes = if triplet >= (25, 2, 0) { 3 } else { 4 };

        // Empirically observed in eid 233 across 250 real FLPs.
        let playlist_item_layout = if triplet >= (26, 0, 0) {
            PlaylistItemLayout::V88
        } else if triplet >= (24, 2, 0) {
            PlaylistItemLayout::V80
        } else if triplet >= (20, 99, 0) {
            PlaylistItemLayout::V60
        } else {
            PlaylistItemLayout::V32
        };

        // Empirically observed in eid 238.
        let playlist_track_bytes = if triplet >= (24, 2, 0) {
            70
        } else if triplet >= (20, 1, 0) {
            66
        } else if triplet >= (20, 0, 0) {
            62
        } else if triplet >= (12, 9, 0) {
            61
        } else if triplet >= (12, 0, 0) {
            49
        } else if triplet >= (11, 0, 0) {
            47
        } else if triplet >= (9, 8, 0) {
            22
        } else {
            16
        };

        // Empirically observed in eid 236.
        let mixer_params_bytes = if triplet >= (12, 9, 0) {
            12
        } else if triplet >= (11, 5, 0) {
            8
        } else {
            5
        };

        // Empirically observed in eid 235.
        let mixer_routing_layout = if triplet >= (24, 2, 0) {
            MixerRoutingLayout::DynamicTrimmed
        } else if triplet >= (12, 9, 0) {
            MixerRoutingLayout::Fixed127
        } else {
            MixerRoutingLayout::Fixed105
        };

        let default_playlist_tracks = if triplet >= (12, 9, 0) {
            500
        } else if triplet >= (11, 0, 0) {
            199
        } else {
            99
        };
        let max_mixer_slots = if triplet >= (26, 2, 0) {
            25
        } else if triplet >= (11, 0, 0) {
            10
        } else {
            8
        };
        let mixer_place_base = if triplet >= (24, 2, 0) {
            0x7000
        } else {
            0x2000
        };

        Self {
            string_encoding,
            event_172_bytes,
            playlist_item_layout,
            playlist_track_bytes,
            mixer_params_bytes,
            mixer_routing_layout,
            default_playlist_tracks,
            max_mixer_slots,
            mixer_place_base,
        }
    }

    /// Resolves the canonical [`FormatProfile`] for a [`VersionSeries`].
    pub fn for_series(series: VersionSeries) -> Self {
        Self::for_version(FlVersion::for_series(series).as_ref())
    }

    /// Fallback profile used when version event `199` is absent.
    pub const fn modern_default() -> Self {
        Self {
            string_encoding: StringEncoding::Utf16Le,
            event_172_bytes: 4,
            playlist_item_layout: PlaylistItemLayout::V88,
            playlist_track_bytes: 70,
            mixer_params_bytes: 12,
            mixer_routing_layout: MixerRoutingLayout::DynamicTrimmed,
            default_playlist_tracks: 500,
            max_mixer_slots: 10,
            mixer_place_base: 0x7000,
        }
    }
}

/// Validation maturity status for a version or feature in the compatibility matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SupportLevel {
    /// Verified against real `.flp` files from that FL Studio release.
    ValidatedRealFiles,
    /// Implemented and covered by synthetic test fixtures (no real sample available locally).
    SyntheticTested,
    /// Partially decoded; some fields remain raw/opaque.
    PartiallyInterpreted,
    /// Format behavior not yet observed or verified.
    Unknown,
}

/// Row in the built-in version compatibility matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CompatibilityEntry {
    /// Version or version range label.
    pub version_range: &'static str,
    /// Series classification.
    pub series: VersionSeries,
    /// Overall container & event stream read support.
    pub container_and_events: SupportLevel,
    /// Semantic project/channel/pattern/playlist/mixer read support.
    pub semantic_model: SupportLevel,
    /// Byte-for-byte lossless re-serialization support.
    pub lossless_roundtrip: SupportLevel,
    /// Typed semantic field editing support.
    pub editing: SupportLevel,
    /// New project creation support.
    pub creation: SupportLevel,
    /// Observed acceptance by real FL Studio (`FL64.exe`) rendering/loading.
    pub fl_studio_acceptance: SupportLevel,
    /// Observed key structural traits.
    pub notes: &'static str,
}

/// Returns the documented compatibility matrix for FL Studio 10 through 2026.2.
pub const fn compatibility_matrix() -> &'static [CompatibilityEntry] {
    &[
        CompatibilityEntry {
            version_range: "10.0 - 10.0.9",
            series: VersionSeries::Fl10,
            container_and_events: SupportLevel::ValidatedRealFiles,
            semantic_model: SupportLevel::ValidatedRealFiles,
            lossless_roundtrip: SupportLevel::ValidatedRealFiles,
            editing: SupportLevel::ValidatedRealFiles,
            creation: SupportLevel::ValidatedRealFiles,
            fl_studio_acceptance: SupportLevel::ValidatedRealFiles,
            notes: "ANSI strings; eid 66 tempo; 32B playlist items (99 tracks); 22B tracks; 105x5B mixer (8 FX slots via 201+212); opened/saved/rendered in FL Studio 10.0.0.9",
        },
        CompatibilityEntry {
            version_range: "11.0 - 11.1",
            series: VersionSeries::Fl11,
            container_and_events: SupportLevel::ValidatedRealFiles,
            semantic_model: SupportLevel::ValidatedRealFiles,
            lossless_roundtrip: SupportLevel::ValidatedRealFiles,
            editing: SupportLevel::ValidatedRealFiles,
            creation: SupportLevel::SyntheticTested,
            fl_studio_acceptance: SupportLevel::PartiallyInterpreted,
            notes: "ANSI strings; 32B playlist items; 47B playlist tracks; 105x5B mixer without eid 98; eid 91 step events; edited 11.1 copy accepted by FL 26.2.3 (no native FL 11 binary)",
        },
        CompatibilityEntry {
            version_range: "12.0 - 12.5 (incl. 11.5 beta)",
            series: VersionSeries::Fl12,
            container_and_events: SupportLevel::ValidatedRealFiles,
            semantic_model: SupportLevel::ValidatedRealFiles,
            lossless_roundtrip: SupportLevel::ValidatedRealFiles,
            editing: SupportLevel::ValidatedRealFiles,
            creation: SupportLevel::SyntheticTested,
            fl_studio_acceptance: SupportLevel::PartiallyInterpreted,
            notes: "UTF-16LE strings; 32B playlist items (16-bit track + 16-bit group); 49B playlist tracks; 105x8B mixer (12.0-12.1 omits eid 98; 12.5+ uses post-slot eid 98); edited 12.1 copy accepted by FL 26.2.3",
        },
        CompatibilityEntry {
            version_range: "20.0 - 20.9 (incl. 12.9 beta)",
            series: VersionSeries::Fl20,
            container_and_events: SupportLevel::ValidatedRealFiles,
            semantic_model: SupportLevel::ValidatedRealFiles,
            lossless_roundtrip: SupportLevel::ValidatedRealFiles,
            editing: SupportLevel::ValidatedRealFiles,
            creation: SupportLevel::SyntheticTested,
            fl_studio_acceptance: SupportLevel::ValidatedRealFiles,
            notes: "UTF-16LE; 32B items; 61-66B tracks; 127x12B mixer; 0x2000 base; edited 20.9.2 & created Fl20 rendered in FL64",
        },
        CompatibilityEntry {
            version_range: "21.0 - 21.2 (incl. 20.99 beta)",
            series: VersionSeries::Fl21,
            container_and_events: SupportLevel::ValidatedRealFiles,
            semantic_model: SupportLevel::ValidatedRealFiles,
            lossless_roundtrip: SupportLevel::ValidatedRealFiles,
            editing: SupportLevel::SyntheticTested,
            creation: SupportLevel::SyntheticTested,
            fl_studio_acceptance: SupportLevel::Unknown,
            notes: "UTF-16LE; 60B playlist items; 66B tracks; 127x12B mixer",
        },
        CompatibilityEntry {
            version_range: "2024 (24.0 - 24.2)",
            series: VersionSeries::Fl2024,
            container_and_events: SupportLevel::ValidatedRealFiles,
            semantic_model: SupportLevel::ValidatedRealFiles,
            lossless_roundtrip: SupportLevel::ValidatedRealFiles,
            editing: SupportLevel::ValidatedRealFiles,
            creation: SupportLevel::SyntheticTested,
            fl_studio_acceptance: SupportLevel::ValidatedRealFiles,
            notes: "24.2 introduces 80B playlist items, 70B tracks, dynamic mixer; edited 24.2.99 Empty.flp accepted by FL64",
        },
        CompatibilityEntry {
            version_range: "2025 (25.1 - 25.2)",
            series: VersionSeries::Fl2025,
            container_and_events: SupportLevel::ValidatedRealFiles,
            semantic_model: SupportLevel::ValidatedRealFiles,
            lossless_roundtrip: SupportLevel::ValidatedRealFiles,
            editing: SupportLevel::ValidatedRealFiles,
            creation: SupportLevel::SyntheticTested,
            fl_studio_acceptance: SupportLevel::ValidatedRealFiles,
            notes: "80B items; 25.1.6/25.2.3 edited real files verified in FL 2026 CLI render; 25.2.3+ uses 3B event 0xAC",
        },
        CompatibilityEntry {
            version_range: "2026 - 2026.1",
            series: VersionSeries::Fl2026,
            container_and_events: SupportLevel::ValidatedRealFiles,
            semantic_model: SupportLevel::ValidatedRealFiles,
            lossless_roundtrip: SupportLevel::ValidatedRealFiles,
            editing: SupportLevel::ValidatedRealFiles,
            creation: SupportLevel::ValidatedRealFiles,
            fl_studio_acceptance: SupportLevel::ValidatedRealFiles,
            notes: "88B items; 70B tracks; created and edited 26.1.1/26.1.7 projects rendered cleanly with FL64.exe exit=0",
        },
        CompatibilityEntry {
            version_range: "2026.2",
            series: VersionSeries::Fl2026,
            container_and_events: SupportLevel::ValidatedRealFiles,
            semantic_model: SupportLevel::ValidatedRealFiles,
            lossless_roundtrip: SupportLevel::ValidatedRealFiles,
            editing: SupportLevel::ValidatedRealFiles,
            creation: SupportLevel::ValidatedRealFiles,
            fl_studio_acceptance: SupportLevel::ValidatedRealFiles,
            notes: "Up to 25 dynamic mixer FX slots (eid 53 + post-slot eid 98); 12-slot project rendered & re-saved in real FL64.exe 26.2.3.5893",
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions_and_profiles_accurately() {
        let v10 = FlVersion::parse("10.9.0").unwrap();
        assert_eq!(v10.series(), VersionSeries::Fl10);
        let p10 = FormatProfile::for_version(Some(&v10));
        assert_eq!(p10.string_encoding, StringEncoding::Ansi);
        assert_eq!(p10.playlist_item_layout, PlaylistItemLayout::V32);
        assert_eq!(p10.mixer_params_bytes, 5);

        let v25 = FlVersion::parse("25.2.3.5171").unwrap();
        assert_eq!(v25.series(), VersionSeries::Fl2025);
        let p25 = FormatProfile::for_version(Some(&v25));
        assert_eq!(p25.event_172_bytes, 3);
        assert_eq!(p25.playlist_item_layout, PlaylistItemLayout::V80);

        let v26 = FlVersion::parse("26.1.7.5654").unwrap();
        assert_eq!(v26.series(), VersionSeries::Fl2026);
        assert!(!v26.is_post_known());
        let p26 = FormatProfile::for_version(Some(&v26));
        assert_eq!(p26.playlist_item_layout, PlaylistItemLayout::V88);

        let future = FlVersion::parse("27.0.0.1").unwrap();
        assert!(future.is_post_known());
        assert_eq!(future.series(), VersionSeries::PostKnown);
    }
}
