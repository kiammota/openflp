//! High-level [`Project`] model, loading/creation/editing APIs, and semantic interpreter over raw FLP events.
//!
//! A [`Project`] owns both typed semantic collections (channels, patterns, playlist arrangements,
//! mixer inserts, automations, and markers) and the original [`RawEvent`] stream (`raw_events`).
//! On unmodified projects, serialization emits the exact original bytes verbatim; on edited projects,
//! [`Project::to_bytes`] lazily diffs changes against a baseline interpretation and patches only the
//! affected event blocks while preserving uncataloged events and opaque plugin states.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use crate::automation::{
    parse_automation_data, parse_automation_lfo, parse_init_controls_with_base, AutomationClip,
    AutomationLink, AutomationPoint, AutomationTarget, InitControlEntry, LinkKind,
    RemoteControllerLink,
};
use crate::channels::{
    Channel, ChannelAdjust, ChannelEcho, ChannelEnvelope, ChannelParams, ChannelPolyphony,
    ChannelTracking, ChannelType, RgbColor,
};
use crate::container::{FlHeader, FlpContainer, ParseLimits, STANDARD_HEADER_LEN};
use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticContext, Severity};
use crate::error::{OpenFlpError, Result};
use crate::events::{parse_event_stream, KnownEvent, RawEvent};
use crate::mixer::{
    apply_mixer_param_records, parse_mixer_latency, parse_mixer_param_flags,
    parse_mixer_param_records, parse_routing_targets, Mixer, MixerInsert, MixerSlot,
};
use crate::patterns::{parse_pattern_controllers, parse_pattern_notes, Note, Pattern};
use crate::playlist::{
    parse_playlist_items, Arrangement, PlaylistItem, PlaylistTrack, PlaylistView, TimeMarker,
    TimeMarkerAction,
};
use crate::plugins::PluginState;
use crate::reader::{decode_ansi_string, decode_flp_string, StringEncoding};
use crate::samples::SampleReference;
use crate::versions::{
    compatibility_matrix, CompatibilityEntry, FlVersion, FormatProfile, VersionSeries,
};
use crate::writer::{serialize_project, write_bytes_to_path, WriteOptions};

/// Options controlling parsing limits and diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ParseOptions {
    /// Safety limits applied to file, chunk, event, and record sizes.
    pub limits: ParseLimits,
    /// Optional explicit FL Studio version override when event `199` is absent or malformed.
    pub version_override: Option<FlVersion>,
}

/// Time signature representation (`numerator / denominator` or steps per beat).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TimeSignature {
    /// Numerator (beats per bar, e.g., `4`).
    pub numerator: u8,
    /// Denominator / steps per beat (`eid 18`, e.g., `4`).
    pub denominator: u8,
}

impl Default for TimeSignature {
    fn default() -> Self {
        Self {
            numerator: 4,
            denominator: 4,
        }
    }
}

/// Piano roll scale highlighting settings (`eid 243`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ScaleHighlight {
    /// Scale mode (`bytes[0..4]`).
    pub mode: i32,
    /// Root note (`bytes[4..8]`).
    pub root: i32,
}

/// Project creation/edit timestamp (`eid 237`, two `f64` values in days).
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct WorkTime {
    /// Days elapsed since 1899-12-30 00:00 (OLE Automation date / local start time).
    pub started_days: f64,
    /// Total cumulative time spent working on the project, in days.
    pub spent_days: f64,
}

/// Project-level metadata and global transport/settings.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ProjectInfo {
    /// Project title (`eid 194`).
    pub title: String,
    /// Project author (`eid 207`).
    pub author: String,
    /// Project genre (`eid 206`).
    pub genre: String,
    /// Project URL (`eid 197`).
    pub url: String,
    /// Plain-text project comments (`eid 195`).
    pub comments: String,
    /// Rich-text project comments (`eid 198`).
    pub comments_rtf: String,
    /// Project data folder path (`eid 202`).
    pub data_path: String,
    /// Data folder mode (`eid 167`).
    pub data_folder_mode: Option<u32>,
    /// Host application string (`eid 192` in FL 25+, e.g., `"FL Studio 26.1.7.5654.5654"`).
    pub host_app: Option<String>,
    /// Raw license / registration string (`eid 200`).
    pub license_key: Option<String>,
    /// Numeric build number (`eid 159`).
    pub build: Option<u32>,
    /// Global project tempo in BPM (`eid 156 / 1000.0`, or `eid 66`).
    pub tempo_bpm: f64,
    /// Initial project time signature (`eid 17` / `eid 18`).
    pub time_signature: TimeSignature,
    /// Bar display mode (`eid 35`: `true` = time signature, `false` = time division).
    pub bar_as_signature: Option<bool>,
    /// Currently selected pattern index (`eid 67`).
    pub current_pattern: Option<u16>,
    /// Currently active arrangement index (`eid 100` / `eid 36`).
    pub current_arrangement: Option<u16>,
    /// Channel Rack filter group names in declaration order (`eid 231`).
    pub groups: Vec<String>,
    /// Currently selected Channel Rack filter group index (`eid 146`, `None` when `u32::MAX`).
    pub current_group: Option<u32>,
    /// Loop/Song mode active flag (`eid 9`).
    pub loop_active: bool,
    /// Show info dialog on load (`eid 10`).
    pub show_info: bool,
    /// Global shuffle amount (`eid 11`, `0..=128`).
    pub shuffle: u8,
    /// Panning law (`eid 23`: `0` circular, `2` triangular).
    pub panning_law: Option<u8>,
    /// Fast declick for cut groups (`eid 40`).
    pub fast_declick: Option<bool>,
    /// Automatic crossfades (`eid 44`).
    pub auto_crossfades: Option<bool>,
    /// Performance mode (`eid 31`).
    pub performance_mode: Option<bool>,
    /// Main pitch offset in cents (`eid 80` signed `i16`, or legacy `eid 12`).
    pub main_pitch: Option<i16>,
    /// Master/Main volume (`0..=16000`, `12800` = unity, from `eid 225` `0x4000_0000`).
    pub master_volume_raw: Option<u16>,
    /// Play truncated notes in clips (`eid 30` / `eid 35`).
    pub play_truncated_notes: Option<bool>,
    /// Playlist scroll/zoom view (`eid 242`).
    pub playlist_view: Option<PlaylistView>,
    /// Piano roll scale highlighting (`eid 243`).
    pub scale_highlight: Option<ScaleHighlight>,
    /// Decoded creation timestamp & accumulated work time (`eid 237`).
    pub work_time: Option<WorkTime>,
    /// Raw timestamp block (`eid 237`), if present.
    pub raw_timestamp: Option<Arc<[u8]>>,
}

/// An uncataloged event preserved with its file offset, index, and semantic context.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct UnknownEvent {
    /// Original raw event (offset, ID, payload).
    pub event: RawEvent,
    /// Semantic context active when this event appeared.
    pub context: DiagnosticContext,
}

/// Complete parsed FL Studio project model.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Project {
    /// Parsed `FLhd` chunk header.
    pub header: FlHeader,
    /// Detected FL Studio version from event `199` (if present and parseable).
    pub version: Option<FlVersion>,
    /// Raw version string from event `199`, even if non-numeric.
    pub raw_version_string: Option<String>,
    /// Wire and struct layout profile applied during interpretation.
    pub profile: FormatProfile,
    /// Project-wide metadata and transport settings.
    pub info: ProjectInfo,
    /// Channel Rack entries in declaration order.
    pub channels: Vec<Channel>,
    /// Patterns containing Piano Roll notes and pattern controllers.
    pub patterns: Vec<Pattern>,
    /// Playlist arrangements (primary arrangement + any additional arrangements).
    pub arrangements: Vec<Arrangement>,
    /// All timeline markers and time/key signature changes across the project.
    pub markers: Vec<TimeMarker>,
    /// Mixer state (inserts, effect slots, parameters, and routing).
    pub mixer: Mixer,
    /// Automation clip curves (`eid 234`).
    pub automations: Vec<AutomationClip>,
    /// Automation clip & internal controller links (`eid 227` + `eid 230`).
    pub automation_links: Vec<AutomationLink>,
    /// Remote MIDI controller parameter links (`eid 226`).
    pub remote_links: Vec<RemoteControllerLink>,
    /// Initialized parameter entries (`eid 216`).
    pub init_controls: Vec<InitControlEntry>,
    /// Complete ordered list of raw FLP events from `FLdt`.
    pub raw_events: Vec<RawEvent>,
    /// Subset of `raw_events` whose event ID is not yet cataloged, with context.
    pub unknown_events: Vec<UnknownEvent>,
    /// Compatibility warnings and notices collected during parsing.
    pub diagnostics: Vec<Diagnostic>,
    /// Verbatim trailing bytes present after the `FLdt` chunk, if any.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub trailing_bytes: Arc<[u8]>,
}

