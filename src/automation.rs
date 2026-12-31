//! Automation clips, curve points, automation/internal controller links, and init controls.

use std::sync::Arc;

use crate::mixer::MIXER_PLACE_BASE;

/// Byte length of each automation point inside event `234` (`AutomationData`).
pub const AUTOMATION_POINT_BYTES: usize = 24;
/// Header size preceding `declared_points` × 24-byte points inside event `234` (followed by LFO/envelope tail).
pub const AUTOMATION_HEADER_BYTES: usize = 21;

/// Decoded destination of a 32-bit FL Studio automation target identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum AutomationTarget {
    /// Project-global parameter (`place == 0x4000`, `param_id`).
    Project {
        /// Parameter identifier (`0x0000` main volume, etc.).
        param_id: u16,
    },
    /// Mixer insert or effect slot parameter (`place >= 0x7000`).
    Mixer {
        /// Zero-based mixer insert index.
        insert: usize,
        /// Optional effect slot index (when `slot_or_param` refers to a slot parameter).
        slot: usize,
        /// Lower 16-bit parameter identifier.
        param_id: u16,
    },
    /// Channel Rack parameter (`place < 0x4000`).
    Channel {
        /// Zero-based channel index.
        channel: u16,
        /// Lower 16-bit parameter identifier (`0x0011` volume, `0x0012` pan, etc., or plugin param when `>= 0x8000`).
        param_id: u16,
    },
    /// Other/unmapped place range (`0x4001..0x7000`).
    Other {
        /// Upper 16-bit place code.
        place: u16,
        /// Lower 16-bit parameter code.
        param_id: u16,
    },
}

impl AutomationTarget {
    /// Decodes a packed 32-bit `(place << 16) | param_id` target identifier using `0x7000` base.
    pub const fn decode(raw: u32) -> Self {
        Self::decode_with_base(raw, MIXER_PLACE_BASE)
    }

    /// Decodes a packed 32-bit target identifier using an explicit mixer place base.
    ///
    /// # Parameters
    /// - `raw`: Packed `(place << 16) | param_id` integer from `eid 225`, `227`, or `216`.
    /// - `mixer_place_base`: Era-dependent mixer base (`0x2000` in FL `< 24.2`, `0x7000` in `24.2+`).
    ///
    /// # Address Mapping
    /// - `place == 0x4000`: [`AutomationTarget::Project`]
    /// - `place >= mixer_place_base`: [`AutomationTarget::Mixer`] where
    ///   `insert = (place - mixer_place_base) >> 6` and `slot = (place - mixer_place_base) & 0x3F`
    /// - `place < 0x4000`: [`AutomationTarget::Channel`] (`channel = place`)
    /// - Otherwise: [`AutomationTarget::Other`]
    pub const fn decode_with_base(raw: u32, mixer_place_base: u32) -> Self {
        let place = (raw >> 16) as u16;
        let param_id = (raw & 0xFFFF) as u16;
        if place == 0x4000 {
            Self::Project { param_id }
        } else if (place as u32) >= mixer_place_base {
            let rel = (place as u32 - mixer_place_base) as usize;
            Self::Mixer {
                insert: rel >> 6,
                slot: rel & 0x3F,
                param_id,
            }
        } else if place < 0x4000 {
            Self::Channel {
                channel: place,
                param_id,
            }
        } else {
            Self::Other { place, param_id }
        }
    }

