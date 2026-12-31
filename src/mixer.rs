//! Mixer inserts, effect slots, parameter records (`eid 225`), and routing/send topology.

use std::sync::Arc;

use crate::channels::RgbColor;
use crate::error::{OpenFlpError, Result};
use crate::plugins::PluginState;
use crate::reader::BinaryReader;
use crate::versions::MixerRoutingLayout;

/// Place encoding base for mixer inserts and slots (`0x7000 + insert * 64 + slot`).
pub const MIXER_PLACE_BASE: u32 = 0x7000;
/// Place code for project-global main volume inside `eid 225` / `eid 216`.
pub const PROJECT_PLACE: u32 = 0x4000;

/// Send level from one mixer insert to a target insert (`eid 225` sub-ID `0x2000 + target`).
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MixerSend {
    /// Target insert index.
    pub target: usize,
    /// Raw send level (`12800` = `100%` unity).
    pub level_raw: i32,
    /// Normalized linear send level (`level_raw / 12800.0`).
    pub level: f32,
}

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
    /// Slot active/bypass state from `eid 225` (`param 0x1f00`: `1` = enabled, `0` = bypassed).
    pub enabled: Option<bool>,
    /// Raw wet/dry mix level from `eid 225` (`param 0x1f01`: `0..=12800`).
    pub mix_raw: Option<i32>,
    /// Normalized wet/dry mix (`0.0..=1.0`), derived from `mix_raw / 12800.0`.
    pub mix: Option<f32>,
    /// Effect plugin identity and opaque state (`eid 201` + `eid 213`).
    pub plugin: PluginState,
}

impl MixerSlot {
    /// Creates an empty mixer effect slot at 0-based `index`.
    pub fn new(index: u16) -> Self {
        Self {
            index,
            name: None,
            color: None,
            icon: None,
            enabled: None,
            mix_raw: None,
            mix: None,
            plugin: PluginState::from_raw(None, None),
        }
    }