impl Project {
    /// Opens and parses an `.flp` file from disk using default [`ParseOptions`].
    ///
    /// Checks the file length from filesystem metadata before allocating and reading the file.
    ///
    /// # Errors
    /// Returns [`OpenFlpError::Io`], [`OpenFlpError::LimitExceeded`], or any structural framing/event
    /// stream error returned by [`Project::parse_with_options`].
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        Self::open_with_options(path, &ParseOptions::default())
    }

    /// Opens and parses an `.flp` file from disk using custom [`ParseOptions`].
    ///
    /// # Parameters
    /// - `path`: Path to an existing `.flp` file (opened read-only).
    /// - `options`: [`ParseLimits`] safety bounds and optional [`FlVersion`] override.
    ///
    /// # Errors
    /// Fails before reading if file metadata size exceeds `options.limits.max_file_bytes`, or if
    /// container/event stream decoding fails.
    pub fn open_with_options<P: AsRef<Path>>(path: P, options: &ParseOptions) -> Result<Self> {
        let meta = fs::metadata(path.as_ref())?;
        if meta.len() > options.limits.max_file_bytes as u64 {
            return Err(crate::error::OpenFlpError::LimitExceeded {
                limit: "max_file_bytes",
                actual: usize::try_from(meta.len()).unwrap_or(usize::MAX),
                max: options.limits.max_file_bytes,
                offset: 0,
            });
        }
        let bytes = fs::read(path)?;
        let (header, stream, trailing, trailing_len, trailing_off) = {
            let container = FlpContainer::parse(&bytes, &options.limits)?;
            let stream = parse_event_stream(
                container.data_payload,
                container.data_offset,
                &options.limits,
                options.version_override.as_ref(),
            )?;
            let trailing_len = container.trailing_bytes.len();
            let trailing_off = container.data_offset + container.data_payload.len();
            let trailing: Arc<[u8]> = Arc::from(container.trailing_bytes);
            (
                container.header,
                stream,
                trailing,
                trailing_len,
                trailing_off,
            )
        };
        drop(bytes);

        Ok(Self::from_parsed_parts(
            header,
            stream,
            trailing,
            trailing_len,
            trailing_off,
            options,
        ))
    }

    /// Parses an `.flp` project from an in-memory byte slice using default [`ParseOptions`].
    ///
    /// # Errors
    /// Returns container framing, truncation, varint, or limit errors if `bytes` is invalid.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        Self::parse_with_options(bytes, &ParseOptions::default())
    }

    /// Parses an `.flp` project from an in-memory byte slice using custom [`ParseOptions`].
    ///
    /// # Side Effects & Diagnostics
    /// - Emits [`DiagnosticCode::TrailingBytesAfterDataChunk`] if bytes follow `FLdt`, while preserving
    ///   them in [`Project::trailing_bytes`].
    /// - Emits [`DiagnosticCode::UnknownVersion`] if event `199` is absent/unparseable (falling back to
    ///   [`FormatProfile::modern_default`]).
    /// - Emits [`DiagnosticCode::PostKnownVersion`] if event `199` exceeds `MAX_KNOWN_VERSION` (`26.2`).
    ///
    /// # Errors
    /// Returns container, stream, varint, or [`OpenFlpError::LimitExceeded`] failures on invalid input.
    pub fn parse_with_options(bytes: &[u8], options: &ParseOptions) -> Result<Self> {
        let container = FlpContainer::parse(bytes, &options.limits)?;
        let stream = parse_event_stream(
            container.data_payload,
            container.data_offset,
            &options.limits,
            options.version_override.as_ref(),
        )?;
        let trailing_len = container.trailing_bytes.len();
        let trailing_off = container.data_offset + container.data_payload.len();
        let trailing: Arc<[u8]> = Arc::from(container.trailing_bytes);
        Ok(Self::from_parsed_parts(
            container.header,
            stream,
            trailing,
            trailing_len,
            trailing_off,
            options,
        ))
    }

    fn from_parsed_parts(
        header: FlHeader,
        stream: crate::events::ParsedEventStream,
        trailing: Arc<[u8]>,
        trailing_len: usize,
        trailing_off: usize,
        options: &ParseOptions,
    ) -> Self {
        let mut diagnostics = Vec::new();
        if trailing_len != 0 {
            diagnostics.push(Diagnostic {
                severity: Severity::Warning,
                code: DiagnosticCode::TrailingBytesAfterDataChunk,
                offset: Some(trailing_off),
                event_id: None,
                context: DiagnosticContext::Project,
                message: format!("{trailing_len} trailing byte(s) found after FLdt chunk"),
            });
        }

        let mut raw_version_string = None;
        for ev in &stream.events {
            if ev.id == 199 {
                if let Some(bytes) = ev.payload.as_bytes() {
                    let (s, _) = decode_ansi_string(bytes);
                    raw_version_string = Some(s);
                }
                break;
            }
        }

        match &stream.detected_version {
            None => {
                diagnostics.push(Diagnostic {
                    severity: Severity::Warning,
                    code: DiagnosticCode::UnknownVersion,
                    offset: None,
                    event_id: Some(199),
                    context: DiagnosticContext::Project,
                    message: "Project version event (199) was missing or unparseable; using modern default profile"
                        .to_string(),
                });
            }
            Some(ver) if ver.is_post_known() => {
                diagnostics.push(Diagnostic {
                    severity: Severity::Warning,
                    code: DiagnosticCode::PostKnownVersion,
                    offset: stream.events.first().map(|e| e.offset),
                    event_id: Some(199),
                    context: DiagnosticContext::Project,
                    message: format!(
                        "FL Studio version '{}' exceeds the maximum profiled release (26.2); compatibility is not guaranteed",
                        ver.raw
                    ),
                });
            }
            Some(_) => {}
        }

        let interpreter = SemanticInterpreter::new(
            header,
            stream.detected_version,
            raw_version_string,
            stream.profile,
            options.limits,
            diagnostics,
        );
        interpreter.interpret(stream.events, trailing)
    }

    /// Creates a new empty FL Studio project targeting the default `Fl2026` (`26.1.7`) profile.
    ///
    /// Uses `PPQ = 96`, `tempo = 140.0 BPM`, one primary `Arrangement`, and dynamic mixer inserts
    /// (`0..18`, including Master with `param_flags = 0x0C`, `output = Some(0)` and inserts `1..=16`
    /// routed to Master). Equivalent to `Project::new_for_series(VersionSeries::Fl2026)`.
    pub fn new() -> Self {
        let ver = FlVersion::for_series(VersionSeries::Fl2026)
            .expect("canonical FL 2026 version must parse");
        Self::new_for_version(ver)
    }

    /// Creates a new empty FL Studio project configured for a historical [`VersionSeries`].
    ///
    /// # Compatibility & Errors
    /// Supports [`VersionSeries::Fl10`] through [`VersionSeries::Fl2026`]. Returns
    /// [`OpenFlpError::UnsupportedWrite`] for `LegacyPre10`, `PostKnown`, and `Unknown`; construct
    /// explicit versions via [`Project::new_for_version`] if needed.
    pub fn new_for_series(series: VersionSeries) -> Result<Self> {
        let ver = FlVersion::for_series(series).ok_or_else(|| OpenFlpError::UnsupportedWrite {
            feature: "Project::new_for_series",
            reason: "LegacyPre10 / PostKnown / Unknown series requires an explicit FlVersion"
                .to_string(),
        })?;
        Ok(Self::new_for_version(ver))
    }

    /// Creates a new empty FL Studio project configured for an explicit [`FlVersion`].
    ///
    /// Resolves the matching [`FormatProfile`] (`Fixed105`, `Fixed127`, or `DynamicTrimmed` mixer
    /// insert layout, UTF-16LE vs ANSI text encoding, and playlist struct dimensions) and initializes
    /// default mixer routing to Master.
    pub fn new_for_version(version: FlVersion) -> Self {
        let profile = FormatProfile::for_version(Some(&version));
        let insert_count = match profile.mixer_routing_layout {
            crate::versions::MixerRoutingLayout::Fixed105 => 105,
            crate::versions::MixerRoutingLayout::Fixed127 => 127,
            crate::versions::MixerRoutingLayout::DynamicTrimmed => 18,
        };
        let is_dynamic =
            profile.mixer_routing_layout == crate::versions::MixerRoutingLayout::DynamicTrimmed;
        let mut inserts = Vec::with_capacity(insert_count);
        for idx in 0..insert_count {
            let is_master = idx == 0;
            let is_current = is_dynamic && idx + 1 == insert_count;
            let mut ins = MixerInsert::new(idx);
            ins.param_flags = Some(if is_master || is_current { 0x0C } else { 0x4C });
            if is_master {
                ins.output = Some(0);
            }
            ins.volume = Some(1.0);
            ins.volume_raw = Some(12800);
            ins.pan = Some(0.0);
            ins.pan_raw = Some(0);
            if !is_master && !is_current {
                ins.routed_to = vec![0];
            }
            inserts.push(ins);
        }

        let mut arr = Arrangement::new(0);
        arr.name = "Arrangement".to_string();

        let raw_version = version.raw.clone();
        Self {
            header: FlHeader {
                chunk_size: STANDARD_HEADER_LEN as u32,
                format: 0,
                channel_count: 0,
                ppq: 96,
                extra_bytes: Vec::new(),
            },
            version: Some(version),
            raw_version_string: Some(raw_version),
            profile,
            info: ProjectInfo {
                tempo_bpm: 140.0,
                time_signature: TimeSignature::default(),
                bar_as_signature: Some(true),
                current_pattern: Some(1),
                current_arrangement: Some(0),
                groups: vec!["Unsorted".to_string()],
                panning_law: Some(0),
                auto_crossfades: Some(true),
                play_truncated_notes: Some(true),
                master_volume_raw: Some(12800),
                ..ProjectInfo::default()
            },
            channels: Vec::new(),
            patterns: Vec::new(),
            arrangements: vec![arr],
            markers: Vec::new(),
            mixer: Mixer {
                declared_insert_count: Some(insert_count as u16),
                current_insert: Some(0),
                inserts,
                raw_param_records: Vec::new(),
            },
            automations: Vec::new(),
            automation_links: Vec::new(),
            remote_links: Vec::new(),
            init_controls: Vec::new(),
            raw_events: Vec::new(),
            unknown_events: Vec::new(),
            diagnostics: Vec::new(),
            trailing_bytes: Arc::from(Vec::new()),
        }
    }

    /// Sets project tempo in BPM.
    ///
    /// # Errors
    /// Returns [`OpenFlpError::InvalidWriteValue`] if `tempo_bpm` is not positive and finite.
    pub fn set_tempo_bpm(&mut self, tempo_bpm: f64) -> Result<()> {
        if !tempo_bpm.is_finite() || tempo_bpm <= 0.0 {
            return Err(OpenFlpError::InvalidWriteValue {
                field: "info.tempo_bpm",
                reason: "tempo_bpm must be positive and finite".to_string(),
            });
        }
        self.info.tempo_bpm = tempo_bpm;
        Ok(())
    }

    /// Sets the `FLhd` PPQ (pulses per quarter note) timebase.
    ///
    /// # Errors
    /// Returns [`OpenFlpError::InvalidWriteValue`] if `ppq == 0`.
    pub fn set_ppq(&mut self, ppq: u16) -> Result<()> {
        if ppq == 0 {
            return Err(OpenFlpError::InvalidWriteValue {
                field: "header.ppq",
                reason: "PPQ timebase cannot be zero".to_string(),
            });
        }
        self.header.ppq = ppq;
        Ok(())
    }

    /// Sets whether FL Studio opens the project in Song/Playlist playback mode (`eid 9`, `LoopActive`)
    /// rather than Pattern mode (`false`).
    pub fn set_song_mode(&mut self, song_mode: bool) {
        self.info.loop_active = song_mode;
    }

    /// Appends a new Sampler channel with an optional audio sample path and returns its 0-based index.
    ///
    /// # Side Effects
    /// Increments `header.channel_count` to match `self.channels.len()`.
    pub fn add_sampler_channel(
        &mut self,
        name: impl Into<String>,
        sample_path: Option<String>,
    ) -> u16 {
        let index = self.channels.len() as u16;
        let mut ch = Channel::new_sampler(index, name);
        if let Some(path) = sample_path {
            ch.set_sample_path(path);
        }
        self.channels.push(ch);
        self.header.channel_count = self.channels.len() as u16;
        index
    }

    /// Appends a new Automation Clip channel (`ChannelType::AutomationClip`) and matching
    /// [`AutomationClip`] envelope curve, returning its 0-based `channel_index`.
    ///
    /// # Side Effects
    /// Appends both a [`Channel`] entry and an [`AutomationClip`] entry, updating `header.channel_count`.
    pub fn add_automation_clip(
        &mut self,
        name: impl Into<String>,
        points: Vec<AutomationPoint>,
    ) -> u16 {
        let index = self.channels.len() as u16;
        let name_str = name.into();
        let ch = Channel::new_automation(index, name_str.clone());
        self.channels.push(ch);
        self.header.channel_count = self.channels.len() as u16;

        let mut clip = AutomationClip::new(index, points);
        clip.name = name_str;
        self.automations.push(clip);
        index
    }

    /// Links an existing Automation Clip (`channel_index`) to a packed [`AutomationTarget`] parameter.
    ///
    /// # Parameters
    /// - `channel_index`: 0-based channel index of an [`AutomationClip`] previously added to `self.automations`.
    /// - `target`: Destination parameter (`Channel`, `Mixer`, `Project`, or `Other`).
    /// - `formula`: Optional FL Studio link mapping formula string (`eid 230`).
    ///
    /// # Side Effects & Errors
    /// Encodes using `self.profile.mixer_place_base` (`0x2000` before `24.2`, `0x7000` on `24.2+`) and
    /// pushes the link to both `clip.targets` and `self.automation_links`. Returns
    /// [`OpenFlpError::InvalidWriteValue`] if no [`AutomationClip`] owns `channel_index`.
    pub fn link_automation(
        &mut self,
        channel_index: u16,
        target: AutomationTarget,
        formula: Option<String>,
    ) -> Result<()> {
        let link = AutomationLink::new_clip_link(
            channel_index,
            target,
            self.profile.mixer_place_base,
            formula,
        );
        if let Some(clip) = self
            .automations
            .iter_mut()
            .find(|a| a.channel_index == channel_index)
        {
            clip.raw_targets.push(link.raw_target);
            clip.targets.push(link.target);
            self.automation_links.push(link);
            Ok(())
        } else {
            Err(OpenFlpError::InvalidWriteValue {
                field: "channel_index",
                reason: "no AutomationClip belongs to that channel index".to_string(),
            })
        }
    }

    /// Appends a new empty Pattern with the next sequential 1-based pattern index and returns it.
    pub fn add_pattern(&mut self, name: impl Into<String>) -> u16 {
        let next_index = self
            .patterns
            .iter()
            .map(|p| p.index)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let mut pat = Pattern::new(next_index);
        pat.name = name.into();
        self.patterns.push(pat);
        next_index
    }

    /// Appends a [`Note`] to the pattern identified by `pattern_index`.
    ///
    /// # Errors
    /// Returns [`OpenFlpError::InvalidWriteValue`] if no pattern with `pattern_index` exists.
    pub fn add_note(&mut self, pattern_index: u16, note: Note) -> Result<()> {
        if let Some(pat) = self.patterns.iter_mut().find(|p| p.index == pattern_index) {
            pat.notes.push(note);
            Ok(())
        } else {
            Err(OpenFlpError::InvalidWriteValue {
                field: "pattern_index",
                reason: "pattern index not found".to_string(),
            })
        }
    }

    /// Places a Pattern clip onto `arrangement_index` at `position` ticks for `length` ticks on 1-based `track_index`.
    ///
    /// # Side Effects & Errors
    /// Automatically enables Song mode (`info.loop_active = true`) when called on a freshly created
    /// project (`raw_events.is_empty()`), leaving existing loaded projects untouched. Returns
    /// [`OpenFlpError::InvalidWriteValue`] if `arrangement_index` is out of bounds.
    pub fn add_playlist_pattern_clip(
        &mut self,
        arrangement_index: usize,
        pattern_index: u16,
        position: i32,
        length: u32,
        track_index: u32,
    ) -> Result<()> {
        let arr = self.arrangements.get_mut(arrangement_index).ok_or(
            OpenFlpError::InvalidWriteValue {
                field: "arrangement_index",
                reason: "arrangement index out of bounds".to_string(),
            },
        )?;
        arr.items.push(PlaylistItem::new_pattern(
            pattern_index,
            position,
            length,
            track_index,
            self.profile.default_playlist_tracks,
        ));
        if self.raw_events.is_empty() {
            self.info.loop_active = true;
        }
        Ok(())
    }

    /// Places a Channel (Audio or Automation) clip onto `arrangement_index` on 1-based `track_index`.
    ///
    /// # Side Effects & Errors
    /// Automatically enables Song mode (`info.loop_active = true`) on freshly created projects
    /// (`raw_events.is_empty()`). Returns [`OpenFlpError::InvalidWriteValue`] if
    /// `arrangement_index` is out of bounds.
    pub fn add_playlist_channel_clip(
        &mut self,
        arrangement_index: usize,
        channel_index: u16,
        position: i32,
        length: u32,
        track_index: u32,
    ) -> Result<()> {
        let arr = self.arrangements.get_mut(arrangement_index).ok_or(
            OpenFlpError::InvalidWriteValue {
                field: "arrangement_index",
                reason: "arrangement index out of bounds".to_string(),
            },
        )?;
        arr.items.push(PlaylistItem::new_channel(
            channel_index,
            position,
            length,
            track_index,
            self.profile.default_playlist_tracks,
        ));
        if self.raw_events.is_empty() {
            self.info.loop_active = true;
        }
        Ok(())
    }

    /// Re-interprets `self.raw_events` lazily for baseline comparison during write patching.
    pub(crate) fn interpret_baseline(&self) -> Project {
        let base_raw_ver = self
            .raw_events
            .iter()
            .find(|e| e.id == 199)
            .and_then(|e| e.payload.as_bytes())
            .map(|b| crate::reader::decode_ansi_string(b).0);
        let base_ver = base_raw_ver.as_deref().and_then(FlVersion::parse);
        let base_profile = FormatProfile::for_version(base_ver.as_ref());
        let mut interpreter = SemanticInterpreter::new(
            self.header.clone(),
            base_ver,
            base_raw_ver,
            base_profile,
            ParseLimits::default(),
            Vec::new(),
        );
        interpreter.interpret_slice(&self.raw_events);
        Project {
            header: interpreter.header,
            version: interpreter.version,
            raw_version_string: interpreter.raw_version_string,
            profile: interpreter.profile,
            info: interpreter.info,
            channels: interpreter.channels,
            patterns: interpreter.patterns,
            arrangements: interpreter.arrangements,
            markers: interpreter.markers,
            mixer: interpreter.mixer,
            automations: interpreter.automations,
            automation_links: interpreter.automation_links,
            remote_links: interpreter.remote_links,
            init_controls: interpreter.init_controls,
            raw_events: Vec::new(),
            unknown_events: interpreter.unknown_events,
            diagnostics: interpreter.diagnostics,
            trailing_bytes: Arc::clone(&self.trailing_bytes),
        }
    }

    /// Serializes the project to `.flp` bytes in memory using default [`WriteOptions`].
    ///
    /// Unmodified parsed projects re-emit their original bytes identically; modified projects patch
    /// only changed sections; constructed projects (`Project::new`) emit canonical events for
    /// `self.profile`.
    ///
    /// # Errors
    /// Returns [`OpenFlpError::WriteLimitExceeded`], [`OpenFlpError::InvalidWriteValue`], or
    /// [`OpenFlpError::UnsupportedWrite`].
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        self.to_bytes_with_options(&WriteOptions::default())
    }

    /// Serializes the project to `.flp` bytes in memory using custom [`WriteOptions`].
    ///
    /// # Errors
    /// Enforces `max_file_bytes`, `max_data_chunk_bytes`, `max_event_payload_bytes`, and `max_events`
    /// prior to final allocation, and validates semantic invariants against `self.profile`.
    pub fn to_bytes_with_options(&self, options: &WriteOptions) -> Result<Vec<u8>> {
        serialize_project(self, options)
    }

    /// Serializes and writes the project to any `std::io::Write` sink, flushing on completion.
    ///
    /// # Errors
    /// Propagates serialization validation errors and [`OpenFlpError::Io`].
    pub fn write_to<W: std::io::Write>(&self, mut sink: W) -> Result<()> {
        let bytes = self.to_bytes()?;
        sink.write_all(&bytes)?;
        sink.flush()?;
        Ok(())
    }

    /// Serializes and saves the project to a new `.flp` file without overwriting existing files.
    ///
    /// Uses [`WriteOptions::default`] (`allow_overwrite: false`, enforced with
    /// `OpenOptions::create_new(true)`).
    ///
    /// # Errors
    /// Returns [`OpenFlpError::Io`] (`AlreadyExists` if `path` exists) or any serialization error.
    pub fn write_file<P: AsRef<Path>>(&self, path: P) -> Result<()> {
        self.write_file_with_options(path, &WriteOptions::default())
    }

    /// Serializes and writes the project to `path` honoring [`WriteOptions`].
    ///
    /// # Behavior & Platform Notes
    /// When `options.allow_overwrite` is `false`, refuses to overwrite existing files via
    /// `create_new(true)`. When `true`, writes to a unique sibling temporary file in the same
    /// directory, calls `sync_all()`, and renames atomically into `path`.
    ///
    /// # Errors
    /// Returns [`OpenFlpError::Io`], [`OpenFlpError::WriteLimitExceeded`],
    /// [`OpenFlpError::InvalidWriteValue`], or [`OpenFlpError::UnsupportedWrite`].
    pub fn write_file_with_options<P: AsRef<Path>>(
        &self,
        path: P,
        options: &WriteOptions,
    ) -> Result<()> {
        let bytes = self.to_bytes_with_options(options)?;
        write_bytes_to_path(path.as_ref(), &bytes, options.allow_overwrite)
    }

    /// Returns the project tempo in BPM.
    #[inline]
    pub fn tempo(&self) -> f64 {
        self.info.tempo_bpm
    }

    /// Returns the PPQ timebase from `FLhd`.
    #[inline]
    pub fn ppq(&self) -> u16 {
        self.header.ppq
    }

    /// Returns the detected [`VersionSeries`].
    pub fn version_series(&self) -> VersionSeries {
        self.version
            .as_ref()
            .map(FlVersion::series)
            .unwrap_or(VersionSeries::Unknown)
    }

    /// Returns the matching compatibility matrix row for this project's detected version, if any.
    pub fn compatibility(&self) -> Option<&'static CompatibilityEntry> {
        let series = self.version_series();
        compatibility_matrix().iter().find(|e| e.series == series)
    }

    /// Returns all Channel Rack entries.
    #[inline]
    pub fn channels(&self) -> &[Channel] {
        &self.channels
    }

    /// Returns all Patterns.
    #[inline]
    pub fn patterns(&self) -> &[Pattern] {
        &self.patterns
    }

    /// Returns all Playlist Arrangements.
    #[inline]
    pub fn arrangements(&self) -> &[Arrangement] {
        &self.arrangements
    }

    /// Returns the primary (first) Arrangement, if present.
    #[inline]
    pub fn primary_arrangement(&self) -> Option<&Arrangement> {
        self.arrangements.first()
    }

    /// Returns the Mixer state.
    #[inline]
    pub fn mixer(&self) -> &Mixer {
        &self.mixer
    }

    /// Returns all Automation Clips.
    #[inline]
    pub fn automations(&self) -> &[AutomationClip] {
        &self.automations
    }

    /// Returns all Sample References collected from channels.
    pub fn samples(&self) -> Vec<&SampleReference> {
        self.channels
            .iter()
            .filter_map(|c| c.sample.as_ref())
            .collect()
    }

    /// Returns all collected diagnostics.
    #[inline]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Returns the complete ordered raw event stream.
    #[inline]
    pub fn raw_events(&self) -> &[RawEvent] {
        &self.raw_events
    }
}

