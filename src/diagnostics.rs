//! Compatibility diagnostics and non-fatal parsing warnings.

use std::fmt;

/// Severity of a diagnostic generated during FLP parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Severity {
    /// Informational observation (e.g., detected era, skipped unpopulated fields).
    Info,
    /// Non-fatal incompatibility, unrecognized event, or partial structural decoding.
    Warning,
}

/// Machine-readable diagnostic categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DiagnosticCode {
    /// Version event (`199`) was missing or could not be parsed.
    UnknownVersion,
    /// File was saved by an FL Studio version newer than the highest known profile.
    PostKnownVersion,
    /// File contained non-empty trailing bytes after the `FLdt` chunk.
    TrailingBytesAfterDataChunk,
    /// Encountered an uncataloged event ID; raw bytes and offset were preserved.
    UnknownEventId,
    /// Encountered a known event with an unexpected or version-variant payload length.
    UnexpectedPayloadSize,
    /// Text payload had odd length or invalid UTF-16/CP1252 sequences and was decoded lossily.
    LossyStringDecoding,
    /// Record-array event length was not an exact multiple of the expected record size.
    PartialRecordRemainder,
    /// Record count exceeded `ParseLimits::max_records_per_event`; tail preserved raw.
    RecordLimitTruncated,
}

/// Context section where an event or diagnostic occurred.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DiagnosticContext {
    /// Top-level file container or project global events.
    Project,
    /// Inside a channel definition (`channel_index`).
    Channel(u16),
    /// Inside a pattern definition (`pattern_index`).
    Pattern(u16),
    /// Inside an arrangement / playlist (`arrangement_index`).
    Arrangement(usize),
    /// Inside a mixer insert and optional effect slot.
    Mixer {
        /// Zero-based mixer insert index (`0` = Master).
        insert: usize,
        /// Optional effect slot index inside the insert.
        slot: Option<u16>,
    },
    /// Inside an automation clip or controller event.
    Automation,
}

impl fmt::Display for DiagnosticContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Project => f.write_str("project"),
            Self::Channel(idx) => write!(f, "channel[{idx}]"),
            Self::Pattern(idx) => write!(f, "pattern[{idx}]"),
            Self::Arrangement(idx) => write!(f, "arrangement[{idx}]"),
            Self::Mixer {
                insert,
                slot: Some(slot),
            } => write!(f, "mixer[{insert}].slot[{slot}]"),
            Self::Mixer { insert, slot: None } => write!(f, "mixer[{insert}]"),
            Self::Automation => f.write_str("automation"),
        }
    }
}

/// A structured compatibility or structural diagnostic emitted during parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Diagnostic {
    /// Severity level.
    pub severity: Severity,
    /// Categorized diagnostic code.
    pub code: DiagnosticCode,
    /// Byte offset in the `.flp` file (if tied to a specific chunk or event).
    pub offset: Option<usize>,
    /// Event ID associated with this diagnostic, if applicable.
    pub event_id: Option<u8>,
    /// Semantic context where the event appeared.
    pub context: DiagnosticContext,
    /// Human-readable explanation.
    pub message: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{:?}] ({}) {}",
            self.severity, self.context, self.message
        )
    }
}