    /// Sets normalized wet/dry mix (`0.0..=1.0`) and keeps `mix_raw` synchronized.
    pub fn set_mix(&mut self, mix: f32) {
        let clamped = mix.clamp(0.0, 1.0);
        self.mix = Some(clamped);
        self.mix_raw = Some((clamped * 12800.0).round() as i32);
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
    /// Insert icon (`eid 95` or `155`).
    pub icon: Option<u32>,
    /// External audio input index (`eid 154`, `None` / `-1` when unassigned).
    pub input: Option<i32>,
    /// External audio output index (`eid 147`, `None` / `-1` when unassigned).
    pub output: Option<i32>,
    /// Recording source mode (`eid 165`).
    pub rec_source: Option<i32>,
    /// Input monitor mode (`eid 166`).
    pub monitor_mode: Option<i32>,
    /// Raw insert flags byte (`eid 42`).
    pub flags_byte: Option<u8>,
    /// Route-to-master flag (`eid 49`).
    pub route_to_master: Option<bool>,
    /// Raw `MixerInsertParams` payload (`eid 236`: `5`, `8`, or `12` bytes depending on version).
    pub raw_params: Option<Arc<[u8]>>,
    /// Decoded 32-bit flags word from `eid 236` (`bytes[4..8]` in 8B/12B layouts).
    pub param_flags: Option<u32>,
    /// Output latency compensation in milliseconds (`eid 236`).
    pub latency_out_ms: Option<f32>,
    /// Input latency compensation in milliseconds (`eid 236`).
    pub latency_in_ms: Option<f32>,
    /// Target insert indices this insert routes/sends to (derived from `eid 235` where byte != `0`).
    pub routed_to: Vec<usize>,
    /// Raw routing row bytes (`eid 235`) preserved verbatim.
    pub raw_routing: Option<Arc<[u8]>>,
    /// Effect slots belonging to this insert (`eid 98`).
    pub slots: Vec<MixerSlot>,
    /// Raw insert fader volume from `eid 225` (`0x1fc0`, `12800` = `0 dB` / unity).
    pub volume_raw: Option<i32>,
    /// Normalized insert fader volume (`volume_raw / 12800.0`).
    pub volume: Option<f32>,
    /// Raw insert pan from `eid 225` (`0x1fc1`, `0` = center, `±6400` = full L/R).
    pub pan_raw: Option<i32>,
    /// Normalized insert pan (`-1.0..=1.0`, `pan_raw / 6400.0`).
    pub pan: Option<f32>,
    /// Raw stereo separation from `eid 225` (`0x1fc2`, `0` = default, `±64` = merged/separated).
    pub stereo_separation_raw: Option<i32>,
    /// Normalized stereo separation (`stereo_separation_raw / 64.0`).
    pub stereo_separation: Option<f32>,
    /// 3-band built-in EQ gains (`0x1fd0`, `0x1fd1`, `0x1fd2`).
    pub eq_gains_raw: [Option<i32>; 3],
    /// 3-band built-in EQ frequencies (`0x1fd8`, `0x1fd9`, `0x1fda`).
    pub eq_freqs_raw: [Option<i32>; 3],
    /// 3-band built-in EQ bandwidths (`0x1fe0`, `0x1fe1`, `0x1fe2`).
    pub eq_bandwidths_raw: [Option<i32>; 3],
    /// Send levels to other inserts decoded from `eid 225` (`0x2000 + target`).
    pub sends: Vec<MixerSend>,
}

impl MixerInsert {
    /// Creates a new empty mixer insert at `index` (`0` = Master).
    pub fn new(index: usize) -> Self {
        Self {
            index,
            name: None,
            color: None,
            icon: None,
            input: None,
            output: None,
            rec_source: None,
            monitor_mode: None,
            flags_byte: None,
            route_to_master: None,
            raw_params: None,
            param_flags: None,
            latency_out_ms: None,
            latency_in_ms: None,
            routed_to: Vec::new(),
            raw_routing: None,
            slots: Vec::new(),
            volume_raw: None,
            volume: None,
            pan_raw: None,
            pan: None,
            stereo_separation_raw: None,
            stereo_separation: None,
            eq_gains_raw: [None; 3],
            eq_freqs_raw: [None; 3],
            eq_bandwidths_raw: [None; 3],
            sends: Vec::new(),
        }
    }

    /// Sets normalized insert fader volume (`0.0..=2.0`, `1.0` = `12800`) and synchronizes `volume_raw`.
    ///
    /// Values outside `[0.0, 2.0]` are clamped before scaling.
    pub fn set_volume(&mut self, volume: f32) {
        let clamped = volume.clamp(0.0, 2.0);
        self.volume = Some(clamped);
        self.volume_raw = Some((clamped * 12800.0).round() as i32);
    }

    /// Sets normalized insert pan (`-1.0..=1.0`, `0.0` center) and synchronizes `pan_raw` (`±6400`).
    ///
    /// Values outside `[-1.0, 1.0]` are clamped.
    pub fn set_pan(&mut self, pan: f32) {
        let clamped = pan.clamp(-1.0, 1.0);
        self.pan = Some(clamped);
        self.pan_raw = Some((clamped * 6400.0).round() as i32);
    }

    /// Sets normalized stereo separation (`-1.0..=1.0`) and synchronizes `stereo_separation_raw` (`±64`).
    ///
    /// Values outside `[-1.0, 1.0]` are clamped.
    pub fn set_stereo_separation(&mut self, sep: f32) {
        let clamped = sep.clamp(-1.0, 1.0);
        self.stereo_separation = Some(clamped);
        self.stereo_separation_raw = Some((clamped * 64.0).round() as i32);
    }

    /// Returns `true` if the insert FX chain is enabled (`param_flags & 0x04 != 0`).
    pub fn is_fx_enabled(&self) -> Option<bool> {
        self.param_flags.map(|f| (f & 0x04) != 0)
    }