impl Default for Project {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveSection {
    Project,
    Channel(usize),
    Pattern(usize),
    Arrangement(usize),
    MixerInsert {
        insert_idx: usize,
        slot_idx: Option<usize>,
    },
}

struct PendingMarker {
    position: u32,
    action: TimeMarkerAction,
    numerator: Option<u8>,
    denominator: Option<u8>,
    root_note: Option<u8>,
    scale_mask: Option<u16>,
    scale_index: Option<i32>,
    marker_flag: Option<u8>,
    scope: ActiveSection,
}

impl PendingMarker {
    fn into_marker(self, name: String) -> TimeMarker {
        TimeMarker {
            position: self.position,
            action: self.action,
            name,
            numerator: self.numerator,
            denominator: self.denominator,
            root_note: self.root_note,
            scale_mask: self.scale_mask,
            scale_index: self.scale_index,
            marker_flag: self.marker_flag,
        }
    }
}

struct SemanticInterpreter {
    header: FlHeader,
    version: Option<FlVersion>,
    raw_version_string: Option<String>,
    profile: FormatProfile,
    limits: ParseLimits,
    info: ProjectInfo,
    channels: Vec<Channel>,
    patterns: Vec<Pattern>,
    arrangements: Vec<Arrangement>,
    markers: Vec<TimeMarker>,
    mixer: Mixer,
    automations: Vec<AutomationClip>,
    automation_links: Vec<AutomationLink>,
    remote_links: Vec<RemoteControllerLink>,
    init_controls: Vec<InitControlEntry>,
    unknown_events: Vec<UnknownEvent>,
    diagnostics: Vec<Diagnostic>,

