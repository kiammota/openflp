//! Structured error types for `openflp`.

use std::fmt;
use std::io;

/// Result alias for `openflp` operations.
pub type Result<T> = std::result::Result<T, OpenFlpError>;

/// Errors produced while reading or parsing an FL Studio (`.flp`) file.
#[derive(Debug)]
pub enum OpenFlpError {
    /// Underlying I/O failure when opening or reading a file.
    Io(io::Error),
    /// Input exceeded a configured safety limit (`ParseLimits`).
    LimitExceeded {
        /// Human-readable description of which limit was exceeded.
        limit: &'static str,
        /// Observed size or count.
        actual: usize,
        /// Maximum permitted size or count.
        max: usize,
        /// Byte offset in the stream where the limit was triggered.
        offset: usize,
    },
    /// Invalid or missing chunk magic bytes (`FLhd` or `FLdt`).
    InvalidMagic {
        /// Expected 4-byte ASCII magic.
        expected: &'static [u8; 4],
        /// Actual bytes found.
        actual: [u8; 4],
        /// Byte offset of the chunk header.
        offset: usize,
    },
    /// Header chunk (`FLhd`) has an unexpected size or malformed fields.
    InvalidHeader {
        /// Context description.
        reason: &'static str,
        /// Byte offset of the header field.
        offset: usize,
    },
    /// Unexpected end of input before completing a chunk or event.
    UnexpectedEof {
        /// Context description of what was being read.
        context: &'static str,
        /// Byte offset where the read started.
        offset: usize,
        /// Number of bytes needed.
        needed: usize,
        /// Number of bytes remaining.
        available: usize,
    },
    /// Variable-length integer (LEB128) encoding was malformed or overflowed `usize`.
    InvalidVarint {
        /// Byte offset where the varint started.
        offset: usize,
    },
    /// Chunk declared length extends past the available buffer.
    TruncatedChunk {
        /// Four-character chunk tag.
        tag: [u8; 4],
        /// Byte offset where chunk payload starts.
        offset: usize,
        /// Declared payload size in bytes.
        declared: usize,
        /// Remaining bytes in the input buffer.
        available: usize,
    },
    /// Event stream overran or failed to align with the `FLdt` chunk boundary.
    StreamMisaligned {
        /// Event ID whose payload crossed the boundary.
        event_id: u8,
        /// Byte offset where the event started.
        offset: usize,
        /// Context message.
        context: &'static str,
    },
    /// Serialization exceeded a configured write limit or 32-bit chunk bound.
    WriteLimitExceeded {
        /// Name of the exceeded write limit.
        limit: &'static str,
        /// Attempted size or count.
        actual: usize,
        /// Maximum permitted value.
        max: usize,
    },
    /// Caller supplied an out-of-range or invalid value when editing/creating a project.
    InvalidWriteValue {
        /// Field or model entity name.
        field: &'static str,
        /// Detailed validation reason.
        reason: String,
    },
    /// Requested mutation or creation cannot be represented safely in the target format version.
    UnsupportedWrite {
        /// Feature or field that cannot be serialized safely.
        feature: &'static str,
        /// Explanation of why serialization was refused.
        reason: String,
    },
}

impl fmt::Display for OpenFlpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::LimitExceeded {
                limit,
                actual,
                max,
                offset,
            } => write!(
                f,
                "safety limit '{limit}' exceeded at offset {offset:#x}: {actual} > {max}"
            ),
            Self::InvalidMagic {
                expected,
                actual,
                offset,
            } => write!(
                f,
                "invalid chunk magic at offset {offset:#x}: expected {:?}, got {:?}",
                String::from_utf8_lossy(*expected),
                String::from_utf8_lossy(actual)
            ),
            Self::InvalidHeader { reason, offset } => {
                write!(f, "invalid FLhd header at offset {offset:#x}: {reason}")
            }
            Self::UnexpectedEof {
                context,
                offset,
                needed,
                available,
            } => write!(
                f,
                "unexpected EOF reading {context} at offset {offset:#x}: needed {needed} bytes, only {available} available"
            ),
            Self::InvalidVarint { offset } => {
                write!(f, "invalid or overflowing varint at offset {offset:#x}")
            }
            Self::TruncatedChunk {
                tag,
                offset,
                declared,
                available,
            } => write!(
                f,
                "truncated '{}' chunk at offset {offset:#x}: declared {declared} bytes, only {available} available",
                String::from_utf8_lossy(tag)
            ),
            Self::StreamMisaligned {
                event_id,
                offset,
                context,
            } => write!(
                f,
                "event stream misaligned at offset {offset:#x} (event {event_id:#04x}): {context}"
            ),
            Self::WriteLimitExceeded { limit, actual, max } => write!(
                f,
                "write safety limit '{limit}' exceeded: {actual} > {max}"
            ),
            Self::InvalidWriteValue { field, reason } => {
                write!(f, "invalid value for '{field}': {reason}")
            }
            Self::UnsupportedWrite { feature, reason } => {
                write!(f, "unsupported write for '{feature}': {reason}")
            }
        }
    }
}

impl std::error::Error for OpenFlpError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for OpenFlpError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}