    /// Returns `true` if the insert polarity is inverted (`param_flags & 0x01 != 0`).
    pub fn is_polarity_reversed(&self) -> Option<bool> {
        self.param_flags.map(|f| (f & 0x01) != 0)
    }

    /// Returns `true` if stereo channels are swapped (`param_flags & 0x02 != 0`).
    pub fn is_stereo_swapped(&self) -> Option<bool> {
        self.param_flags.map(|f| (f & 0x02) != 0)
    }

    /// Returns `true` if the mixer insert is enabled (`param_flags & 0x08 != 0`).
    pub fn is_enabled(&self) -> Option<bool> {
        self.param_flags.map(|f| (f & 0x08) != 0)
    }

    /// Returns `true` if threaded processing is disabled (`param_flags & 0x10 != 0`).
    pub fn is_threaded(&self) -> Option<bool> {
        self.param_flags.map(|f| (f & 0x10) == 0)
    }

    /// Mixer dock strip position (`0` left, `1` middle, `2` right; bits `6..8` of `param_flags`).
    pub fn dock_mode(&self) -> Option<u8> {
        self.param_flags.map(|f| ((f & 0xC0) >> 6) as u8)
    }

    /// Returns `true` if a visual separator precedes this insert (`param_flags & 0x0400 != 0`).
    pub fn is_separator(&self) -> Option<bool> {
        self.param_flags.map(|f| (f & 0x0400) != 0)
    }

    /// Returns `true` if solo/mute lock is enabled (`param_flags & 0x0800 != 0`).
    pub fn is_mute_locked(&self) -> Option<bool> {
        self.param_flags.map(|f| (f & 0x0800) != 0)
    }

    /// Iterates over populated effect slots on this insert.
    pub fn populated_slots(&self) -> impl Iterator<Item = &MixerSlot> {
        self.slots.iter().filter(|s| s.is_populated())
    }
}

/// Complete Mixer state containing all inserts, parameter records, and global mixer selection.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Mixer {
    /// Declared mixer insert count (`eid 103`, FL 24.2+ dynamic mixer), if present.
    pub declared_insert_count: Option<u16>,
    /// Currently selected mixer insert index (`eid 100` in legacy FL).
    pub current_insert: Option<u16>,
    /// Ordered mixer inserts (`0` = Master, `1..N` = Inserts).
    pub inserts: Vec<MixerInsert>,
    /// Raw `eid 225` (`MixerParams`) 12-byte records preserved verbatim.
    pub raw_param_records: Vec<MixerParamRecord>,
}

/// A 12-byte parameter entry inside event `225` (`MixerParams`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MixerParamRecord {
    /// Reserved / header word (`bytes[0..4]`).
    pub head: u32,
    /// Target place + parameter ID (`bytes[4..8]`): `(place << 16) | param_id`.
    pub target: u32,
    /// Signed 32-bit parameter value (`bytes[8..12]`).
    pub value: i32,
}

impl MixerParamRecord {
    /// Returns the upper 16-bit place code (`0x4000` project, `0x7000 + insert*64 + slot` mixer).
    #[inline]
    pub const fn place(&self) -> u16 {
        (self.target >> 16) as u16
    }

    /// Returns the lower 16-bit parameter identifier.
    #[inline]
    pub const fn param_id(&self) -> u16 {
        (self.target & 0xFFFF) as u16
    }

    /// Decodes `(insert_index, slot_index)` relative to `mixer_place_base` (`0x2000` or `0x7000`).
    #[inline]
    pub const fn mixer_location_with_base(&self, base: u32) -> Option<(usize, usize)> {
        let place = self.place() as u32;
        if place < base {
            return None;
        }
        let rel = (place - base) as usize;
        Some((rel >> 6, rel & 0x3F))
    }

    /// Decodes `(insert_index, slot_index)` when `place >= 0x7000`.
    #[inline]
    pub const fn mixer_location(&self) -> Option<(usize, usize)> {
        self.mixer_location_with_base(MIXER_PLACE_BASE)
    }
}