    section: ActiveSection,
    current_group: Option<String>,
    pending_plugin_name: Option<String>,
    pending_marker: Option<PendingMarker>,
    pending_loop_channel: Option<u16>,
    pending_cut_groups: Option<u32>,
    next_mixer_insert: usize,
    mixer_header_pending: bool,
    mixer_headers_before_params: bool,
    mixer_parameter_count: usize,
    saw_mixer_slot_index: bool,
    mixer_post_slot_98: bool,
    pending_mixer_slot: Option<usize>,
}

impl SemanticInterpreter {
    fn new(
        header: FlHeader,
        version: Option<FlVersion>,
        raw_version_string: Option<String>,
        profile: FormatProfile,
        limits: ParseLimits,
        diagnostics: Vec<Diagnostic>,
    ) -> Self {
        let info = ProjectInfo {
            tempo_bpm: 140.0,
            ..Default::default()
        };
        let channel_cap = usize::from(header.channel_count).min(64);
        Self {
            header,
            version,
            raw_version_string,
            profile,
            limits,
            info,
            channels: Vec::with_capacity(channel_cap),
            patterns: Vec::new(),
            arrangements: Vec::new(),
            markers: Vec::new(),
            mixer: Mixer::default(),
            automations: Vec::new(),
            automation_links: Vec::new(),
            remote_links: Vec::new(),
            init_controls: Vec::new(),
            unknown_events: Vec::new(),
            diagnostics,
            section: ActiveSection::Project,
            current_group: None,
            pending_plugin_name: None,
            pending_marker: None,
            pending_loop_channel: None,
            pending_cut_groups: None,
            next_mixer_insert: 0,
            mixer_header_pending: false,
            mixer_headers_before_params: false,
            mixer_parameter_count: 0,
            saw_mixer_slot_index: false,
            mixer_post_slot_98: false,
            pending_mixer_slot: None,
        }
    }

    fn current_context(&self) -> DiagnosticContext {
        match self.section {
            ActiveSection::Project => DiagnosticContext::Project,
            ActiveSection::Channel(idx) => {
                let ch_id = self
                    .channels
                    .get(idx)
                    .map(|c| c.index)
                    .unwrap_or(idx as u16);
                DiagnosticContext::Channel(ch_id)
            }
            ActiveSection::Pattern(idx) => {
                let pat_id = self
                    .patterns
                    .get(idx)
                    .map(|p| p.index)
                    .unwrap_or(idx as u16);
                DiagnosticContext::Pattern(pat_id)
            }
            ActiveSection::Arrangement(idx) => DiagnosticContext::Arrangement(idx),
            ActiveSection::MixerInsert {
                insert_idx,
                slot_idx,
            } => DiagnosticContext::Mixer {
                insert: insert_idx,
                slot: slot_idx.and_then(|si| {
                    self.mixer
                        .inserts
                        .get(insert_idx)
                        .and_then(|ins| ins.slots.get(si))
                        .map(|s| s.index)
                }),
            },
        }
    }

    fn decode_text(&mut self, bytes: &[u8], offset: usize, event_id: u8) -> String {
        let encoding = if event_id == 199 {
            StringEncoding::Ansi
        } else {
            self.profile.string_encoding
        };
        let (text, lossy) = decode_flp_string(bytes, encoding);
        if lossy {
            self.diagnostics.push(Diagnostic {
                severity: Severity::Warning,
                code: DiagnosticCode::LossyStringDecoding,
                offset: Some(offset),
                event_id: Some(event_id),
                context: self.current_context(),
                message: format!(
                    "Lossy string decoding for event {event_id} at offset {offset:#x}"
                ),
            });
        }
        text
    }

    fn ensure_primary_arrangement(&mut self) -> usize {
        if self.arrangements.is_empty() {
            self.arrangements.push(Arrangement::new(0));
        }
        0
    }

    fn ensure_mixer_insert(&mut self, idx: usize) -> usize {
        if self.mixer.inserts.capacity() <= idx {
            let expected = self
                .mixer
                .declared_insert_count
                .map(usize::from)
                .unwrap_or_else(|| match self.profile.mixer_routing_layout {
                    crate::versions::MixerRoutingLayout::Fixed105 => 105,
                    crate::versions::MixerRoutingLayout::Fixed127 => 127,
                    crate::versions::MixerRoutingLayout::DynamicTrimmed => 18,
                })
                .max(idx.saturating_add(1))
                .min(512);
            self.mixer
                .inserts
                .reserve(expected.saturating_sub(self.mixer.inserts.len()));
        }
        while self.mixer.inserts.len() <= idx {
            let next_id = self.mixer.inserts.len();
            self.mixer.inserts.push(MixerInsert::new(next_id));
        }
        idx
    }

    fn push_marker(&mut self, marker: TimeMarker, scope: ActiveSection) {
        match scope {
            ActiveSection::Pattern(pi) => {
                if let Some(pat) = self.patterns.get_mut(pi) {
                    pat.markers.push(marker.clone());
                }
            }
            ActiveSection::Arrangement(ai) => {
                if let Some(arr) = self.arrangements.get_mut(ai) {
                    arr.markers.push(marker.clone());
                }
            }
            _ => {}
        }
        self.markers.push(marker);
    }

    fn flush_pending_marker(&mut self, name: String) {
        if let Some(pm) = self.pending_marker.take() {
            let scope = pm.scope;
            let marker = pm.into_marker(name);
            self.push_marker(marker, scope);
        }
    }

    pub(crate) fn interpret_slice(&mut self, raw_events: &[RawEvent]) {
        self.mixer_post_slot_98 = detect_mixer_eid98_post_slot(raw_events);
        // FL-written files put insert headers before parameters; older OpenFLP
        // writers put them after routing. Preserve both layouts.
        let first_params = raw_events.iter().position(|event| event.id == 236);
        let first_header = raw_events
            .iter()
            .position(|event| matches!(event.id, 42 | 149 | 204));
        self.mixer_headers_before_params =
            matches!((first_header, first_params), (Some(header), Some(params)) if header < params);
        self.mixer_parameter_count = raw_events.iter().filter(|event| event.id == 236).count();
        for ev in raw_events {
            self.process_event(ev);
        }
        self.flush_pending_marker(String::new());

        // Resolve automation clip links (`eid 227` where kind == AutomationClip) onto AutomationClip.
        for link in &self.automation_links {
            if link.kind == LinkKind::AutomationClip {
                if let Some(auto) = self
                    .automations
                    .iter_mut()
                    .find(|a| a.channel_index == link.source_id)
                {
                    auto.raw_targets.push(link.raw_target);
                    auto.targets.push(link.target);
                }
            }
        }

        // Flag FL Studio trial/unlicensed fixed-event XOR obfuscation (empty eid 200 + eid 37 != 1).
        if self.info.license_key.as_deref() == Some("") {
            if let Some(ev37) = self
                .unknown_events
                .iter()
                .find(|u| u.event.id == 37 && u.event.payload.as_u32().is_some_and(|v| v != 1))
            {
                self.diagnostics.push(Diagnostic {
                    severity: Severity::Warning,
                    code: DiagnosticCode::UnexpectedPayloadSize,
                    offset: Some(ev37.event.offset),
                    event_id: Some(37),
                    context: DiagnosticContext::Project,
                    message: format!(
                        "Detected FL Studio trial/unlicensed fixed-event XOR obfuscation (eid 200 empty, eid 37 = {}); numeric fields may appear scrambled while raw bytes remain preserved losslessly",
                        ev37.event.payload.as_u32().unwrap_or(0)
                    ),
                });
            }
        }
    }

    fn interpret(mut self, raw_events: Vec<RawEvent>, trailing_bytes: Arc<[u8]>) -> Project {
        self.interpret_slice(&raw_events);

        Project {
            header: self.header,
            version: self.version,
            raw_version_string: self.raw_version_string,
            profile: self.profile,
            info: self.info,
            channels: self.channels,
            patterns: self.patterns,
            arrangements: self.arrangements,
            markers: self.markers,
            mixer: self.mixer,
            automations: self.automations,
            automation_links: self.automation_links,
            remote_links: self.remote_links,
            init_controls: self.init_controls,
            raw_events,
            unknown_events: self.unknown_events,
            diagnostics: self.diagnostics,
            trailing_bytes,
        }
    }

