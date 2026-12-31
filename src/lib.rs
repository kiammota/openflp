//! Independent, MIT-licensed Rust parser and structural interpreter for FL Studio (`.flp`) projects.
//!
//! `openflp` separates parsing into explicit layers:
//! 1. [`container`] — `FLhd` / `FLdt` chunk framing and configurable [`ParseLimits`].
//! 2. [`reader`] — bounds-checked binary primitives, LEB128 varints, and ANSI/UTF-16LE string decoding.
//! 3. [`events`] — lossless ordered raw event stream preserving offsets and unknown payloads.
//! 4. [`versions`] — FL Studio version detection (FL 10 through FL 2026.2), format profiles, and compatibility matrix.
//! 5. Semantic modules ([`project`], [`channels`], [`patterns`], [`playlist`], [`mixer`], [`automation`], [`plugins`], [`samples`]).
//! 6. [`diagnostics`] — structured compatibility warnings and post-known version notices.
//!
//! # Quick Start
//!
//! ```no_run
//! use openflp::Project;
//!
//! let project = Project::open("song.flp")?;
//! println!("Tempo: {} BPM", project.tempo());
//! for channel in project.channels() {
//!     println!("Channel {}: {}", channel.index, channel.name());
//! }
//! # Ok::<(), openflp::OpenFlpError>(())
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod automation;
pub mod channels;
pub mod container;
pub mod diagnostics;
pub mod error;
pub mod events;
pub mod mixer;
pub mod patterns;
pub mod playlist;
pub mod plugins;
pub mod project;
pub mod reader;
pub mod samples;
pub mod versions;

pub use automation::{
    AutomationClip, AutomationCurveMode, AutomationLfo, AutomationLink, AutomationPoint,
    AutomationTarget, InitControlEntry, LinkKind, RemoteControllerLink,
};
pub use channels::{
    Channel, ChannelAdjust, ChannelEcho, ChannelEnvelope, ChannelParams, ChannelPolyphony,
    ChannelTracking, ChannelType, RgbColor,
};
pub use container::{FlHeader, FlpContainer, ParseLimits};
pub use diagnostics::{Diagnostic, DiagnosticCode, DiagnosticContext, Severity};
pub use error::{OpenFlpError, Result};
pub use events::{
    parse_event_stream, EventIter, EventKind, EventPayload, KnownEvent, ParsedEventStream,
    RawEvent, RawEventRef,
};
pub use mixer::{Mixer, MixerInsert, MixerParamRecord, MixerSend, MixerSlot};
pub use patterns::{Note, Pattern, PatternControllerEvent};
pub use playlist::{
    Arrangement, PlaylistClipKind, PlaylistItem, PlaylistPerfSettings, PlaylistTrack,
    PlaylistTrackLink, PlaylistView, TimeMarker, TimeMarkerAction,
};
pub use plugins::{FruityWrapperInfo, PluginKind, PluginState};
pub use project::{
    ParseOptions, Project, ProjectInfo, ScaleHighlight, TimeSignature, UnknownEvent, WorkTime,
};
pub use reader::{BinaryReader, StringEncoding};
pub use samples::{PathMacro, SampleReference};
pub use versions::{
    compatibility_matrix, CompatibilityEntry, FlVersion, FormatProfile, MixerRoutingLayout,
    PlaylistItemLayout, SupportLevel, VersionSeries, MAX_KNOWN_VERSION,
};