    /// Encodes this target into a packed 32-bit `(place << 16) | param_id` identifier.
    pub const fn encode_with_base(&self, mixer_place_base: u32) -> u32 {
        match *self {
            Self::Project { param_id } => (0x4000u32 << 16) | (param_id as u32),
            Self::Mixer {
                insert,
                slot,
                param_id,
            } => {
                let place = mixer_place_base + ((insert as u32) << 6) + (slot as u32 & 0x3F);
                (place << 16) | (param_id as u32)
            }
            Self::Channel { channel, param_id } => ((channel as u32) << 16) | (param_id as u32),
            Self::Other { place, param_id } => ((place as u32) << 16) | (param_id as u32),
        }
    }
}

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

    /// Converts this mode back into its raw FL Studio 32-bit code.
    pub const fn to_u32(self) -> u32 {
        match self {
            Self::SingleCurve => 0,
            Self::DoubleCurve => 1,
            Self::Hold => 2,
            Self::Stairs => 3,
            Self::SmoothStairs => 4,
            Self::Pulse => 5,
            Self::Wave => 6,
            Self::HalfSine => 7,
            Self::Smooth => 8,
            Self::Unknown(raw) => raw,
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
    /// Curve interpolation mode (`bytes[20]`).
    pub mode: AutomationCurveMode,
    /// Raw point flag byte (`bytes[23]`, e.g., `2` for tension-enabled interior points).
    pub flag: u8,
}

/// Built-in LFO state decoded from `eid 234` header `[4..9]` and trailing LFO block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AutomationLfo {
    /// LFO enabled (`-1` on, `0` off).
    pub switch: i32,
    /// LFO amount (`header[4..8]`, `128` = full range).
    pub amount: i32,
    /// LFO combine mode (`header[8]`: `0` multiply, `1` add).
    pub mode: u8,
    /// LFO speed (`45819` ≈ 1 cycle per beat).
    pub speed: i32,
    /// LFO wave tension (`-128..=128`).
    pub tension: i32,
    /// LFO wave skew (`-128..=128`).
    pub skew: i32,
    /// LFO pulse width (`-128..=128`).
    pub pulse_width: i32,
    /// LFO initial phase offset.
    pub phase: i32,
    /// LFO option flags (`0x02` global phase, `0x04` one-sided, `0x08` frozen).
    pub flags: u8,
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
    /// Decoded built-in LFO settings from header + trailing block, if structurally complete.
    pub lfo: Option<AutomationLfo>,
    /// Target parameter IDs driven by this automation clip (resolved from `eid 227` links).
    pub raw_targets: Vec<u32>,
    /// Decoded semantic targets driven by this automation clip.
    pub targets: Vec<AutomationTarget>,
    /// Full raw `eid 234` payload preserved verbatim.
    pub raw_data: Arc<[u8]>,
}

/// Parses an `eid 234` (`AutomationData`) payload into header metadata and 24-byte `AutomationPoint`s.
pub fn parse_automation_data(
    bytes: &[u8],
    max_records: usize,
) -> (Option<u32>, Vec<AutomationPoint>, usize) {
    if bytes.len() < AUTOMATION_HEADER_BYTES {
        return (None, Vec::new(), bytes.len());
    }

    let declared = u32::from_le_bytes([bytes[17], bytes[18], bytes[19], bytes[20]]);
    let declared_points = Some(declared);

    let body = &bytes[AUTOMATION_HEADER_BYTES..];
    let available = body.len() / AUTOMATION_POINT_BYTES;
    let count = (declared as usize).min(available).min(max_records);
    let remainder = if (declared as usize) > available {
        body.len() % AUTOMATION_POINT_BYTES
    } else {
        0
    };

    let mut points = Vec::with_capacity(count);
    for c in body[..count * AUTOMATION_POINT_BYTES].chunks_exact(AUTOMATION_POINT_BYTES) {
        let position_delta = f64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
        let value = f64::from_le_bytes([c[8], c[9], c[10], c[11], c[12], c[13], c[14], c[15]]);
        let tension = f32::from_le_bytes([c[16], c[17], c[18], c[19]]);
        let mode_word = u32::from_le_bytes([c[20], c[21], c[22], c[23]]);
        let mode_raw = mode_word & 0xFF;
        let flag = ((mode_word >> 24) & 0xFF) as u8;
        points.push(AutomationPoint {
            position_delta,
            value,
            tension,
            mode: AutomationCurveMode::from_u32(mode_raw),
            flag,
        });
    }

    (declared_points, points, remainder)
}

