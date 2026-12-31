//! Mixer inserts, effect slots, and routing/send topology.

use std::sync::Arc;

use crate::channels::RgbColor;
use crate::plugins::PluginState;

/// A single effect slot on a Mixer insert (`0..=9` historically, `0..=24` in FL 2026.2+).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MixerSlot {
    /// Zero-based slot index inside the insert (`eid 98`).
    pub index: u16,
    /// Optional custom slot display label (`eid 203`).
    pub name: Option<String>,
    /// Slot color (`eid 128`), if customized.
    pub color: Option<RgbColor>,
    /// Slot icon (`eid 155`).
    pub icon: Option<u32>,
    /// Effect plugin identity and opaque state (`eid 201` + `eid 213`).
    pub plugin: PluginState,
}

impl MixerSlot {
    pub(crate) fn new(index: u16) -> Self {
        Self {
            index,
            name: None,
            color: None,
            icon: None,
            plugin: PluginState::from_raw(None, None),
        }
    }

    /// Returns `true` if a plugin is loaded in this slot.
    pub fn is_populated(&self) -> bool {
        !self.plugin.name.is_empty() || self.plugin.state.is_some()
    }
}

/// A Mixer track insert (Master is index `0`, followed by numbered inserts).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MixerInsert {
    /// Zero-based insert index (`0` = Master).
    pub index: usize,
    /// Insert name (`eid 204`).
    pub name: Option<String>,
    /// Insert color (`eid 149`).
    pub color: Option<RgbColor>,
    /// Insert icon (`eid 155`).
    pub icon: Option<u32>,
    /// External audio input index (`eid 147`, `None` / `-1` when unassigned).
    pub input: Option<i32>,
    /// External audio output index (`eid 154`, `None` / `-1` when unassigned).
    pub output: Option<i32>,
    /// Raw insert flags byte (`eid 42`).
    pub flags_byte: Option<u8>,
    /// Route-to-master flag (`eid 49`).
    pub route_to_master: Option<bool>,
    /// Raw `MixerInsertParams` payload (`eid 236`: `5`, `8`, or `12` bytes depending on version).
    pub raw_params: Option<Arc<[u8]>>,
    /// Decoded 32-bit flags word from `eid 236` (`bytes[4..8]` in 8B/12B layouts).
    pub param_flags: Option<u32>,
    /// Target insert indices this insert routes/sends to (derived from `eid 235` where byte != `0`).
    pub routed_to: Vec<usize>,
    /// Raw routing row bytes (`eid 235`) preserved verbatim.
    pub raw_routing: Option<Arc<[u8]>>,
    /// Effect slots belonging to this insert (`eid 98`).
    pub slots: Vec<MixerSlot>,
    /// Initialized mixer controls (e.g., volume/pan/stereo separation) matched from `eid 225` when available.
    pub volume_raw: Option<i32>,
    /// Initialized pan control value from `eid 225`, if present.
    pub pan_raw: Option<i32>,
}

impl MixerInsert {
    pub(crate) fn new(index: usize) -> Self {
        Self {
            index,
            name: None,
            color: None,
            icon: None,
            input: None,
            output: None,
            flags_byte: None,
            route_to_master: None,
            raw_params: None,
            param_flags: None,
            routed_to: Vec::new(),
            raw_routing: None,
            slots: Vec::new(),
            volume_raw: None,
            pan_raw: None,
        }
    }

    /// Returns `true` if the insert is enabled/unmuted according to `param_flags` (`bit 2` = `0x04` when 8/12B).
    ///
    /// Returns `None` if `param_flags` was not decoded.
    pub fn is_fx_enabled(&self) -> Option<bool> {
        self.param_flags.map(|f| (f & 0x04) != 0)
    }

    /// Returns `true` if the insert is muted (`param_flags` bit `0x01` or `0x02` depending on era;
    /// exposed conservatively via `param_flags` bit check when confirmed).
    pub fn populated_slots(&self) -> impl Iterator<Item = &MixerSlot> {
        self.slots.iter().filter(|s| s.is_populated())
    }
}

/// Complete Mixer state containing all inserts and global mixer selection.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Mixer {
    /// Currently selected mixer insert index (`eid 100`).
    pub current_insert: Option<u16>,
    /// Ordered mixer inserts (`0` = Master, `1..N` = Inserts).
    pub inserts: Vec<MixerInsert>,
}

/// Decodes active target insert indices from a `MixerRouting` (`eid 235`) payload.
pub fn parse_routing_targets(bytes: &[u8]) -> Vec<usize> {
    bytes
        .iter()
        .enumerate()
        .filter_map(|(idx, &flag)| if flag != 0 { Some(idx) } else { None })
        .collect()
}

/// Extracts `param_flags` from `MixerInsertParams` (`eid 236`) when length >= 8.
pub fn parse_mixer_param_flags(bytes: &[u8]) -> Option<u32> {
    if bytes.len() >= 8 {
        Some(u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dynamic_and_fixed_routing_rows() {
        assert_eq!(parse_routing_targets(&[1]), vec![0]);
        assert_eq!(parse_routing_targets(&[0]), Vec::<usize>::new());
        assert_eq!(parse_routing_targets(&[0, 0, 1, 0, 1]), vec![2, 4]);
    }
}
