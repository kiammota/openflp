//! Independent, MIT-licensed Rust library for reading, inspecting, editing, and creating FL Studio (`.flp`) projects.
//!
//! `openflp` separates reading and serialization into explicit layers:
//! 1. [`container`] — `FLhd` / `FLdt` chunk framing and configurable [`ParseLimits`].
//! 2. [`reader`] — bounds-checked binary primitives, LEB128 varints, and ANSI/UTF-16LE string decoding.
//! 3. [`events`] — lossless ordered raw event stream preserving offsets and unknown payloads.
//! 4. [`versions`] — FL Studio version detection (FL 10 through FL 2026.2), format profiles, and compatibility matrix.
//! 5. Semantic modules ([`project`], [`channels`], [`patterns`], [`playlist`], [`mixer`], [`automation`], [`plugins`], [`samples`]).
//! 6. [`writer`] — lossless byte-for-byte round-trip serializer, non-destructive semantic patcher, project builder, and [`WriteOptions`].
//! 7. [`diagnostics`] — structured compatibility warnings and post-known version notices.
//!
//! # Quick Start
//!
//! ```no_run
//! use openflp::patterns::Note;
//! use openflp::Project;
//!
//! let mut project = Project::open("song.flp")?;
//! println!("Tempo: {} BPM", project.tempo());
//! project.set_tempo_bpm(134.0)?;
//! project.write_file("song_edited.flp")?;
//!
//! let mut fresh = Project::new();
//! let ch = fresh.add_sampler_channel("Kick", None);
//! let pat = fresh.add_pattern("Beat");
//! fresh.add_note(pat, Note::new(ch, 60, 0, 48))?;
//! fresh.add_playlist_pattern_clip(0, pat, 0, 192, 1)?;
//! fresh.write_file("created.flp")?;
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
pub mod writer;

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
pub use writer::WriteOptions;