/// Parses 12-byte records from `eid 225` (`MixerParams`).
pub fn parse_mixer_param_records(
    bytes: &[u8],
    max_records: usize,
) -> (Vec<MixerParamRecord>, usize) {
    const REC: usize = 12;
    let total = bytes.len() / REC;
    let remainder = bytes.len() % REC;
    let count = total.min(max_records);

    let mut out = Vec::with_capacity(count);
    let mut reader = BinaryReader::new(&bytes[..count * REC]);
    while !reader.is_eof() {
        let Ok(head) = reader.read_u32_le("mixer param head") else {
            break;
        };
        let Ok(target) = reader.read_u32_le("mixer param target") else {
            break;
        };
        let Ok(value) = reader.read_i32_le("mixer param value") else {
            break;
        };
        out.push(MixerParamRecord {
            head,
            target,
            value,
        });
    }
    (out, remainder)
}

/// Applies parsed `MixerParamRecord`s onto `mixer.inserts` and returns optional project `main_volume` (`0x4000_0000`).
pub(crate) fn apply_mixer_param_records(
    mixer: &mut Mixer,
    records: &[MixerParamRecord],
    mixer_place_base: u32,
) -> Option<u16> {
    let mut main_volume = None;
    let is_legacy_base = mixer_place_base == 0x2000;

    for &rec in records {
        if u32::from(rec.place()) == PROJECT_PLACE && rec.param_id() == 0x0000 {
            main_volume = Some(rec.value.clamp(0, u16::MAX as i32) as u16);
            continue;
        }

        let Some((insert_idx, slot_idx)) = rec.mixer_location_with_base(mixer_place_base) else {
            continue;
        };
        if !is_legacy_base && u32::from(rec.place()) == PROJECT_PLACE {
            continue;
        }
        let Some(ins) = mixer.inserts.get_mut(insert_idx) else {
            // Dynamic "Current" track (e.g., place 0xed40 -> insert 501) may exceed stored inserts.
            continue;
        };

        let pid = rec.param_id();
        match pid {
            0x1f00 => {
                if let Some(slot) = ins
                    .slots
                    .iter_mut()
                    .find(|s| usize::from(s.index) == slot_idx)
                {
                    slot.enabled = Some(rec.value != 0);
                }
            }
            0x1f01 => {
                if let Some(slot) = ins
                    .slots
                    .iter_mut()
                    .find(|s| usize::from(s.index) == slot_idx)
                {
                    slot.mix_raw = Some(rec.value);
                    slot.mix = Some((rec.value as f32 / 12800.0).clamp(0.0, 1.0));
                }
            }
            0x1f40..=0x1fbe if is_legacy_base => {
                let target = (pid - 0x1f40) as usize;
                let level = rec.value as f32 / 12800.0;
                if let Some(existing) = ins.sends.iter_mut().find(|s| s.target == target) {
                    existing.level_raw = rec.value;
                    existing.level = level;
                } else {
                    ins.sends.push(MixerSend {
                        target,
                        level_raw: rec.value,
                        level,
                    });
                }
            }
            0x1fc0 => {
                ins.volume_raw = Some(rec.value);
                ins.volume = Some((rec.value as f32 / 12800.0).clamp(0.0, 2.0));
            }
            0x1fc1 => {
                ins.pan_raw = Some(rec.value);
                ins.pan = Some((rec.value as f32 / 6400.0).clamp(-1.0, 1.0));
            }
            0x1fc2 => {
                ins.stereo_separation_raw = Some(rec.value);
                ins.stereo_separation = Some((rec.value as f32 / 64.0).clamp(-1.0, 1.0));
            }
            0x1fd0..=0x1fd2 => ins.eq_gains_raw[(pid - 0x1fd0) as usize] = Some(rec.value),
            0x1fd8..=0x1fda => ins.eq_freqs_raw[(pid - 0x1fd8) as usize] = Some(rec.value),
            0x1fe0..=0x1fe2 => ins.eq_bandwidths_raw[(pid - 0x1fe0) as usize] = Some(rec.value),
            0x2000..=0x23ff => {
                let target = (pid - 0x2000) as usize;
                let level = rec.value as f32 / 12800.0;
                if let Some(existing) = ins.sends.iter_mut().find(|s| s.target == target) {
                    existing.level_raw = rec.value;
                    existing.level = level;
                } else {
                    ins.sends.push(MixerSend {
                        target,
                        level_raw: rec.value,
                        level,
                    });
                }
            }
            _ => {}
        }
    }

    main_volume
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

/// Decodes `(latency_out_ms, latency_in_ms)` from `eid 236` across `5B`, `8B`, and `12B` layouts.
pub(crate) fn parse_mixer_latency(bytes: &[u8], pre_12_8: bool) -> (Option<f32>, Option<f32>) {
    let f32_at = |o: usize| -> Option<f32> {
        bytes
            .get(o..o + 4)
            .and_then(|s| s.try_into().ok())
            .map(f32::from_le_bytes)
    };
    if bytes.len() >= 12 {
        (f32_at(0), f32_at(8))
    } else if bytes.len() >= 8 && !pre_12_8 {
        (f32_at(0), Some(0.0))
    } else if bytes.len() >= 5 {
        let val = -f32_at(0).unwrap_or(0.0);
        let is_out = if bytes.len() >= 8 {
            (bytes[4] & 0x20) != 0
        } else {
            bytes[4] != 0
        };
        if is_out {
            (Some(val), Some(0.0))
        } else {
            (Some(0.0), Some(val))
        }
    } else {
        (None, None)
    }
}

/// Encodes `MixerInsertParams` (`eid 236`) across `5`, `8`, and `12` byte layouts.
pub fn encode_mixer_insert_params(ins: &MixerInsert, size: usize, pre_12_8: bool) -> Vec<u8> {
    let target_len = match size {
        0..=5 => 5,
        6..=8 => 8,
        _ => 12,
    };
    let mut out = if let Some(raw) = &ins.raw_params {
        let mut buf = vec![0u8; target_len];
        let copy = raw.len().min(target_len);
        buf[..copy].copy_from_slice(&raw[..copy]);
        buf
    } else {
        let mut buf = vec![0u8; target_len];
        if target_len >= 8 {
            buf[4..8].copy_from_slice(&0x4Cu32.to_le_bytes());
        } else {
            buf[4] = 0x4C;
        }
        buf
    };

    if target_len >= 8 {
        if let Some(flags) = ins.param_flags {
            out[4..8].copy_from_slice(&flags.to_le_bytes());
        }
    } else if let Some(flags) = ins.param_flags {
        out[4] = flags as u8;
    }

    if target_len >= 12 {
        if let Some(v) = ins.latency_out_ms {
            out[0..4].copy_from_slice(&v.to_le_bytes());
        }
        if let Some(v) = ins.latency_in_ms {
            out[8..12].copy_from_slice(&v.to_le_bytes());
        }
    } else if target_len >= 8 && !pre_12_8 {
        if let Some(v) = ins.latency_out_ms {
            out[0..4].copy_from_slice(&v.to_le_bytes());
        }
    } else if let (Some(lat_out), Some(lat_in)) = (ins.latency_out_ms, ins.latency_in_ms) {
        if lat_out != 0.0 {
            out[0..4].copy_from_slice(&(-lat_out).to_le_bytes());
        } else if lat_in != 0.0 {
            out[0..4].copy_from_slice(&(-lat_in).to_le_bytes());
        }
    }

    out
}

/// Encodes active mixer routing targets into an `eid 235` (`MixerRouting`) byte slice.
pub fn encode_mixer_routing(routed_to: &[usize], layout: MixerRoutingLayout) -> Result<Vec<u8>> {
    match layout {
        MixerRoutingLayout::Fixed105 => {
            let mut out = vec![0u8; 105];
            for &t in routed_to {
                if t >= 105 {
                    return Err(OpenFlpError::UnsupportedWrite {
                        feature: "MixerInsert::routed_to >= 105",
                        reason: "FL 10-12.5 Fixed105 routing only supports inserts 0..104"
                            .to_string(),
                    });
                }
                out[t] = 1;
            }
            Ok(out)
        }
        MixerRoutingLayout::Fixed127 => {
            let mut out = vec![0u8; 127];
            for &t in routed_to {
                if t >= 127 {
                    return Err(OpenFlpError::UnsupportedWrite {
                        feature: "MixerInsert::routed_to >= 127",
                        reason: "FL 12.9-24.1 Fixed127 routing only supports inserts 0..126"
                            .to_string(),
                    });
                }
                out[t] = 1;
            }
            Ok(out)
        }
        MixerRoutingLayout::DynamicTrimmed => {
            let Some(&max_target) = routed_to.iter().max() else {
                return Ok(Vec::new());
            };
            let mut out = vec![0u8; max_target + 1];
            for &t in routed_to {
                out[t] = 1;
            }
            Ok(out)
        }
    }
}

/// Encodes all 12-byte [`MixerParamRecord`] entries to a serialized `eid 225` payload.
pub fn encode_mixer_param_records(records: &[MixerParamRecord]) -> Vec<u8> {
    let mut out = Vec::with_capacity(records.len() * 12);
    for rec in records {
        out.extend_from_slice(&rec.head.to_le_bytes());
        out.extend_from_slice(&rec.target.to_le_bytes());
        out.extend_from_slice(&rec.value.to_le_bytes());
    }
    out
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

    #[test]
    fn applies_eid_225_mixer_params_to_inserts_slots_and_sends() {
        let mut mixer = Mixer {
            declared_insert_count: Some(2),
            current_insert: None,
            inserts: vec![MixerInsert::new(0), MixerInsert::new(1)],
            raw_param_records: Vec::new(),
        };
        mixer.inserts[1].slots.push(MixerSlot::new(2));

        let records = vec![
            MixerParamRecord {
                head: 0,
                target: PROJECT_PLACE << 16,
                value: 12800,
            },
            MixerParamRecord {
                head: 0,
                target: ((MIXER_PLACE_BASE + 64) << 16) | 0x1fc0,
                value: 9600,
            },
            MixerParamRecord {
                head: 0,
                target: ((MIXER_PLACE_BASE + 64) << 16) | 0x1fc1,
                value: -3200,
            },
            MixerParamRecord {
                head: 0,
                target: ((MIXER_PLACE_BASE + 64) << 16) | 0x1fc2,
                value: 32,
            },
            MixerParamRecord {
                head: 0,
                target: ((MIXER_PLACE_BASE + 64 + 2) << 16) | 0x1f00,
                value: 1,
            },
            MixerParamRecord {
                head: 0,
                target: ((MIXER_PLACE_BASE + 64 + 2) << 16) | 0x1f01,
                value: 6400,
            },
            MixerParamRecord {
                head: 0,
                target: ((MIXER_PLACE_BASE + 64) << 16) | 0x2000,
                value: 12800,
            },
        ];

        let main_vol = apply_mixer_param_records(&mut mixer, &records, MIXER_PLACE_BASE);
        assert_eq!(main_vol, Some(12800));
        assert!((mixer.inserts[1].volume.unwrap() - 0.75).abs() < 1e-4);
        assert!((mixer.inserts[1].pan.unwrap() - (-0.5)).abs() < 1e-4);
        assert!((mixer.inserts[1].stereo_separation.unwrap() - 0.5).abs() < 1e-4);
        assert_eq!(mixer.inserts[1].slots[0].enabled, Some(true));
        assert!((mixer.inserts[1].slots[0].mix.unwrap() - 0.5).abs() < 1e-4);
        assert_eq!(mixer.inserts[1].sends.len(), 1);
        assert_eq!(mixer.inserts[1].sends[0].target, 0);
        assert!((mixer.inserts[1].sends[0].level - 1.0).abs() < 1e-4);
    }
}