    fn process_event(&mut self, ev: &RawEvent) {
        let Some(known) = ev.known() else {
            self.unknown_events.push(UnknownEvent {
                event: ev.clone(),
                context: self.current_context(),
            });
            self.diagnostics.push(Diagnostic {
                severity: Severity::Info,
                code: DiagnosticCode::UnknownEventId,
                offset: Some(ev.offset),
                event_id: Some(ev.id),
                context: self.current_context(),
                message: format!(
                    "Uncataloged event ID {} ({:#04x}, {} bytes) preserved in raw_events",
                    ev.id,
                    ev.id,
                    ev.payload.len()
                ),
            });
            return;
        };

        // The first header can precede the mixer count in older FLP files.
        if self.mixer_headers_before_params
            && self.next_mixer_insert == 0
            && matches!(ev.id, 42 | 149 | 204)
        {
            self.mixer_header_pending = true;
        }

        // Routing and I/O belong to the preceding insert. Header fields
        // identify the next insert before its parameter record.
        if self.mixer_header_pending
            && self.next_mixer_insert < self.mixer_parameter_count
            && matches!(ev.id, 42 | 95 | 149 | 204)
        {
            let insert_idx = self.ensure_mixer_insert(self.next_mixer_insert);
            self.section = ActiveSection::MixerInsert {
                insert_idx,
                slot_idx: None,
            };
            self.mixer_header_pending = false;
        }

        match known {
            // Section transitions
            KnownEvent::NewChannel => {
                self.flush_pending_marker(String::new());
                let ch_idx = ev.payload.as_u32().unwrap_or(0) as u16;
                let vec_idx = self.channels.len();
                let mut ch = Channel::new(ch_idx);
                ch.group_name = self.current_group.clone();
                self.channels.push(ch);
                self.pending_plugin_name = None;
                self.pending_cut_groups = None;
                self.section = ActiveSection::Channel(vec_idx);
            }
            KnownEvent::NewPattern => {
                self.flush_pending_marker(String::new());
                let pat_idx = ev.payload.as_u32().unwrap_or(0) as u16;
                let vec_idx = self.patterns.len();
                self.patterns.push(Pattern::new(pat_idx));
                self.pending_plugin_name = None;
                self.pending_loop_channel = None;
                self.section = ActiveSection::Pattern(vec_idx);
            }
            KnownEvent::NewArrangement => {
                self.flush_pending_marker(String::new());
                let arr_idx = ev.payload.as_u32().unwrap_or(0) as u16;
                let vec_idx = self.arrangements.len();
                self.arrangements.push(Arrangement::new(arr_idx));
                self.pending_plugin_name = None;
                self.section = ActiveSection::Arrangement(vec_idx);
            }
            KnownEvent::MixerInsertParams => {
                self.flush_pending_marker(String::new());
                let insert_idx = self.next_mixer_insert;
                self.mixer_header_pending = false;
                self.next_mixer_insert += 1;
                self.ensure_mixer_insert(insert_idx);
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    let flags = parse_mixer_param_flags(arc);
                    let pre_12_8 = self
                        .version
                        .as_ref()
                        .is_some_and(|v| (v.major, v.minor) < (12, 8));
                    let (lat_out, lat_in) = parse_mixer_latency(arc, pre_12_8);
                    let ins = &mut self.mixer.inserts[insert_idx];
                    ins.raw_params = Some(Arc::clone(arc));
                    ins.param_flags = flags;
                    ins.latency_out_ms = lat_out;
                    ins.latency_in_ms = lat_in;
                }
                self.pending_plugin_name = None;
                self.saw_mixer_slot_index = false;
                self.pending_mixer_slot = None;
                self.section = ActiveSection::MixerInsert {
                    insert_idx,
                    slot_idx: None,
                };
            }
            KnownEvent::MixerSlotIndex => {
                self.saw_mixer_slot_index = true;
                let slot_num = ev.payload.as_u32().unwrap_or(0) as u16;
                let insert_idx = match self.section {
                    ActiveSection::MixerInsert { insert_idx, .. } => insert_idx,
                    _ => self.ensure_mixer_insert(self.next_mixer_insert.saturating_sub(1)),
                };
                let ins = &mut self.mixer.inserts[insert_idx];
                if self.mixer_post_slot_98 {
                    if let Some(vec_idx) = self.pending_mixer_slot.take() {
                        if let Some(slot) = ins.slots.get_mut(vec_idx) {
                            slot.index = slot_num;
                        }
                    } else if !ins.slots.iter().any(|s| s.index == slot_num) {
                        ins.slots.push(MixerSlot::new(slot_num));
                    }
                    self.pending_plugin_name = None;
                    self.section = ActiveSection::MixerInsert {
                        insert_idx,
                        slot_idx: None,
                    };
                } else {
                    let slot_vec_idx = if let Some(s) = ins.slots.get(usize::from(slot_num)) {
                        if s.index == slot_num {
                            usize::from(slot_num)
                        } else if let Some(pos) = ins.slots.iter().position(|s| s.index == slot_num)
                        {
                            pos
                        } else {
                            ins.slots.push(MixerSlot::new(slot_num));
                            ins.slots.len() - 1
                        }
                    } else if let Some(pos) = ins.slots.iter().position(|s| s.index == slot_num) {
                        pos
                    } else {
                        ins.slots.push(MixerSlot::new(slot_num));
                        ins.slots.len() - 1
                    };
                    self.pending_plugin_name = None;
                    self.section = ActiveSection::MixerInsert {
                        insert_idx,
                        slot_idx: Some(slot_vec_idx),
                    };
                }
            }
            KnownEvent::MixerRouting => {
                let insert_idx = match self.section {
                    ActiveSection::MixerInsert { insert_idx, .. } => insert_idx,
                    _ => self.ensure_mixer_insert(self.next_mixer_insert.saturating_sub(1)),
                };
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    let targets = parse_routing_targets(arc);
                    let ins = &mut self.mixer.inserts[insert_idx];
                    ins.routed_to = targets;
                    ins.raw_routing = Some(Arc::clone(arc));
                }
                self.section = ActiveSection::MixerInsert {
                    insert_idx,
                    slot_idx: None,
                };
                self.mixer_header_pending = self.mixer_headers_before_params;
            }