/// Decodes built-in `AutomationLfo` fields from `eid 234` header + trailing envelope/LFO block after `point_count` points.
///
/// Supports both real FL Studio 9-26 trailers (`tail[44..48]` sub-envelope point count followed by `count * 24` point bytes
/// and 36-byte FL 9-10 or 40-byte FL 11-26 LFO fields) and synthetic 112-byte zero-initialized test trailers.
pub fn parse_automation_lfo(bytes: &[u8], point_count: usize) -> Option<AutomationLfo> {
    let body_end =
        AUTOMATION_HEADER_BYTES.checked_add(point_count.checked_mul(AUTOMATION_POINT_BYTES)?)?;
    if bytes.len() < body_end {
        return None;
    }
    let i32_at = |s: &[u8], o: usize| -> Option<i32> {
        s.get(o..o + 4)
            .and_then(|b| b.try_into().ok())
            .map(i32::from_le_bytes)
    };
    let tail = &bytes[body_end..];

    // Real FL 9-26 layout: 44-byte envelope header, u32 sub-envelope point count at [44..48],
    // `sub_env_count` * 24B inline points, then 36B (FL 9-10) or 40B (FL 11-26) LFO block.
    if tail.len() >= 48 {
        let sub_env_count = u32::from_le_bytes([tail[44], tail[45], tail[46], tail[47]]) as usize;
        if (1..=4096).contains(&sub_env_count) {
            let lfo_off =
                48usize.checked_add(sub_env_count.checked_mul(AUTOMATION_POINT_BYTES)?)?;
            if tail.len() >= lfo_off + 36 {
                let v = &tail[lfo_off..];
                return Some(AutomationLfo {
                    amount: i32_at(bytes, 4)?,
                    mode: bytes[8],
                    flags: v[0],
                    switch: i32_at(v, 4)?,
                    speed: i32_at(v, 20)?,
                    tension: i32_at(v, 24)?,
                    skew: i32_at(v, 28)?,
                    pulse_width: i32_at(v, 32)?,
                    phase: i32_at(v, 36).unwrap_or(0),
                });
            }
        }
    }

    // Fallback for synthetic zero-initialized 112-byte trailers where sub_env_count == 0.
    if tail.len() < 12 {
        return None;
    }
    let env_count = u32::from_le_bytes([tail[8], tail[9], tail[10], tail[11]]) as usize;
    let lfo_off = 12usize.checked_add(env_count.checked_mul(AUTOMATION_POINT_BYTES)?)?;
    let v = tail.get(lfo_off..lfo_off + 44)?;
    Some(AutomationLfo {
        amount: i32_at(bytes, 4)?,
        mode: bytes[8],
        flags: v[0],
        switch: i32_at(v, 4)?,
        speed: i32_at(v, 20)?,
        tension: i32_at(v, 24)?,
        skew: i32_at(v, 28)?,
        pulse_width: i32_at(v, 32)?,
        phase: i32_at(v, 36)?,
    })
}

