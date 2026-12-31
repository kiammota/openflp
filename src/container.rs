//! FLP file container (`FLhd` header chunk + `FLdt` data chunk) and safety limits.

use crate::error::{OpenFlpError, Result};
use crate::reader::BinaryReader;

/// Four-byte magic identifying the FLP header chunk.
pub const MAGIC_FLHD: &[u8; 4] = b"FLhd";
/// Four-byte magic identifying the FLP data chunk.
pub const MAGIC_FLDT: &[u8; 4] = b"FLdt";
/// Expected size of a standard `FLhd` chunk payload.
pub const STANDARD_HEADER_LEN: usize = 6;

/// Configurable resource limits to protect callers against corrupted or malicious inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ParseLimits {
    /// Maximum total input file/buffer size in bytes (default: 512 MiB).
    pub max_file_bytes: usize,
    /// Maximum declared `FLdt` payload length in bytes (default: 512 MiB).
    pub max_data_chunk_bytes: usize,
    /// Maximum length of a single variable-length event payload in bytes (default: 256 MiB).
    pub max_event_payload_bytes: usize,
    /// Maximum number of events in a single file (default: 2_000_000).
    pub max_events: usize,
    /// Maximum number of fixed records extracted from a single event (e.g., notes or playlist items).
    pub max_records_per_event: usize,
}

impl Default for ParseLimits {
    fn default() -> Self {
        Self {
            max_file_bytes: 512 * 1024 * 1024,
            max_data_chunk_bytes: 512 * 1024 * 1024,
            max_event_payload_bytes: 256 * 1024 * 1024,
            max_events: 2_000_000,
            max_records_per_event: 2_000_000,
        }
    }
}

/// Parsed `FLhd` header chunk.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FlHeader {
    /// Declared `FLhd` payload size in bytes (normally `6`).
    pub chunk_size: u32,
    /// Internal format field (typically `0` for `.flp`, `1` for score/other variants).
    pub format: i16,
    /// Number of channels declared in the header.
    pub channel_count: u16,
    /// Pulses per quarter note (PPQ / timebase, e.g., `96`, `192`, `384`, `960`).
    pub ppq: u16,
    /// Extra header bytes preserved when `chunk_size > STANDARD_HEADER_LEN`.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Vec::is_empty")
    )]
    pub extra_bytes: Vec<u8>,
}

/// Parsed container view over an `.flp` byte buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlpContainer<'a> {
    /// Parsed `FLhd` header fields.
    pub header: FlHeader,
    /// Absolute byte offset where `FLdt` payload begins.
    pub data_offset: usize,
    /// Borrowed slice containing all raw events inside `FLdt`.
    pub data_payload: &'a [u8],
    /// Any trailing bytes present after the declared end of `FLdt`.
    pub trailing_bytes: &'a [u8],
}