            // Project-wide settings
            KnownEvent::ProjectVersion => {}
            KnownEvent::ProjectBuild => {
                self.info.build = ev.payload.as_u32();
            }
            KnownEvent::TempoMillis => {
                if let Some(milli) = ev.payload.as_u32() {
                    self.info.tempo_bpm = f64::from(milli) / 1000.0;
                }
            }
            KnownEvent::TempoLegacy => {
                if let Some(bpm) = ev.payload.as_u32() {
                    self.info.tempo_bpm = f64::from(bpm);
                }
            }
            KnownEvent::TimeSigNumerator => {
                if let Some(v) = ev.payload.as_u32() {
                    self.info.time_signature.numerator = v as u8;
                }
            }
            KnownEvent::TimeSigDenominator => {
                if let Some(v) = ev.payload.as_u32() {
                    self.info.time_signature.denominator = v as u8;
                }
            }
            KnownEvent::BarDisplayMode => {
                self.info.bar_as_signature = ev.payload.as_u32().map(|v| v != 0);
            }
            KnownEvent::CurrentPattern => {
                self.info.current_pattern = ev.payload.as_u32().map(|v| v as u16);
            }
            KnownEvent::CurrentArrangement => {
                self.info.current_arrangement = ev.payload.as_u32().map(|v| v as u16);
            }
            KnownEvent::CurrentArrangementOrMixer => {
                if let Some(v) = ev.payload.as_u32() {
                    if self.mixer.inserts.is_empty() && self.info.current_arrangement.is_none() {
                        self.info.current_arrangement = Some(v as u16);
                    }
                    self.mixer.current_insert = Some(v as u16);
                }
            }
            KnownEvent::LoopActive => {
                self.info.loop_active = ev.payload.as_u32().unwrap_or(0) != 0;
            }
            KnownEvent::ShowInfo => {
                self.info.show_info = ev.payload.as_u32().unwrap_or(0) != 0;
            }
            KnownEvent::Shuffle => {
                self.info.shuffle = ev.payload.as_u32().unwrap_or(0) as u8;
            }
            KnownEvent::ChannelFxFlag => {
                self.info.panning_law = ev.payload.as_u32().map(|v| v as u8);
            }
            KnownEvent::FastDeclick => {
                self.info.fast_declick = ev.payload.as_u32().map(|v| v != 0);
            }
            KnownEvent::AutoCrossfades => {
                self.info.auto_crossfades = ev.payload.as_u32().map(|v| v != 0);
            }
            KnownEvent::PerformanceMode => {
                self.info.performance_mode = ev.payload.as_u32().map(|v| v != 0);
            }
            KnownEvent::MainPitchCents => {
                self.info.main_pitch = ev.payload.as_u32().map(|v| v as u16 as i16);
            }
            KnownEvent::MainPitch => {
                if self.info.main_pitch.is_none() {
                    self.info.main_pitch = ev.payload.as_u32().map(|v| i16::from(v as u8 as i8));
                }
            }
            KnownEvent::PlayTruncatedNotesAlt => {
                self.info.play_truncated_notes = ev.payload.as_u32().map(|v| v != 0);
            }
            KnownEvent::ProjectTitle => {
                if let Some(b) = ev.payload.as_bytes() {
                    self.info.title = self.decode_text(b, ev.offset, ev.id);
                }
            }
            KnownEvent::ProjectAuthor => {
                if let Some(b) = ev.payload.as_bytes() {
                    self.info.author = self.decode_text(b, ev.offset, ev.id);
                }
            }
            KnownEvent::ProjectGenre => {
                if let Some(b) = ev.payload.as_bytes() {
                    self.info.genre = self.decode_text(b, ev.offset, ev.id);
                }
            }
            KnownEvent::ProjectUrl => {
                if let Some(b) = ev.payload.as_bytes() {
                    self.info.url = self.decode_text(b, ev.offset, ev.id);
                }
            }
            KnownEvent::ProjectComments => {
                if let Some(b) = ev.payload.as_bytes() {
                    self.info.comments = self.decode_text(b, ev.offset, ev.id);
                }
            }
            KnownEvent::ProjectCommentsRtf => {
                if let Some(b) = ev.payload.as_bytes() {
                    let (rtf, _) = decode_ansi_string(b);
                    self.info.comments_rtf = rtf;
                }
            }
            KnownEvent::ProjectDataPath => {
                if let Some(b) = ev.payload.as_bytes() {
                    self.info.data_path = self.decode_text(b, ev.offset, ev.id);
                }
            }
            KnownEvent::ProjectDataFolderMode => {
                self.info.data_folder_mode = ev.payload.as_u32();
            }
            KnownEvent::LicenseKey => {
                if let Some(b) = ev.payload.as_bytes() {
                    self.info.license_key = Some(self.decode_text(b, ev.offset, ev.id));
                }
            }
            KnownEvent::ProjectTimestamp => {
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    if arc.len() >= 16 {
                        let started_days = f64::from_le_bytes([
                            arc[0], arc[1], arc[2], arc[3], arc[4], arc[5], arc[6], arc[7],
                        ]);
                        let spent_days = f64::from_le_bytes([
                            arc[8], arc[9], arc[10], arc[11], arc[12], arc[13], arc[14], arc[15],
                        ]);
                        self.info.work_time = Some(WorkTime {
                            started_days,
                            spent_days,
                        });
                    }
                    self.info.raw_timestamp = Some(Arc::clone(arc));
                }
            }
            KnownEvent::ChannelGroupName => {
                if let Some(b) = ev.payload.as_bytes() {
                    let name = self.decode_text(b, ev.offset, ev.id);
                    self.info.groups.push(name.clone());
                    self.current_group = Some(name);
                }
            }
            KnownEvent::CurrentGroupIndex => {
                if let Some(v) = ev.payload.as_u32() {
                    self.info.current_group = (v != u32::MAX).then_some(v);
                }
            }
            KnownEvent::PlaylistView => {
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    let view = PlaylistView::from_arc(Arc::clone(arc));
                    self.info.playlist_view = Some(view);
                    if let ActiveSection::Arrangement(ai) = self.section {
                        if let Some(arr) = self.arrangements.get_mut(ai) {
                            arr.raw_summary = Some(Arc::clone(arc));
                        }
                    }
                }
            }
            KnownEvent::ScaleHighlight => {
                if let Some(b) = ev.payload.as_bytes() {
                    if b.len() >= 8 {
                        let mode = i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                        let root = i32::from_le_bytes([b[4], b[5], b[6], b[7]]);
                        self.info.scale_highlight = Some(ScaleHighlight { mode, root });
                    }
                }
            }
            KnownEvent::MixerInsertCount => {
                self.mixer.declared_insert_count = ev.payload.as_u32().map(|v| v as u16);
                self.mixer_header_pending = self.mixer_headers_before_params;
            }

            // Shared / context-sensitive events
            KnownEvent::LegacyChannelNameOrHostApp => {
                if let Some(b) = ev.payload.as_bytes() {
                    let text = self.decode_text(b, ev.offset, ev.id);
                    match self.section {
                        ActiveSection::Channel(ci) => {
                            if let Some(ch) = self.channels.get_mut(ci) {
                                ch.name = text;
                            }
                        }
                        _ => {
                            self.info.host_app = Some(text);
                        }
                    }
                }
            }
            KnownEvent::ObjectName => {
                if let Some(b) = ev.payload.as_bytes() {
                    let text = self.decode_text(b, ev.offset, ev.id);
                    match self.section {
                        ActiveSection::Channel(ci) => {
                            if let Some(ch) = self.channels.get_mut(ci) {
                                ch.name = text;
                            }
                        }
                        ActiveSection::MixerInsert {
                            insert_idx,
                            slot_idx: Some(si),
                        } => {
                            if let Some(slot) = self
                                .mixer
                                .inserts
                                .get_mut(insert_idx)
                                .and_then(|ins| ins.slots.get_mut(si))
                            {
                                slot.name = Some(text);
                            }
                        }
                        _ => {}
                    }
                }
            }
            KnownEvent::PluginName => {
                if let Some(b) = ev.payload.as_bytes() {
                    let name = self.decode_text(b, ev.offset, ev.id);
                    match self.section {
                        ActiveSection::Channel(ci) => {
                            if let Some(ch) = self.channels.get_mut(ci) {
                                ch.plugin.set_name_in_place(name);
                            }
                        }
                        ActiveSection::MixerInsert {
                            insert_idx,
                            slot_idx: Some(si),
                        } if !self.mixer_post_slot_98 && self.saw_mixer_slot_index => {
                            if let Some(slot) = self
                                .mixer
                                .inserts
                                .get_mut(insert_idx)
                                .and_then(|ins| ins.slots.get_mut(si))
                            {
                                slot.plugin.set_name_in_place(name);
                            }
                        }
                        ActiveSection::MixerInsert { insert_idx, .. } => {
                            // Both pre-FL 12.5 (`eid 98` absent) and modern FL 12.5–26.2 (`eid 98`
                            // closing each slot) start each populated effect slot at `PluginName`
                            // (`eid 201`), with slot index confirmed by `eid 212` / `eid 98`.
                            let ins = &mut self.mixer.inserts[insert_idx];
                            let new_vec_idx = ins.slots.len();
                            let mut slot = MixerSlot::new(new_vec_idx as u16);
                            slot.plugin.set_name_in_place(name);
                            ins.slots.push(slot);
                            if self.mixer_post_slot_98 {
                                self.pending_mixer_slot = Some(new_vec_idx);
                            }
                            self.section = ActiveSection::MixerInsert {
                                insert_idx,
                                slot_idx: Some(new_vec_idx),
                            };
                        }
                        _ => {
                            self.pending_plugin_name = Some(name);
                        }
                    }
                }
            }
            KnownEvent::PluginData => {
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    match self.section {
                        ActiveSection::Channel(ci) => {
                            if let Some(ch) = self.channels.get_mut(ci) {
                                if ch.plugin.name.is_empty() {
                                    if let Some(pending) = self.pending_plugin_name.take() {
                                        ch.plugin.name = pending;
                                        ch.plugin.kind =
                                            PluginState::classify_name(&ch.plugin.name);
                                    }
                                }
                                ch.plugin.set_state_in_place(Arc::clone(arc));
                            }
                        }
                        ActiveSection::MixerInsert {
                            insert_idx,
                            slot_idx: Some(si),
                        } => {
                            if let Some(slot) = self
                                .mixer
                                .inserts
                                .get_mut(insert_idx)
                                .and_then(|ins| ins.slots.get_mut(si))
                            {
                                if slot.plugin.name.is_empty() {
                                    if let Some(pending) = self.pending_plugin_name.take() {
                                        slot.plugin.name = pending;
                                        slot.plugin.kind =
                                            PluginState::classify_name(&slot.plugin.name);
                                    }
                                }
                                slot.plugin.set_state_in_place(Arc::clone(arc));
                            }
                        }
                        _ => {}
                    }
                }
            }
            KnownEvent::WindowPositions => {
                if let Some(b) = ev.payload.as_bytes() {
                    let threaded_smart = b
                        .get(16)
                        .map(|&flags| ((flags & 0x40) != 0, (flags & 0x20) != 0));
                    match self.section {
                        ActiveSection::Channel(ci) => {
                            if let (Some(ch), Some((threaded, smart_disable))) =
                                (self.channels.get_mut(ci), threaded_smart)
                            {
                                ch.plugin.cpu_threaded = Some(threaded);
                                ch.plugin.cpu_smart_disable = Some(smart_disable);
                            }
                        }
                        ActiveSection::MixerInsert {
                            insert_idx,
                            slot_idx: Some(si),
                        } => {
                            if let Some(slot) = self
                                .mixer
                                .inserts
                                .get_mut(insert_idx)
                                .and_then(|ins| ins.slots.get_mut(si))
                            {
                                if (self.mixer_post_slot_98 || !self.saw_mixer_slot_index)
                                    && b.len() >= 8
                                {
                                    let win_insert =
                                        u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
                                    let win_slot = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
                                    if win_insert == insert_idx && win_slot < 64 {
                                        slot.index = win_slot as u16;
                                    }
                                }
                                if let Some((threaded, smart_disable)) = threaded_smart {
                                    slot.plugin.cpu_threaded = Some(threaded);
                                    slot.plugin.cpu_smart_disable = Some(smart_disable);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            KnownEvent::ChannelColor => {
                if let Some(raw) = ev.payload.as_u32() {
                    let color = RgbColor::from_fl_u32(raw);
                    match self.section {
                        ActiveSection::Channel(ci) => {
                            if let Some(ch) = self.channels.get_mut(ci) {
                                ch.color = Some(color);
                            }
                        }
                        ActiveSection::MixerInsert {
                            insert_idx,
                            slot_idx: Some(si),
                        } => {
                            if let Some(slot) = self
                                .mixer
                                .inserts
                                .get_mut(insert_idx)
                                .and_then(|ins| ins.slots.get_mut(si))
                            {
                                slot.color = Some(color);
                            }
                        }
                        _ => {}
                    }
                }
            }
            KnownEvent::ObjectIcon => {
                if let Some(icon) = ev.payload.as_u32() {
                    match self.section {
                        ActiveSection::Channel(ci) => {
                            if let Some(ch) = self.channels.get_mut(ci) {
                                ch.icon = Some(icon);
                            }
                        }
                        ActiveSection::MixerInsert {
                            insert_idx,
                            slot_idx: Some(si),
                        } => {
                            if let Some(slot) = self
                                .mixer
                                .inserts
                                .get_mut(insert_idx)
                                .and_then(|ins| ins.slots.get_mut(si))
                            {
                                slot.icon = Some(icon);
                            }
                        }
                        ActiveSection::MixerInsert {
                            insert_idx,
                            slot_idx: None,
                        } => {
                            if let Some(ins) = self.mixer.inserts.get_mut(insert_idx) {
                                ins.icon = Some(icon);
                            }
                        }
                        _ => {}
                    }
                }
            }

            // Channel-scoped events
            KnownEvent::ChannelType => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.channel_type = ChannelType::from_u8(v as u8);
                    }
                }
            }
            KnownEvent::ChannelEnabled => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.enabled = v != 0;
                    }
                }
            }
            KnownEvent::ChannelZipped => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.zipped = v != 0;
                    }
                }
            }
            KnownEvent::ChannelSamplerFlags => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.sampler_flags = Some(v);
                    }
                }
            }
            KnownEvent::ChannelLayerFlags => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.layer_flags = Some(v);
                    }
                }
            }
            KnownEvent::ChannelFxDelayFlag => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.truncate_swing = Some(v != 0);
                    }
                }
            }
            KnownEvent::ChannelClipUseLoopPoints => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.custom_color = Some(v != 0);
                    }
                }
            }
            KnownEvent::ChannelTargetMixerTrack => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.mixer_track = Some(v as u16);
                    }
                }
            }
            KnownEvent::ChannelVolumeWord => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        if ch.raw_volume.is_none() {
                            let w = v as u16;
                            ch.raw_volume = Some(w);
                            ch.volume = Some((f32::from(w) / 12800.0).clamp(0.0, 2.0));
                        }
                    }
                }
            }
            KnownEvent::ChannelLockedOrVolByte => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.locked = v != 0;
                    }
                }
            }
            KnownEvent::ChannelPanWord => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        if ch.raw_pan.is_none() {
                            let w = v as u16;
                            ch.raw_pan = Some(w);
                            ch.pan = Some(((f32::from(w) - 6400.0) / 6400.0).clamp(-1.0, 1.0));
                        }
                    }
                }
            }
            KnownEvent::ChannelPan => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        if self.profile.mixer_place_base == 0x2000 {
                            if ch.mixer_track.is_none() {
                                let signed = (v as u8) as i8;
                                if signed >= 0 {
                                    ch.mixer_track = Some(signed as u16);
                                }
                            }
                        } else if ch.raw_pan.is_none() {
                            let w = v as u16;
                            ch.raw_pan = Some(w);
                            ch.pan = Some((f32::from(w) - 64.0) / 64.0);
                        }
                    }
                }
            }
            KnownEvent::ChannelPitchWord => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        if ch.raw_pitch.is_none() {
                            ch.raw_pitch = Some(v as u16 as i16);
                        }
                    }
                }
            }
            KnownEvent::ChannelRootNote => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.root_note = Some(v.min(127) as u8);
                    }
                }
            }
            KnownEvent::ChannelFineTuneCents => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.fine_tune_cents = Some(v as i32);
                    }
                }
            }
            KnownEvent::ChannelTimeShift => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.time_shift = Some(v as u16);
                    }
                }
            }
            KnownEvent::ChannelShift => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.swing_share = Some(v as u16);
                    }
                }
            }
            KnownEvent::ChannelLayerChild => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.layer_children.push(v as u16);
                    }
                }
            }
            KnownEvent::ChannelGroupIndex => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.group_index = Some(v);
                        ch.pitch_range = Some(v);
                    }
                }
            }
            KnownEvent::ChannelCutGroups => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    self.pending_cut_groups = Some(v);
                    if let Some(ch) = self.channels.get_mut(ci) {
                        if let Some(ref mut poly) = ch.polyphony {
                            poly.cut_group = Some((v & 0xFFFF) as u16);
                            poly.cut_by = Some((v >> 16) as u16);
                        }
                    }
                }
            }
            KnownEvent::SampleFileName => {
                if let Some(b) = ev.payload.as_bytes() {
                    let path = self.decode_text(b, ev.offset, ev.id);
                    if let ActiveSection::Channel(ci) = self.section {
                        if let Some(ch) = self.channels.get_mut(ci) {
                            ch.sample = Some(SampleReference::new(ch.index, path));
                        }
                    }
                }
            }
            KnownEvent::ChannelParams => {
                if let (ActiveSection::Channel(ci), Some(arc)) =
                    (self.section, ev.payload.as_arc_bytes())
                {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.params = Some(ChannelParams::from_bytes(arc));
                        ch.raw_params = Some(Arc::clone(arc));
                    }
                }
            }
            KnownEvent::ChannelEcho => {
                if let (ActiveSection::Channel(ci), Some(arc)) =
                    (self.section, ev.payload.as_arc_bytes())
                {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.echo = ChannelEcho::from_bytes(arc);
                        ch.raw_polyphony = Some(Arc::clone(arc));
                    }
                }
            }
            KnownEvent::ChannelEchoMod => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        if let Some(ref mut echo) = ch.echo {
                            echo.mod_y = Some((v & 0xFFFF) as u16);
                            echo.mod_x = Some((v >> 16) as u16);
                        }
                    }
                }
            }
            KnownEvent::ChannelLevels => {
                if let (ActiveSection::Channel(ci), Some(arc)) =
                    (self.section, ev.payload.as_arc_bytes())
                {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        if arc.len() >= 12 {
                            let pan_i = i32::from_le_bytes([arc[0], arc[1], arc[2], arc[3]]);
                            let vol_i = i32::from_le_bytes([arc[4], arc[5], arc[6], arc[7]]);
                            let pitch_i = i32::from_le_bytes([arc[8], arc[9], arc[10], arc[11]]);
                            ch.raw_pan = Some(pan_i.clamp(0, u16::MAX as i32) as u16);
                            ch.pan = Some(((pan_i as f32 - 6400.0) / 6400.0).clamp(-1.0, 1.0));
                            ch.raw_volume = Some(vol_i.clamp(0, u16::MAX as i32) as u16);
                            ch.volume = Some((vol_i as f32 / 12800.0).clamp(0.0, 2.0));
                            ch.raw_pitch =
                                Some(pitch_i.clamp(i16::MIN as i32, i16::MAX as i32) as i16);
                        }
                        ch.raw_levels = Some(Arc::clone(arc));
                    }
                }
            }
            KnownEvent::ChannelPolyphony => {
                if let (ActiveSection::Channel(ci), Some(arc)) =
                    (self.section, ev.payload.as_arc_bytes())
                {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        if arc.len() >= 9 {
                            let cut_raw = self.pending_cut_groups;
                            ch.polyphony = Some(ChannelPolyphony {
                                max_voices: u32::from_le_bytes([arc[0], arc[1], arc[2], arc[3]]),
                                slide_time: u32::from_le_bytes([arc[4], arc[5], arc[6], arc[7]]),
                                flags: arc[8],
                                cut_group: cut_raw.map(|v| (v & 0xFFFF) as u16),
                                cut_by: cut_raw.map(|v| (v >> 16) as u16),
                            });
                        }
                        ch.raw_filter = Some(Arc::clone(arc));
                    }
                }
            }
            KnownEvent::ChannelEnvelope => {
                if let (ActiveSection::Channel(ci), Some(arc)) =
                    (self.section, ev.payload.as_arc_bytes())
                {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.envelopes
                            .push(ChannelEnvelope::from_arc(Arc::clone(arc)));
                        ch.raw_envelopes.push(Arc::clone(arc));
                    }
                }
            }
            KnownEvent::ChannelTracking => {
                if let (ActiveSection::Channel(ci), Some(b)) = (self.section, ev.payload.as_bytes())
                {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        if let Some(trk) = ChannelTracking::from_bytes(b) {
                            if ch.tracking_volume.is_none() {
                                ch.tracking_volume = Some(trk);
                            } else {
                                ch.tracking_key = Some(trk);
                            }
                        }
                    }
                }
            }
            KnownEvent::ChannelAdjust => {
                if let (ActiveSection::Channel(ci), Some(b)) = (self.section, ev.payload.as_bytes())
                {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.adjust = ChannelAdjust::from_bytes(b);
                    }
                }
            }
            KnownEvent::ChannelLoopPoints => {
                if let (ActiveSection::Channel(ci), Some(b)) = (self.section, ev.payload.as_bytes())
                {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        if b.len() >= 20 {
                            let start = i64::from_le_bytes([
                                b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11],
                            ]);
                            let end = i64::from_le_bytes([
                                b[12], b[13], b[14], b[15], b[16], b[17], b[18], b[19],
                            ]);
                            ch.loop_points_i64 = Some((start, end));
                        } else if b.len() >= 8 {
                            let start = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                            let end = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
                            ch.loop_points = Some((start, end));
                            ch.loop_points_i64 = Some((i64::from(start), i64::from(end)));
                        }
                    }
                }
            }

            // Pattern-scoped events
            KnownEvent::PatternName => {
                if let (ActiveSection::Pattern(pi), Some(b)) = (self.section, ev.payload.as_bytes())
                {
                    let name = self.decode_text(b, ev.offset, ev.id);
                    if let Some(pat) = self.patterns.get_mut(pi) {
                        pat.name = name;
                    }
                }
            }
            KnownEvent::PatternColor => {
                if let (ActiveSection::Pattern(pi), Some(raw)) = (self.section, ev.payload.as_u32())
                {
                    if let Some(pat) = self.patterns.get_mut(pi) {
                        pat.color = Some(RgbColor::from_fl_u32(raw));
                    }
                }
            }
            KnownEvent::PatternLength => {
                if let (ActiveSection::Pattern(pi), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(pat) = self.patterns.get_mut(pi) {
                        pat.length = (v != 0).then_some(v);
                    }
                }
            }
            KnownEvent::PatternLoopChannel => {
                if let (ActiveSection::Pattern(_), Some(v)) = (self.section, ev.payload.as_u32()) {
                    self.pending_loop_channel = Some(v as u16);
                }
            }
            KnownEvent::PatternLoopSteps => {
                if let (ActiveSection::Pattern(pi), Some(steps)) =
                    (self.section, ev.payload.as_u32())
                {
                    if let Some(ch) = self.pending_loop_channel.take() {
                        if let Some(pat) = self.patterns.get_mut(pi) {
                            pat.channel_loops.push((ch, steps));
                        }
                    }
                }
            }
            KnownEvent::PatternLoopType => {
                if let (ActiveSection::Pattern(pi), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(pat) = self.patterns.get_mut(pi) {
                        pat.loop_mode = Some(v);
                    }
                }
            }
            KnownEvent::PatternLoopOff => {
                if let (ActiveSection::Pattern(pi), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if v != 0 {
                        if let Some(pat) = self.patterns.get_mut(pi) {
                            if pat.loop_mode.is_none() {
                                pat.loop_mode = Some(1);
                            }
                        }
                    }
                }
            }
            KnownEvent::PatternNotes => {
                if let (ActiveSection::Pattern(pi), Some(b)) = (self.section, ev.payload.as_bytes())
                {
                    let (notes, remainder, truncated) =
                        parse_pattern_notes(b, self.limits.max_records_per_event);
                    if remainder != 0 {
                        self.diagnostics.push(Diagnostic {
                            severity: Severity::Warning,
                            code: DiagnosticCode::PartialRecordRemainder,
                            offset: Some(ev.offset),
                            event_id: Some(ev.id),
                            context: self.current_context(),
                            message: format!(
                                "Pattern notes payload ({} bytes) has {remainder} trailing byte(s) not aligned to 24B",
                                b.len()
                            ),
                        });
                    }
                    if truncated {
                        self.diagnostics.push(Diagnostic {
                            severity: Severity::Warning,
                            code: DiagnosticCode::RecordLimitTruncated,
                            offset: Some(ev.offset),
                            event_id: Some(ev.id),
                            context: self.current_context(),
                            message: "Pattern notes exceeded max_records_per_event limit"
                                .to_string(),
                        });
                    }
                    if let Some(pat) = self.patterns.get_mut(pi) {
                        if pat.notes.is_empty() {
                            pat.notes = notes;
                        } else {
                            pat.notes.extend(notes);
                        }
                    }
                }
            }
            KnownEvent::PatternControllers => {
                if let (ActiveSection::Pattern(pi), Some(arc)) =
                    (self.section, ev.payload.as_arc_bytes())
                {
                    let (ctrls, remainder, truncated) =
                        parse_pattern_controllers(arc, self.limits.max_records_per_event);
                    if remainder != 0 {
                        self.diagnostics.push(Diagnostic {
                            severity: Severity::Warning,
                            code: DiagnosticCode::PartialRecordRemainder,
                            offset: Some(ev.offset),
                            event_id: Some(ev.id),
                            context: self.current_context(),
                            message: format!(
                                "Pattern controllers payload ({} bytes) has {remainder} trailing byte(s)",
                                arc.len()
                            ),
                        });
                    }
                    if truncated {
                        self.diagnostics.push(Diagnostic {
                            severity: Severity::Warning,
                            code: DiagnosticCode::RecordLimitTruncated,
                            offset: Some(ev.offset),
                            event_id: Some(ev.id),
                            context: self.current_context(),
                            message: "Pattern controllers exceeded max_records_per_event limit"
                                .to_string(),
                        });
                    }
                    if let Some(pat) = self.patterns.get_mut(pi) {
                        if pat.controllers.is_empty() {
                            pat.controllers = ctrls;
                        } else {
                            pat.controllers.extend(ctrls);
                        }
                        pat.raw_controllers = Some(Arc::clone(arc));
                    }
                }
            }

            // Arrangement / Playlist events
            KnownEvent::ArrangementName => {
                if let Some(b) = ev.payload.as_bytes() {
                    let name = self.decode_text(b, ev.offset, ev.id);
                    let arr_idx = match self.section {
                        ActiveSection::Arrangement(ai) => ai,
                        _ => self.ensure_primary_arrangement(),
                    };
                    if let Some(arr) = self.arrangements.get_mut(arr_idx) {
                        arr.name = name;
                    }
                }
            }
            KnownEvent::PlaylistItems => {
                if let Some(b) = ev.payload.as_bytes() {
                    let arr_idx = match self.section {
                        ActiveSection::Arrangement(ai) => ai,
                        _ => self.ensure_primary_arrangement(),
                    };
                    let (items, remainder, truncated) = parse_playlist_items(
                        b,
                        self.profile.playlist_item_layout,
                        self.profile.default_playlist_tracks,
                        self.limits.max_records_per_event,
                    );
                    if remainder != 0 {
                        self.diagnostics.push(Diagnostic {
                            severity: Severity::Warning,
                            code: DiagnosticCode::PartialRecordRemainder,
                            offset: Some(ev.offset),
                            event_id: Some(ev.id),
                            context: DiagnosticContext::Arrangement(arr_idx),
                            message: format!(
                                "PlaylistItems ({} bytes) has {remainder} trailing byte(s) not divisible by {}B record layout",
                                b.len(),
                                self.profile.playlist_item_layout.byte_len()
                            ),
                        });
                    }
                    if truncated {
                        self.diagnostics.push(Diagnostic {
                            severity: Severity::Warning,
                            code: DiagnosticCode::RecordLimitTruncated,
                            offset: Some(ev.offset),
                            event_id: Some(ev.id),
                            context: DiagnosticContext::Arrangement(arr_idx),
                            message: "PlaylistItems exceeded max_records_per_event limit"
                                .to_string(),
                        });
                    }
                    if let Some(arr) = self.arrangements.get_mut(arr_idx) {
                        if arr.items.is_empty() {
                            arr.items = items;
                        } else {
                            arr.items.extend(items);
                        }
                    }
                }
            }
            KnownEvent::PlaylistTrackInfo => {
                self.flush_pending_marker(String::new());
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    let arr_idx = match self.section {
                        ActiveSection::Arrangement(ai) => ai,
                        _ => self.ensure_primary_arrangement(),
                    };
                    let track = PlaylistTrack::from_raw(Arc::clone(arc));
                    if let Some(arr) = self.arrangements.get_mut(arr_idx) {
                        if arr.tracks.is_empty() {
                            arr.tracks
                                .reserve(self.profile.default_playlist_tracks.min(512));
                        }
                        arr.tracks.push(track);
                    }
                }
            }
            KnownEvent::PlaylistTrackLegacyName => {
                if let Some(b) = ev.payload.as_bytes() {
                    let name = self.decode_text(b, ev.offset, ev.id);
                    let arr_idx = match self.section {
                        ActiveSection::Arrangement(ai) => ai,
                        _ => self.ensure_primary_arrangement(),
                    };
                    if let Some(track) = self
                        .arrangements
                        .get_mut(arr_idx)
                        .and_then(|arr| arr.tracks.last_mut())
                    {
                        track.name = Some(name);
                    }
                }
            }
            KnownEvent::PlaylistTrackLocked => {
                if let Some(v) = ev.payload.as_u32() {
                    let arr_idx = match self.section {
                        ActiveSection::Arrangement(ai) => ai,
                        _ => self.ensure_primary_arrangement(),
                    };
                    if let Some(track) = self
                        .arrangements
                        .get_mut(arr_idx)
                        .and_then(|arr| arr.tracks.last_mut())
                    {
                        track.locked_flag = Some(v as u8);
                    }
                }
            }

            // Time and Key Markers
            KnownEvent::TimeMarkerAction => {
                if let Some(raw) = ev.payload.as_u32() {
                    self.flush_pending_marker(String::new());
                    let action = TimeMarkerAction::from_u8((raw >> 24) as u8);
                    let position = raw & 0x00FF_FFFF;
                    self.pending_marker = Some(PendingMarker {
                        position,
                        action,
                        numerator: None,
                        denominator: None,
                        root_note: None,
                        scale_mask: None,
                        scale_index: None,
                        marker_flag: None,
                        scope: self.section,
                    });
                }
            }
            KnownEvent::TimeMarkerNumerator => {
                if let (Some(pm), Some(v)) = (&mut self.pending_marker, ev.payload.as_u32()) {
                    pm.numerator = Some(v as u8);
                }
            }
            KnownEvent::TimeMarkerDenominator => {
                if let (Some(pm), Some(v)) = (&mut self.pending_marker, ev.payload.as_u32()) {
                    pm.denominator = Some(v as u8);
                }
            }
            KnownEvent::MarkerFlag => {
                if let (Some(pm), Some(v)) = (&mut self.pending_marker, ev.payload.as_u32()) {
                    pm.marker_flag = Some(v as u8);
                }
            }
            KnownEvent::MarkerRoot => {
                if let (Some(pm), Some(v)) = (&mut self.pending_marker, ev.payload.as_u32()) {
                    pm.root_note = Some(v as u8);
                }
            }
            KnownEvent::MarkerScale => {
                if let (Some(pm), Some(v)) = (&mut self.pending_marker, ev.payload.as_u32()) {
                    pm.scale_mask = Some(v as u16);
                }
            }
            KnownEvent::MarkerScaleIndex => {
                if let (Some(pm), Some(v)) = (&mut self.pending_marker, ev.payload.as_u32()) {
                    pm.scale_index = Some(v as i32);
                }
            }
            KnownEvent::TimeMarkerName => {
                if let Some(b) = ev.payload.as_bytes() {
                    let name = self.decode_text(b, ev.offset, ev.id);
                    self.flush_pending_marker(name);
                }
            }

            // Mixer insert properties
            KnownEvent::MixerInsertName => {
                if let (ActiveSection::MixerInsert { insert_idx, .. }, Some(b)) =
                    (self.section, ev.payload.as_bytes())
                {
                    let name = self.decode_text(b, ev.offset, ev.id);
                    if let Some(ins) = self.mixer.inserts.get_mut(insert_idx) {
                        ins.name = Some(name);
                    }
                }
            }
            KnownEvent::MixerInsertColor => {
                if let (ActiveSection::MixerInsert { insert_idx, .. }, Some(raw)) =
                    (self.section, ev.payload.as_u32())
                {
                    if let Some(ins) = self.mixer.inserts.get_mut(insert_idx) {
                        ins.color = Some(RgbColor::from_fl_u32(raw));
                    }
                }
            }
            KnownEvent::MixerInsertIcon => {
                if let (ActiveSection::MixerInsert { insert_idx, .. }, Some(raw)) =
                    (self.section, ev.payload.as_u32())
                {
                    if let Some(ins) = self.mixer.inserts.get_mut(insert_idx) {
                        ins.icon = Some(raw);
                    }
                }
            }
            KnownEvent::MixerInsertInput => {
                if let (ActiveSection::MixerInsert { insert_idx, .. }, Some(raw)) =
                    (self.section, ev.payload.as_u32())
                {
                    let signed = raw as i32;
                    if let Some(ins) = self.mixer.inserts.get_mut(insert_idx) {
                        ins.input = (signed >= 0).then_some(signed);
                    }
                }
            }
            KnownEvent::MixerInsertOutput => {
                if let (ActiveSection::MixerInsert { insert_idx, .. }, Some(raw)) =
                    (self.section, ev.payload.as_u32())
                {
                    let signed = raw as i32;
                    if let Some(ins) = self.mixer.inserts.get_mut(insert_idx) {
                        ins.output = (signed >= 0).then_some(signed);
                    }
                }
            }
            KnownEvent::MixerInsertRecSource => {
                if let (ActiveSection::MixerInsert { insert_idx, .. }, Some(raw)) =
                    (self.section, ev.payload.as_u32())
                {
                    if let Some(ins) = self.mixer.inserts.get_mut(insert_idx) {
                        ins.rec_source = Some(raw as i32);
                    }
                }
            }
            KnownEvent::MixerInsertMonitor => {
                if let (ActiveSection::MixerInsert { insert_idx, .. }, Some(raw)) =
                    (self.section, ev.payload.as_u32())
                {
                    if let Some(ins) = self.mixer.inserts.get_mut(insert_idx) {
                        ins.monitor_mode = Some(raw as i32);
                    }
                }
            }
            KnownEvent::MixerInsertFlags => {
                if let (ActiveSection::MixerInsert { insert_idx, .. }, Some(v)) =
                    (self.section, ev.payload.as_u32())
                {
                    if let Some(ins) = self.mixer.inserts.get_mut(insert_idx) {
                        ins.flags_byte = Some(v as u8);
                    }
                }
            }
            KnownEvent::MixerInsertRouteToMaster => {
                if let (ActiveSection::MixerInsert { insert_idx, .. }, Some(v)) =
                    (self.section, ev.payload.as_u32())
                {
                    if let Some(ins) = self.mixer.inserts.get_mut(insert_idx) {
                        ins.route_to_master = Some(v != 0);
                    }
                }
            }
            KnownEvent::MixerParams => {
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    let (records, remainder) =
                        parse_mixer_param_records(arc, self.limits.max_records_per_event);
                    if remainder != 0 {
                        self.diagnostics.push(Diagnostic {
                            severity: Severity::Warning,
                            code: DiagnosticCode::PartialRecordRemainder,
                            offset: Some(ev.offset),
                            event_id: Some(ev.id),
                            context: DiagnosticContext::Mixer {
                                insert: 0,
                                slot: None,
                            },
                            message: format!(
                                "MixerParams ({} bytes) has {remainder} trailing byte(s)",
                                arc.len()
                            ),
                        });
                    }
                    if let Some(main_vol) = apply_mixer_param_records(
                        &mut self.mixer,
                        &records,
                        self.profile.mixer_place_base,
                    ) {
                        self.info.master_volume_raw = Some(main_vol);
                    }
                    if self.mixer.raw_param_records.is_empty() {
                        self.mixer.raw_param_records = records;
                    } else {
                        self.mixer.raw_param_records.extend(records);
                    }
                }
            }

            // Automation & Links
            KnownEvent::AutomationData => {
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    let (ch_idx, ch_name) = match self.section {
                        ActiveSection::Channel(ci) => self
                            .channels
                            .get(ci)
                            .map(|c| (c.index, c.name().to_string()))
                            .unwrap_or((ci as u16, String::new())),
                        _ => (0, String::new()),
                    };
                    let (declared_points, points, remainder) =
                        parse_automation_data(arc, self.limits.max_records_per_event);
                    if remainder != 0 && arc.len() >= crate::automation::AUTOMATION_HEADER_BYTES {
                        self.diagnostics.push(Diagnostic {
                            severity: Severity::Warning,
                            code: DiagnosticCode::PartialRecordRemainder,
                            offset: Some(ev.offset),
                            event_id: Some(ev.id),
                            context: DiagnosticContext::Automation,
                            message: format!(
                                "AutomationData payload ({} bytes) has {remainder} trailing byte(s)",
                                arc.len()
                            ),
                        });
                    }
                    let lfo = parse_automation_lfo(arc, points.len());
                    self.automations.push(AutomationClip {
                        channel_index: ch_idx,
                        name: ch_name,
                        declared_points,
                        points,
                        lfo,
                        raw_targets: Vec::new(),
                        targets: Vec::new(),
                        raw_data: Arc::clone(arc),
                    });
                }
            }
            KnownEvent::AutomationLink => {
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    if let Some(link) = AutomationLink::from_arc_with_base(
                        Arc::clone(arc),
                        self.profile.mixer_place_base,
                    ) {
                        self.automation_links.push(link);
                    }
                }
            }
            KnownEvent::LinkFormula => {
                if let Some(b) = ev.payload.as_bytes() {
                    let formula = self.decode_text(b, ev.offset, ev.id);
                    if let Some(last) = self.automation_links.last_mut() {
                        last.formula = Some(formula);
                    }
                }
            }
            KnownEvent::RemoteControllerLink => {
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    self.remote_links
                        .push(RemoteControllerLink::from_arc_with_base(
                            Arc::clone(arc),
                            self.profile.mixer_place_base,
                        ));
                }
            }
            KnownEvent::InitControlValues => {
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    let (entries, remainder) = parse_init_controls_with_base(
                        arc,
                        self.limits.max_records_per_event,
                        self.profile.mixer_place_base,
                    );
                    if remainder != 0 {
                        self.diagnostics.push(Diagnostic {
                            severity: Severity::Warning,
                            code: DiagnosticCode::PartialRecordRemainder,
                            offset: Some(ev.offset),
                            event_id: Some(ev.id),
                            context: DiagnosticContext::Project,
                            message: format!(
                                "InitControlValues ({} bytes) has {remainder} trailing byte(s)",
                                arc.len()
                            ),
                        });
                    }
                    if self.init_controls.is_empty() {
                        self.init_controls = entries;
                    } else {
                        self.init_controls.extend(entries);
                    }
                }
            }

            // Preserved known events whose internal bytes remain opaque/aux metadata
            KnownEvent::ChannelMixFlag
            | KnownEvent::RegisteredFlag
            | KnownEvent::ChannelResonance
            | KnownEvent::ChannelCutoff
            | KnownEvent::ChannelFxSlot
            | KnownEvent::ChannelDelayPitch
            | KnownEvent::ChannelDelayFeedback
            | KnownEvent::ChannelDelayMod
            | KnownEvent::ChannelDelayPan
            | KnownEvent::ChannelCutoffWord
            | KnownEvent::ChannelResonanceWord
            | KnownEvent::ChannelDelayTime
            | KnownEvent::WindowLayoutId
            | KnownEvent::ChannelSampleRange
            | KnownEvent::ProjectHeaderFlag
            | KnownEvent::MixerInsertSlotCount
            | KnownEvent::PatternStep
            | KnownEvent::Event172Extended
            | KnownEvent::FileEnd => {}
        }
    }
}

