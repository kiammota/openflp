//! Patterns, Piano Roll notes (`24`-byte records), pattern loops, and controller events.

use std::sync::Arc;

use crate::channels::RgbColor;
use crate::playlist::TimeMarker;
use crate::reader::BinaryReader;

/// Byte length of each Piano Roll note record inside event `224` (`PatternNotes`).
pub const NOTE_RECORD_BYTES: usize = 24;

/// A single Piano Roll note decoded from event `224` (`PatternNotes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Note {
    /// Start position in ticks (relative to the pattern start).
    pub position: u32,
    /// Raw 16-bit note flags (`0x4000` default; slide bit `0x0008`, portamento `0x0010`, etc.).
    pub flags: u16,
    /// Target Channel Rack index (`0`-based).
    pub channel_index: u16,
    /// Duration in ticks (`0` for step-sequencer trigger steps).
    pub duration: u32,
    /// MIDI note key (`60` = C5 in FL Studio convention).
    pub key: i32,
    /// Fine pitch offset (`120` = center).
    pub fine_pitch: u16,
    /// Release velocity (`0..=127`, `64` default).
    pub release: u8,
    /// MIDI channel / note color index (`0..=15`).
    pub midi_channel: u8,
    /// Note panning (`0..=127`, `64` = center).
    pub pan: u8,
    /// Note velocity (`0..=127`).
    pub velocity: u8,
    /// Note Mod X (`0..=255`, `128` = center).
    pub mod_x: u8,
    /// Note Mod Y (`0..=255`, `128` = center).
    pub mod_y: u8,
}

impl Note {
    /// Returns `true` if the FL Studio slide flag (`0x0008`) is set on this note.
    #[inline]
    pub const fn is_slide(&self) -> bool {
        (self.flags & 0x0008) != 0
    }

    /// Returns `true` if portamento is set (`midi_channel` bit `0x10` or `flags` bit `0x0010`).
    #[inline]
    pub const fn is_portamento(&self) -> bool {
        (self.midi_channel & 0x10) != 0 || (self.flags & 0x0010) != 0
    }

    /// Returns `true` if this note is muted (`midi_channel` bit `0x20` or `flags` bit `0x0020`).
    #[inline]
    pub const fn is_muted(&self) -> bool {
        (self.midi_channel & 0x20) != 0 || (self.flags & 0x0020) != 0
    }

    /// Note color group (`0..=15`) from the low nibble of byte 19.
    #[inline]
    pub const fn color_group(&self) -> u8 {
        self.midi_channel & 0x0F
    }

    /// Normalized velocity in `0.0..=1.0`.
    #[inline]
    pub fn velocity_normalized(&self) -> f32 {
        f32::from(self.velocity.min(127)) / 127.0
    }

    /// Normalized pan in `-1.0..=1.0` (`64` = `0.0`).
    #[inline]
    pub fn pan_normalized(&self) -> f32 {
        (f32::from(self.pan) - 64.0) / 64.0
    }

    /// Constructs a Piano Roll note with canonical FL Studio defaults (`velocity = 100`, `pan = 64`).
    pub const fn new(channel_index: u16, key: i32, position: u32, duration: u32) -> Self {
        Self {
            position,
            flags: 0x4000,
            channel_index,
            duration,
            key,
            fine_pitch: 120,
            release: 64,
            midi_channel: 0,
            pan: 64,
            velocity: 100,
            mod_x: 128,
            mod_y: 128,
        }
    }

    /// Enables or clears the FL Studio slide note flag (`0x0008`).
    pub fn set_slide(&mut self, slide: bool) {
        if slide {
            self.flags |= 0x0008;
        } else {
            self.flags &= !0x0008;
        }
    }

    /// Enables or clears the portamento note flag (`midi_channel` bit `0x10`).
    pub fn set_portamento(&mut self, portamento: bool) {
        if portamento {
            self.midi_channel |= 0x10;
        } else {
            self.midi_channel &= !0x10;
            self.flags &= !0x0010;
        }
    }