impl<'a> FlpContainer<'a> {
    /// Parses the top-level `FLhd` and `FLdt` chunk framing without copying the payload.
    ///
    /// # Parameters
    /// - `input`: Complete `.flp` byte slice.
    /// - `limits`: Safety bounds (`max_file_bytes`, `max_data_chunk_bytes`) checked before returning views.
    ///
    /// # Returns
    /// A borrowed [`FlpContainer`] containing the decoded [`FlHeader`], `data_payload`, and any
    /// trailing bytes after `FLdt`.
    ///
    /// # Errors
    /// Returns [`OpenFlpError::LimitExceeded`], [`OpenFlpError::InvalidMagic`],
    /// [`OpenFlpError::InvalidHeader`] (`chunk_size < 6` or `ppq == 0`), [`OpenFlpError::TruncatedChunk`],
    /// or [`OpenFlpError::UnexpectedEof`].
    pub fn parse(input: &'a [u8], limits: &ParseLimits) -> Result<Self> {
        if input.len() > limits.max_file_bytes {
            return Err(OpenFlpError::LimitExceeded {
                limit: "max_file_bytes",
                actual: input.len(),
                max: limits.max_file_bytes,
                offset: 0,
            });
        }

        let mut reader = BinaryReader::new(input);

        let hd_magic = reader.read_array::<4>("FLhd magic")?;
        if &hd_magic != MAGIC_FLHD {
            return Err(OpenFlpError::InvalidMagic {
                expected: MAGIC_FLHD,
                actual: hd_magic,
                offset: 0,
            });
        }

        let hd_size_offset = reader.offset();
        let hd_size = reader.read_u32_le("FLhd size")? as usize;
        if hd_size < STANDARD_HEADER_LEN {
            return Err(OpenFlpError::InvalidHeader {
                reason: "FLhd size smaller than 6 bytes",
                offset: hd_size_offset,
            });
        }

        let hd_payload_offset = reader.offset();
        let hd_payload = reader.read_bytes(hd_size, "FLhd payload").map_err(|err| {
            if let OpenFlpError::UnexpectedEof { available, .. } = err {
                OpenFlpError::TruncatedChunk {
                    tag: *MAGIC_FLHD,
                    offset: hd_payload_offset,
                    declared: hd_size,
                    available,
                }
            } else {
                err
            }
        })?;

        let mut hd_reader = BinaryReader::with_base_offset(hd_payload, hd_payload_offset);
        let format = hd_reader.read_i16_le("FLhd format")?;
        let channel_count = hd_reader.read_u16_le("FLhd channel_count")?;
        let ppq = hd_reader.read_u16_le("FLhd ppq")?;
        let extra_bytes = if hd_size > STANDARD_HEADER_LEN {
            hd_reader.rest().to_vec()
        } else {
            Vec::new()
        };

        if ppq == 0 {
            return Err(OpenFlpError::InvalidHeader {
                reason: "PPQ timebase cannot be zero",
                offset: hd_payload_offset + 4,
            });
        }

        let dt_magic_offset = reader.offset();
        let dt_magic = reader.read_array::<4>("FLdt magic")?;
        if &dt_magic != MAGIC_FLDT {
            return Err(OpenFlpError::InvalidMagic {
                expected: MAGIC_FLDT,
                actual: dt_magic,
                offset: dt_magic_offset,
            });
        }

        let dt_size_offset = reader.offset();
        let dt_size = reader.read_u32_le("FLdt size")? as usize;
        if dt_size > limits.max_data_chunk_bytes {
            return Err(OpenFlpError::LimitExceeded {
                limit: "max_data_chunk_bytes",
                actual: dt_size,
                max: limits.max_data_chunk_bytes,
                offset: dt_size_offset,
            });
        }

        let data_offset = reader.offset();
        let data_payload = reader.read_bytes(dt_size, "FLdt payload").map_err(|err| {
            if let OpenFlpError::UnexpectedEof { available, .. } = err {
                OpenFlpError::TruncatedChunk {
                    tag: *MAGIC_FLDT,
                    offset: data_offset,
                    declared: dt_size,
                    available,
                }
            } else {
                err
            }
        })?;

        let trailing_bytes = reader.rest();

        Ok(Self {
            header: FlHeader {
                chunk_size: hd_size as u32,
                format,
                channel_count,
                ppq,
                extra_bytes,
            },
            data_offset,
            data_payload,
            trailing_bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_flp_bytes(ppq: u16, fldt_payload: &[u8]) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"FLhd");
        buf.extend_from_slice(&6u32.to_le_bytes());
        buf.extend_from_slice(&0i16.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&ppq.to_le_bytes());
        buf.extend_from_slice(b"FLdt");
        buf.extend_from_slice(&(fldt_payload.len() as u32).to_le_bytes());
        buf.extend_from_slice(fldt_payload);
        buf
    }

    #[test]
    fn parses_valid_container() {
        let bytes = minimal_flp_bytes(96, &[199, 6, b'2', b'0', b'.', b'0', b'.', 0]);
        let c = FlpContainer::parse(&bytes, &ParseLimits::default()).unwrap();
        assert_eq!(c.header.ppq, 96);
        assert_eq!(c.header.channel_count, 1);
        assert_eq!(c.data_offset, 22);
        assert_eq!(c.data_payload.len(), 8);
        assert!(c.trailing_bytes.is_empty());
    }

    #[test]
    fn rejects_bad_magic_and_truncated_chunk() {
        let err = FlpContainer::parse(b"NOPE0000000000", &ParseLimits::default()).unwrap_err();
        assert!(matches!(err, OpenFlpError::InvalidMagic { offset: 0, .. }));

        let mut bytes = minimal_flp_bytes(96, &[1, 2, 3, 4]);
        bytes.pop();
        let err = FlpContainer::parse(&bytes, &ParseLimits::default()).unwrap_err();
        assert!(matches!(err, OpenFlpError::TruncatedChunk { .. }));
    }

    #[test]
    fn rejects_zero_ppq_and_limit_exceeded() {
        let bytes = minimal_flp_bytes(0, &[]);
        let err = FlpContainer::parse(&bytes, &ParseLimits::default()).unwrap_err();
        assert!(matches!(err, OpenFlpError::InvalidHeader { .. }));

        let valid = minimal_flp_bytes(96, &[0, 0]);
        let limits = ParseLimits {
            max_file_bytes: 10,
            ..ParseLimits::default()
        };
        let err = FlpContainer::parse(&valid, &limits).unwrap_err();
        assert!(matches!(err, OpenFlpError::LimitExceeded { .. }));
    }
}