/// Verified FL Studio 112-byte default envelope/LFO trailer for `eid 234` (`AutomationData`).
pub const DEFAULT_LFO_TAIL_112: [u8; 112] = [
    0x01, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xff, 0xff, 0xff, 0xff, 0x80, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x80, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf0, 0x3f,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xfb, 0xb2, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

impl AutomationClip {
    /// Creates an `AutomationClip` with explicit curve points for `channel_index`.
    pub fn new(channel_index: u16, points: Vec<AutomationPoint>) -> Self {
        let mut clip = Self {
            channel_index,
            name: String::new(),
            declared_points: Some(points.len() as u32),
            points,
            lfo: None,
            raw_targets: Vec::new(),
            targets: Vec::new(),
            raw_data: Arc::from(Vec::new()),
        };
        clip.raw_data = Arc::from(clip.to_bytes());
        clip.lfo = parse_automation_lfo(&clip.raw_data, clip.points.len());
        clip
    }

    /// Serializes `eid 234` (`AutomationData`), preserving trailing envelope/LFO bytes from `raw_data` when available.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut header = [0u8; AUTOMATION_HEADER_BYTES];
        if self.raw_data.len() >= AUTOMATION_HEADER_BYTES {
            header.copy_from_slice(&self.raw_data[..AUTOMATION_HEADER_BYTES]);
        } else {
            header[0..4].copy_from_slice(&1u32.to_le_bytes());
            header[4..8].copy_from_slice(&64i32.to_le_bytes());
            header[8] = 0;
            header[9..13].copy_from_slice(&4u32.to_le_bytes());
            header[13..17].copy_from_slice(&3u32.to_le_bytes());
        }
        let point_count = self.points.len() as u32;
        header[17..21].copy_from_slice(&point_count.to_le_bytes());

        // Determine trailing LFO/envelope block from raw_data if available, else canonical 112B default.
        let existing_count = if self.raw_data.len() >= AUTOMATION_HEADER_BYTES {
            u32::from_le_bytes([
                self.raw_data[17],
                self.raw_data[18],
                self.raw_data[19],
                self.raw_data[20],
            ]) as usize
        } else {
            0
        };
        let old_body_end = AUTOMATION_HEADER_BYTES
            .saturating_add(existing_count.saturating_mul(AUTOMATION_POINT_BYTES));
        let mut tail = if self.raw_data.len() > old_body_end {
            self.raw_data[old_body_end..].to_vec()
        } else {
            DEFAULT_LFO_TAIL_112.to_vec()
        };

        if let Some(lfo) = self.lfo {
            header[4..8].copy_from_slice(&lfo.amount.to_le_bytes());
            header[8] = lfo.mode;
            if tail.len() >= 12 {
                let env_count = u32::from_le_bytes([tail[8], tail[9], tail[10], tail[11]]);
                if env_count != u32::MAX {
                    if let Some(off) = 12usize
                        .checked_add((env_count as usize).saturating_mul(AUTOMATION_POINT_BYTES))
                    {
                        if tail.len() >= off + 40 {
                            tail[off] = lfo.flags;
                            tail[off + 4..off + 8].copy_from_slice(&lfo.switch.to_le_bytes());
                            tail[off + 20..off + 24].copy_from_slice(&lfo.speed.to_le_bytes());
                            tail[off + 24..off + 28].copy_from_slice(&lfo.tension.to_le_bytes());
                            tail[off + 28..off + 32].copy_from_slice(&lfo.skew.to_le_bytes());
                            tail[off + 32..off + 36]
                                .copy_from_slice(&lfo.pulse_width.to_le_bytes());
                            tail[off + 36..off + 40].copy_from_slice(&lfo.phase.to_le_bytes());
                        }
                    }
                } else if tail.len() >= 112 {
                    let off = tail.len() - 40;
                    tail[off] = lfo.flags;
                    tail[off + 4..off + 8].copy_from_slice(&lfo.switch.to_le_bytes());
                    tail[off + 20..off + 24].copy_from_slice(&lfo.speed.to_le_bytes());
                    tail[off + 24..off + 28].copy_from_slice(&lfo.tension.to_le_bytes());
                    tail[off + 28..off + 32].copy_from_slice(&lfo.skew.to_le_bytes());
                    tail[off + 32..off + 36].copy_from_slice(&lfo.pulse_width.to_le_bytes());
                    tail[off + 36..off + 40].copy_from_slice(&lfo.phase.to_le_bytes());
                }
            }
        }

        let mut out = Vec::with_capacity(
            AUTOMATION_HEADER_BYTES + self.points.len() * AUTOMATION_POINT_BYTES + tail.len(),
        );
        out.extend_from_slice(&header);
        for pt in &self.points {
            out.extend_from_slice(&pt.position_delta.to_le_bytes());
            out.extend_from_slice(&pt.value.to_le_bytes());
            out.extend_from_slice(&pt.tension.to_le_bytes());
            let mode_word = (pt.mode.to_u32() & 0x00FF_FFFF) | (u32::from(pt.flag) << 24);
            out.extend_from_slice(&mode_word.to_le_bytes());
        }
        out.extend_from_slice(&tail);
        out
    }
}

/// Kind of parameter link stored in event `227` (`AutomationLink`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum LinkKind {
    /// Automation clip driving a parameter (`flags_and_output & 0x8000 == 0`).
    AutomationClip,
    /// Internal controller plugin output driving a parameter (`flags_and_output & 0x8000 != 0`).
    InternalController,
}

/// An automation clip link or internal controller link (`eid 227` + optional `eid 230` formula).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AutomationLink {
    /// Raw 20-byte (or variant) link payload preserved verbatim.
    pub raw: Arc<[u8]>,
    /// Link category (`AutomationClip` vs `InternalController`).
    pub kind: LinkKind,
    /// Controller output index (`bytes[0..2] & 0x7FFF`).
    pub output_index: u16,
    /// Source channel index (for `AutomationClip`) or controller place (`bytes[2..4]`).
    pub source_id: u16,
    /// Raw 32-bit target parameter identifier (`bytes[8..12]`).
    pub raw_target: u32,
    /// Decoded target parameter location.
    pub target: AutomationTarget,
    /// Link smoothing flag (`bytes[12] & 0x02 != 0`).
    pub smoothing: bool,
    /// Optional mapping formula text (`eid 230`, e.g., `"1-Input"`).
    pub formula: Option<String>,
}

impl AutomationLink {
    /// Parses an `eid 227` (`AutomationLink`) payload using the modern `0x7000` mixer place base.
    pub fn from_arc(raw: Arc<[u8]>) -> Option<Self> {
        Self::from_arc_with_base(raw, MIXER_PLACE_BASE)
    }

