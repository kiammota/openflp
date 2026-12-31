//! Independent, MIT-licensed Rust parser and structural interpreter for FL Studio (`.flp`) projects.
//!
//! `openflp` separates parsing into explicit layers:
//! 1. [`container`] — `FLhd` / `FLdt` chunk framing and configurable [`ParseLimits`](container::ParseLimits).
//! 2. [`reader`] — bounds-checked binary primitives, LEB128 varints, and ANSI/UTF-16LE string decoding.
//! 3. [`events`] — lossless ordered raw event stream preserving offsets and unknown payloads.
//! 4. [`versions`] — FL Studio version detection (FL 10 through FL 2026.2), format profiles, and compatibility matrix.
//! 5. [`diagnostics`] — structured compatibility warnings and post-known version notices.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod container;
pub mod diagnostics;
pub mod error;
pub mod events;
pub mod reader;
pub mod versions;

pub use container::{FlHeader, FlpContainer, ParseLimits};
pub use diagnostics::{Diagnostic, DiagnosticCode, DiagnosticContext, Severity};
pub use error::{OpenFlpError, Result};
pub use events::{
    parse_event_stream, EventIter, EventKind, EventPayload, KnownEvent, ParsedEventStream,
    RawEvent, RawEventRef,
};
pub use reader::{BinaryReader, StringEncoding};
pub use versions::{
    compatibility_matrix, CompatibilityEntry, FlVersion, FormatProfile, MixerRoutingLayout,
    PlaylistItemLayout, SupportLevel, VersionSeries, MAX_KNOWN_VERSION,
};