    /// Enables or clears the muted note flag (`midi_channel` bit `0x20`).
    pub fn set_muted(&mut self, muted: bool) {
        if muted {
            self.midi_channel |= 0x20;
        } else {
            self.midi_channel &= !0x20;
            self.flags &= !0x0020;
        }
    }
}

/// Encodes `Note` records into 24-byte `eid 224` (`PatternNotes`) binary format.
pub fn encode_pattern_notes(notes: &[Note]) -> Vec<u8> {
    let mut out = Vec::with_capacity(notes.len() * NOTE_RECORD_BYTES);
    for n in notes {
        out.extend_from_slice(&n.position.to_le_bytes());
        out.extend_from_slice(&n.flags.to_le_bytes());
        out.extend_from_slice(&n.channel_index.to_le_bytes());
        out.extend_from_slice(&n.duration.to_le_bytes());
        out.extend_from_slice(&n.key.to_le_bytes());
        out.extend_from_slice(&n.fine_pitch.to_le_bytes());
        out.push(n.release);
        out.push(n.midi_channel);
        out.push(n.pan);
        out.push(n.velocity);
        out.push(n.mod_x);
        out.push(n.mod_y);
    }
    out
}

/// Decodes up to `max_records` 24-byte `Note` records from an event `224` payload.
pub fn parse_pattern_notes(bytes: &[u8], max_records: usize) -> (Vec<Note>, usize, bool) {
    let total_records = bytes.len() / NOTE_RECORD_BYTES;
    let remainder = bytes.len() % NOTE_RECORD_BYTES;
    let truncated = total_records > max_records;
    let count = total_records.min(max_records);

    let mut notes = Vec::with_capacity(count);
    let mut reader = BinaryReader::new(&bytes[..count * NOTE_RECORD_BYTES]);

    while !reader.is_eof() {
        let Ok(position) = reader.read_u32_le("note position") else {
            break;
        };
        let Ok(flags) = reader.read_u16_le("note flags") else {
            break;
        };
        let Ok(channel_index) = reader.read_u16_le("note channel") else {
            break;
        };
        let Ok(duration) = reader.read_u32_le("note duration") else {
            break;
        };
        let Ok(key) = reader.read_i32_le("note key") else {
            break;
        };
        let Ok(fine_pitch) = reader.read_u16_le("note fine_pitch") else {
            break;
        };
        let Ok(release) = reader.read_u8("note release") else {
            break;
        };
        let Ok(midi_channel) = reader.read_u8("note midi_channel") else {
            break;
        };
        let Ok(pan) = reader.read_u8("note pan") else {
            break;
        };
        let Ok(velocity) = reader.read_u8("note velocity") else {
            break;
        };
        let Ok(mod_x) = reader.read_u8("note mod_x") else {
            break;
        };
        let Ok(mod_y) = reader.read_u8("note mod_y") else {
            break;
        };

        notes.push(Note {
            position,
            flags,
            channel_index,
            duration,
            key,
            fine_pitch,
            release,
            midi_channel,
            pan,
            velocity,
            mod_x,
            mod_y,
        });
    }

    (notes, remainder, truncated)
}

/// A 12-byte pattern controller/automation event record inside event `223`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PatternControllerEvent {
    /// Tick position inside the pattern.
    pub position: u32,
    /// Target parameter/controller identifier (high/low packed word+flags).
    pub target_id: u32,
    /// Raw controller value (32-bit integer or float bits depending on target).
    pub raw_value: i32,
}