fn detect_mixer_eid98_post_slot(events: &[RawEvent]) -> bool {
    let mut in_insert = false;
    let mut seen_98 = false;
    let mut has_any_98 = false;
    let mut saw_201_before_98 = false;
    let mut prev_98: Option<u16> = None;
    let mut pending_201 = false;
    for ev in events {
        match ev.id {
            236 => {
                in_insert = true;
                seen_98 = false;
                prev_98 = None;
                pending_201 = false;
            }
            98 if in_insert => {
                has_any_98 = true;
                if pending_201 && !seen_98 {
                    return true;
                }
                seen_98 = true;
                pending_201 = false;
                prev_98 = ev.payload.as_u32().map(|v| v as u16);
            }
            201 if in_insert => {
                if !seen_98 {
                    saw_201_before_98 = true;
                }
                pending_201 = true;
            }
            212 if in_insert && pending_201 => {
                if let (Some(p98), Some(b)) = (prev_98, ev.payload.as_bytes()) {
                    if b.len() >= 8 {
                        let win_slot = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as u16;
                        if win_slot != p98 {
                            return true;
                        }
                    }
                }
            }
            235 | 165 | 166 | 49 | 154 | 147 | 42 | 204 | 149 | 95 => {
                in_insert = false;
            }
            _ => {}
        }
    }
    has_any_98 && saw_201_before_98
}