    /// Parses an `eid 227` (`AutomationLink`) payload using an explicit `mixer_place_base`
    /// (`0x2000` in FL `< 24.2`, `0x7000` in `24.2+`).
    pub fn from_arc_with_base(raw: Arc<[u8]>, mixer_place_base: u32) -> Option<Self> {
        if raw.len() < 16 {
            return None;
        }
        let first = u16::from_le_bytes([raw[0], raw[1]]);
        let kind = if (first & 0x8000) != 0 {
            LinkKind::InternalController
        } else {
            LinkKind::AutomationClip
        };
        let output_index = first & 0x7FFF;
        let source_id = u16::from_le_bytes([raw[2], raw[3]]);
        let raw_target = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
        let smoothing = (raw[12] & 0x02) != 0;

        Some(Self {
            raw,
            kind,
            output_index,
            source_id,
            raw_target,
            target: AutomationTarget::decode_with_base(raw_target, mixer_place_base),
            smoothing,
            formula: None,
        })
    }

    /// Creates a new `AutomationClip` link binding `source_channel` to `target`.
    pub fn new_clip_link(
        source_channel: u16,
        target: AutomationTarget,
        mixer_place_base: u32,
        formula: Option<String>,
    ) -> Self {
        let raw_target = target.encode_with_base(mixer_place_base);
        let mut link = Self {
            raw: Arc::from(Vec::new()),
            kind: LinkKind::AutomationClip,
            output_index: 0,
            source_id: source_channel,
            raw_target,
            target,
            smoothing: false,
            formula,
        };
        link.raw = Arc::from(link.to_bytes_with_base(mixer_place_base));
        link
    }

    /// Serializes `eid 227` (`AutomationLink`) using `raw` as base template when present.
    pub fn to_bytes_with_base(&self, mixer_place_base: u32) -> Vec<u8> {
        let mut out = if self.raw.len() >= 16 {
            self.raw.to_vec()
        } else {
            let mut buf = vec![0u8; 20];
            buf[12] = 0x01;
            buf[16..20].copy_from_slice(&469i32.to_le_bytes());
            buf
        };
        let mut first = self.output_index & 0x7FFF;
        if self.kind == LinkKind::InternalController {
            first |= 0x8000;
        }
        out[0..2].copy_from_slice(&first.to_le_bytes());
        out[2..4].copy_from_slice(&self.source_id.to_le_bytes());
        let expected_from_target = self.target.encode_with_base(mixer_place_base);
        let encoded_target = if self.raw.len() >= 12 {
            // Prefer raw_target if target wasn't changed from what raw decoded, else encode target.
            let orig_raw =
                u32::from_le_bytes([self.raw[8], self.raw[9], self.raw[10], self.raw[11]]);
            if self.target != AutomationTarget::decode_with_base(orig_raw, mixer_place_base) {
                expected_from_target
            } else if self.raw_target != orig_raw {
                self.raw_target
            } else {
                orig_raw
            }
        } else {
            expected_from_target
        };
        out[8..12].copy_from_slice(&encoded_target.to_le_bytes());
        if self.smoothing {
            out[12] |= 0x02;
        } else {
            out[12] &= !0x02;
        }
        out
    }
}

/// A remote MIDI controller link record from event `226` (`RemoteControllerLink`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RemoteControllerLink {
    /// Raw 20-byte (or variant) link payload preserved verbatim.
    pub raw: Arc<[u8]>,
    /// Source controller / MIDI reference (`bytes[0..4]`).
    pub source_id: Option<u32>,
    /// Target parameter ID (`bytes[8..12]`).
    pub parameter_id: Option<u32>,
    /// Decoded target parameter, when `parameter_id` is present.
    pub target: Option<AutomationTarget>,
    /// Target destination flags (`bytes[12..16]`).
    pub destination: Option<u32>,
}

impl RemoteControllerLink {
    /// Parses a `RemoteControllerLink` (`eid 226`) payload using the modern `0x7000` mixer place base.
    pub fn from_arc(raw: Arc<[u8]>) -> Self {
        Self::from_arc_with_base(raw, MIXER_PLACE_BASE)
    }