/// Decodes 12-byte controller events from an event `223` (`PatternControllers`) payload.
pub fn parse_pattern_controllers(
    bytes: &[u8],
    max_records: usize,
) -> (Vec<PatternControllerEvent>, usize, bool) {
    const REC: usize = 12;
    let total = bytes.len() / REC;
    let remainder = bytes.len() % REC;
    let truncated = total > max_records;
    let count = total.min(max_records);

    let mut out = Vec::with_capacity(count);
    let mut reader = BinaryReader::new(&bytes[..count * REC]);
    while !reader.is_eof() {
        let Ok(position) = reader.read_u32_le("controller position") else {
            break;
        };
        let Ok(target_id) = reader.read_u32_le("controller target") else {
            break;
        };
        let Ok(raw_value) = reader.read_i32_le("controller value") else {
            break;
        };
        out.push(PatternControllerEvent {
            position,
            target_id,
            raw_value,
        });
    }

    (out, remainder, truncated)
}

/// A Pattern containing Piano Roll notes, loop metadata, markers, and controller automation.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Pattern {
    /// Pattern index from event `65` (`NewPattern`), typically 1-based (`1..=N`).
    pub index: u16,
    /// Pattern display name (`eid 193`), if set.
    pub name: String,
    /// Pattern color (`eid 150`), if set.
    pub color: Option<RgbColor>,
    /// Explicit pattern length in ticks (`eid 164`), if fixed (`None` = auto).
    pub length: Option<u32>,
    /// Per-channel loop lengths `(channel_index, step_count)` (`eid 160` + `eid 161`).
    pub channel_loops: Vec<(u16, u32)>,
    /// Pattern loop mode flag (`eid 26` / `eid 162`).
    pub loop_mode: Option<u32>,
    /// Pattern-scoped time/key markers.
    pub markers: Vec<TimeMarker>,
    /// Piano Roll notes decoded from `eid 224`.
    pub notes: Vec<Note>,
    /// Pattern controller automation events decoded from `eid 223`.
    pub controllers: Vec<PatternControllerEvent>,
    /// Raw controller bytes (`eid 223`) preserved if present.
    pub raw_controllers: Option<Arc<[u8]>>,
}

impl Pattern {
    /// Creates an empty pattern for the given 1-based FL Studio pattern index.
    pub fn new(index: u16) -> Self {
        Self {
            index,
            name: String::new(),
            color: None,
            length: None,
            channel_loops: Vec::new(),
            loop_mode: None,
            markers: Vec::new(),
            notes: Vec::new(),
            controllers: Vec::new(),
            raw_controllers: None,
        }
    }
}

/// Encodes `PatternControllerEvent` records into 12-byte `eid 223` (`PatternControllers`) payload.
pub fn encode_pattern_controllers(controllers: &[PatternControllerEvent]) -> Vec<u8> {
    let mut out = Vec::with_capacity(controllers.len() * 12);
    for c in controllers {
        out.extend_from_slice(&c.position.to_le_bytes());
        out.extend_from_slice(&c.target_id.to_le_bytes());
        out.extend_from_slice(&c.raw_value.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_24_byte_note_record() {
        let mut raw = Vec::new();
        raw.extend_from_slice(&96u32.to_le_bytes());
        raw.extend_from_slice(&0x4008u16.to_le_bytes());
        raw.extend_from_slice(&2u16.to_le_bytes());
        raw.extend_from_slice(&48u32.to_le_bytes());
        raw.extend_from_slice(&60i32.to_le_bytes());
        raw.extend_from_slice(&120u16.to_le_bytes());
        raw.push(64);
        raw.push(1);
        raw.push(64);
        raw.push(100);
        raw.push(128);
        raw.push(128);

        let (notes, rem, trunc) = parse_pattern_notes(&raw, 100);
        assert_eq!(rem, 0);
        assert!(!trunc);
        assert_eq!(notes.len(), 1);
        let n = notes[0];
        assert_eq!(n.position, 96);
        assert_eq!(n.channel_index, 2);
        assert_eq!(n.key, 60);
        assert_eq!(n.velocity, 100);
        assert!(n.is_slide());
    }
}
