//! Independent, MIT-licensed Rust library for reading, interpreting, editing, and creating FL Studio (`.flp`) project files.
//!
//! `openflp` targets FL Studio 10 through FL Studio 2026.2 with zero required runtime dependencies
//! and crate-wide `#![forbid(unsafe_code)]`. It preserves unknown events, non-minimal varints,
//! extra header bytes, trailing chunk bytes, and opaque plugin states so unmodified projects
//! serialize back byte-for-byte identically.
//!
//! # Architecture Layers
//!
//! 1. [`container`] — `FLhd` / `FLdt` chunk framing and configurable [`ParseLimits`].
//! 2. [`reader`] — bounds-checked binary primitives, LEB128 varints, and ANSI/UTF-16LE codecs.
//! 3. [`events`] — ordered [`RawEvent`] stream preserving byte offsets, encodings, and uncataloged IDs.
//! 4. [`versions`] — [`FlVersion`] detection (FL 10 through 2026.2), [`FormatProfile`], and [`compatibility_matrix()`].
//! 5. Semantic domain modules ([`project`], [`channels`], [`patterns`], [`playlist`], [`mixer`], [`automation`], [`plugins`], [`samples`]).
//! 6. [`writer`] — lossless byte-for-byte serializer, non-destructive semantic patcher, project builder, and [`WriteOptions`].
//! 7. [`diagnostics`] & [`error`] — compatibility warnings ([`Diagnostic`]) and structured errors ([`OpenFlpError`]).
//!
//! # API Reference by Responsibility
//!
//! - **Project loading & inspection**: [`Project::open`], [`Project::open_with_options`],
//!   [`Project::from_bytes`], [`Project::parse_with_options`], [`ProjectInfo`], [`Project::tempo`],
//!   [`Project::ppq`], [`Project::raw_events`], and [`Project::unknown_events`].
//! - **Project creation & editing**: [`Project::new`], [`Project::new_for_series`],
//!   [`Project::new_for_version`], [`Project::set_tempo_bpm`], [`Project::set_ppq`],
//!   [`Project::set_song_mode`], [`Project::add_sampler_channel`], [`Project::add_pattern`],
//!   [`Project::add_note`], [`Project::add_playlist_pattern_clip`], [`Project::add_playlist_channel_clip`],
//!   [`Project::add_automation_clip`], and [`Project::link_automation`].
//! - **Channels & samplers**: [`Channel`], [`ChannelType`], [`ChannelParams`], [`ChannelEnvelope`],
//!   [`ChannelEcho`], [`ChannelPolyphony`], [`ChannelTracking`], [`ChannelAdjust`], and [`RgbColor`].
//! - **Patterns & notes**: [`Pattern`], [`Note`] (`NOTE_RECORD_BYTES = 24`, slide/portamento/mute flags),
//!   and [`PatternControllerEvent`].
//! - **Playlist arrangements & clips**: [`Arrangement`], [`PlaylistItem`] (`32`/`60`/`80`/`88`-byte layouts),
//!   [`PlaylistClipKind`], [`PlaylistTrack`], [`PlaylistTrackLink`], [`PlaylistPerfSettings`],
//!   [`PlaylistView`], [`TimeMarker`], and [`TimeMarkerAction`].
//! - **Mixer inserts, effects & routing**: [`Mixer`], [`MixerInsert`], [`MixerSlot`] (`0..=9` or `0..=24` in 2026.2),
//!   [`MixerSend`], and [`MixerParamRecord`].
//! - **Automation & controller links**: [`AutomationClip`], [`AutomationPoint`], [`AutomationCurveMode`],
//!   [`AutomationLfo`], [`AutomationTarget`], [`AutomationLink`], [`LinkKind`], [`RemoteControllerLink`],
//!   and [`InitControlEntry`].
//! - **Plugin states & sample references**: [`PluginState`], [`PluginKind`], [`FruityWrapperInfo`],
//!   [`SampleReference`], and [`PathMacro`].
//! - **Serialization & file writing**: [`Project::to_bytes`], [`Project::to_bytes_with_options`],
//!   [`Project::write_to`], [`Project::write_file`], [`Project::write_file_with_options`], and [`WriteOptions`].
//! - **Versions, diagnostics, errors & limits**: [`FlVersion`], [`VersionSeries`], [`FormatProfile`],
//!   [`compatibility_matrix`], [`ParseOptions`], [`ParseLimits`], [`Diagnostic`], [`DiagnosticCode`],
//!   [`Severity`], and [`OpenFlpError`].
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