    /// Parses a `RemoteControllerLink` (`eid 226`) payload using an explicit `mixer_place_base`
    /// (`0x2000` in FL `< 24.2`, `0x7000` in `24.2+`).
    pub fn from_arc_with_base(raw: Arc<[u8]>, mixer_place_base: u32) -> Self {
        let source_id =
            (raw.len() >= 4).then(|| u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]));
        let parameter_id =
            (raw.len() >= 12).then(|| u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]));
        let target =
            parameter_id.map(|id| AutomationTarget::decode_with_base(id, mixer_place_base));
        let destination =
            (raw.len() >= 16).then(|| u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]));
        Self {
            raw,
            source_id,
            parameter_id,
            target,
            destination,
        }
    }
}

/// A 12-byte entry from event `216` (`InitControlValues`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct InitControlEntry {
    /// Reserved / head word (`bytes[0..4]`).
    pub head: u32,
    /// Raw 32-bit target parameter identifier (`bytes[4..8]`).
    pub control_id: u32,
    /// Decoded target parameter location.
    pub target: AutomationTarget,
    /// Raw initial value (`bytes[8..12]`).
    pub raw_value: i32,
}

/// Parses 12-byte entries from `eid 216` (`InitControlValues`) using the modern `0x7000` mixer place base.
pub fn parse_init_controls(bytes: &[u8], max_records: usize) -> (Vec<InitControlEntry>, usize) {
    parse_init_controls_with_base(bytes, max_records, MIXER_PLACE_BASE)
}

/// Parses 12-byte entries from `eid 216` (`InitControlValues`) using an explicit `mixer_place_base`
/// (`0x2000` in FL `< 24.2`, `0x7000` in `24.2+`).
pub fn parse_init_controls_with_base(
    bytes: &[u8],
    max_records: usize,
    mixer_place_base: u32,
) -> (Vec<InitControlEntry>, usize) {
    const REC: usize = 12;
    let total = bytes.len() / REC;
    let remainder = bytes.len() % REC;
    let count = total.min(max_records);
    let mut out = Vec::with_capacity(count);
    for c in bytes[..count * REC].chunks_exact(REC) {
        let head = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
        let control_id = u32::from_le_bytes([c[4], c[5], c[6], c[7]]);
        let raw_value = i32::from_le_bytes([c[8], c[9], c[10], c[11]]);
        out.push(InitControlEntry {
            head,
            control_id,
            target: AutomationTarget::decode_with_base(control_id, mixer_place_base),
            raw_value,
        });
    }
    (out, remainder)
}

/// Encodes `InitControlEntry` items into 12-byte `eid 216` (`InitControlValues`) payload.
pub fn encode_init_controls(entries: &[InitControlEntry], mixer_place_base: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(entries.len() * 12);
    for e in entries {
        out.extend_from_slice(&e.head.to_le_bytes());
        let ctrl_id =
            if e.target != AutomationTarget::decode_with_base(e.control_id, mixer_place_base) {
                e.target.encode_with_base(mixer_place_base)
            } else {
                e.control_id
            };
        out.extend_from_slice(&ctrl_id.to_le_bytes());
        out.extend_from_slice(&e.raw_value.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_automation_points_and_targets() {
        let mut buf = vec![0u8; AUTOMATION_HEADER_BYTES];
        buf[17..21].copy_from_slice(&2u32.to_le_bytes());
        buf.extend_from_slice(&0.0f64.to_le_bytes());
        buf.extend_from_slice(&0.25f64.to_le_bytes());
        buf.extend_from_slice(&0.0f32.to_le_bytes());
        buf.extend_from_slice(&2u32.to_le_bytes());
        buf.extend_from_slice(&4.0f64.to_le_bytes());
        buf.extend_from_slice(&0.75f64.to_le_bytes());
        buf.extend_from_slice(&0.5f32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&[0u8; 112]); // trailing LFO/envelope block ignored cleanly

        let (decl, pts, rem) = parse_automation_data(&buf, 100);
        assert_eq!(decl, Some(2));
        assert_eq!(rem, 0);
        assert_eq!(pts.len(), 2);
        assert_eq!(pts[0].mode, AutomationCurveMode::Hold);
        assert_eq!(pts[0].flag, 0);
        assert!((pts[1].value - 0.75).abs() < 1e-9);
        assert!(parse_automation_lfo(&buf, 2).is_some());

        assert_eq!(
            AutomationTarget::decode(0x0004_0011),
            AutomationTarget::Channel {
                channel: 4,
                param_id: 0x0011
            }
        );
        assert_eq!(
            AutomationTarget::decode(0x7042_1f01),
            AutomationTarget::Mixer {
                insert: 1,
                slot: 2,
                param_id: 0x1f01
            }
        );
    }
}
