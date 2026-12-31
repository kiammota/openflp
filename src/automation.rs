//! Automation clips, envelope curve points, remote controller links, and init controls.

use std::sync::Arc;

use crate::reader::BinaryReader;

/// Byte length of each automation point inside event `234` (`AutomationData`).
pub const AUTOMATION_POINT_BYTES: usize = 24;
/// Minimum header size preceding automation points inside event `234`.
pub const AUTOMATION_HEADER_BYTES: usize = 37;

/// Curve interpolation mode stored per automation point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum AutomationCurveMode {
    /// `0` — Single curve (exponential/logarithmic via tension).
    SingleCurve,
    /// `1` — Double curve.
    DoubleCurve,
    /// `2` — Hold (step function).
    Hold,
    /// `3` — Stairs.
    Stairs,
    /// `4` — Smooth stairs.
    SmoothStairs,
    /// `5` — Pulse.
    Pulse,
    /// `6` — Wave.
    Wave,
    /// `7` — Half sine.
    HalfSine,
    /// `8` — Smooth.
    Smooth,
    /// Uncataloged raw curve mode value.
    Unknown(u32),
}

impl AutomationCurveMode {
    /// Maps raw 32-bit mode field to `AutomationCurveMode`.
    pub const fn from_u32(val: u32) -> Self {
        match val {
            0 => Self::SingleCurve,
            1 => Self::DoubleCurve,
            2 => Self::Hold,
            3 => Self::Stairs,
            4 => Self::SmoothStairs,
            5 => Self::Pulse,
            6 => Self::Wave,
            7 => Self::HalfSine,
            8 => Self::Smooth,
            other => Self::Unknown(other),
        }
    }
}

/// A single envelope breakpoint inside an Automation Clip (`eid 234`).
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AutomationPoint {
    /// Delta or relative time offset along the automation timeline (in beats/units stored as `f64`).
    pub position_delta: f64,
    /// Normalized automation value (`0.0..=1.0`).
    pub value: f64,
    /// Curve tension (`-1.0..=1.0`, `0.0` = linear).
    pub tension: f32,
    /// Curve interpolation mode.
    pub mode: AutomationCurveMode,
}

/// Parsed Automation Clip envelope belonging to an `AutomationClip` channel (`eid 234`).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AutomationClip {
    /// Owning Channel Rack index (`ChannelType::AutomationClip`).
    pub channel_index: u16,
    /// Channel display name, if set.
    pub name: String,
    /// Declared point count from the header (if valid).
    pub declared_points: Option<u32>,
    /// Decoded automation points.
    pub points: Vec<AutomationPoint>,
    /// Full raw `eid 234` payload preserved verbatim.
    pub raw_data: Arc<[u8]>,
}

/// Parses an `eid 234` (`AutomationData`) payload into header metadata and 24-byte `AutomationPoint`s.
///
/// Returns `(declared_points, points, remainder_bytes)`.
pub fn parse_automation_data(
    bytes: &[u8],
    max_records: usize,
) -> (Option<u32>, Vec<AutomationPoint>, usize) {
    if bytes.len() < AUTOMATION_HEADER_BYTES {
        return (None, Vec::new(), bytes.len());
    }

    let declared_points = Some(u32::from_le_bytes([
        bytes[13], bytes[14], bytes[15], bytes[16],
    ]));

    let body = &bytes[AUTOMATION_HEADER_BYTES..];
    let total = body.len() / AUTOMATION_POINT_BYTES;
    let remainder = body.len() % AUTOMATION_POINT_BYTES;
    let count = total.min(max_records);

    let mut points = Vec::with_capacity(count);
    let mut reader = BinaryReader::new(&body[..count * AUTOMATION_POINT_BYTES]);
    while !reader.is_eof() {
        let Ok(position_delta) = reader.read_f64_le("automation point position") else {
            break;
        };
        let Ok(value) = reader.read_f64_le("automation point value") else {
            break;
        };
        let Ok(tension) = reader.read_f32_le("automation point tension") else {
            break;
        };
        let Ok(mode_raw) = reader.read_u32_le("automation point mode") else {
            break;
        };
        points.push(AutomationPoint {
            position_delta,
            value,
            tension,
            mode: AutomationCurveMode::from_u32(mode_raw),
        });
    }

    (declared_points, points, remainder)
}

/// A remote controller / automation link record from event `226` (`RemoteControllerLink`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RemoteControllerLink {
    /// Raw 20-byte (or variant) link payload preserved verbatim.
    pub raw: Arc<[u8]>,
    /// Source controller / automation channel reference (first `u32`).
    pub source_id: Option<u32>,
    /// Target parameter ID (`bytes[8..12]`).
    pub parameter_id: Option<u32>,
    /// Target destination flags (`bytes[12..16]`).
    pub destination: Option<u32>,
}

impl RemoteControllerLink {
    /// Parses a `RemoteControllerLink` (`eid 226`) payload.
    pub fn from_arc(raw: Arc<[u8]>) -> Self {
        let source_id =
            (raw.len() >= 4).then(|| u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]));
        let parameter_id =
            (raw.len() >= 12).then(|| u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]));
        let destination =
            (raw.len() >= 16).then(|| u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]));
        Self {
            raw,
            source_id,
            parameter_id,
            destination,
        }
    }
}

/// A 12-byte entry from event `225` (`InitControlValues`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct InitControlEntry {
    /// Target parameter / control identifier.
    pub control_id: u32,
    /// Raw initial value.
    pub raw_value: i32,
    /// Auxiliary flags / channel / insert selector.
    pub target: u32,
}

/// Parses 12-byte entries from `eid 225` (`InitControlValues`).
pub fn parse_init_controls(bytes: &[u8], max_records: usize) -> (Vec<InitControlEntry>, usize) {
    const REC: usize = 12;
    let total = bytes.len() / REC;
    let remainder = bytes.len() % REC;
    let count = total.min(max_records);
    let mut out = Vec::with_capacity(count);
    let mut reader = BinaryReader::new(&bytes[..count * REC]);
    while !reader.is_eof() {
        let Ok(control_id) = reader.read_u32_le("init control id") else {
            break;
        };
        let Ok(raw_value) = reader.read_i32_le("init control value") else {
            break;
        };
        let Ok(target) = reader.read_u32_le("init control target") else {
            break;
        };
        out.push(InitControlEntry {
            control_id,
            raw_value,
            target,
        });
    }
    (out, remainder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_automation_points() {
        let mut buf = vec![0u8; AUTOMATION_HEADER_BYTES];
        buf[13..17].copy_from_slice(&2u32.to_le_bytes());
        // point 0
        buf.extend_from_slice(&0.0f64.to_le_bytes());
        buf.extend_from_slice(&0.25f64.to_le_bytes());
        buf.extend_from_slice(&0.0f32.to_le_bytes());
        buf.extend_from_slice(&2u32.to_le_bytes()); // Hold
                                                    // point 1
        buf.extend_from_slice(&4.0f64.to_le_bytes());
        buf.extend_from_slice(&0.75f64.to_le_bytes());
        buf.extend_from_slice(&0.5f32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes()); // SingleCurve

        let (decl, pts, rem) = parse_automation_data(&buf, 100);
        assert_eq!(decl, Some(2));
        assert_eq!(rem, 0);
        assert_eq!(pts.len(), 2);
        assert_eq!(pts[0].mode, AutomationCurveMode::Hold);
        assert!((pts[1].value - 0.75).abs() < 1e-9);
    }
}
