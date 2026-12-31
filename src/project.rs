//! High-level `Project` model, options, and semantic interpreter over raw FLP events.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use crate::automation::{
    parse_automation_data, parse_init_controls, AutomationClip, InitControlEntry,
    RemoteControllerLink,
};
use crate::channels::{Channel, ChannelType, RgbColor};
use crate::container::{FlHeader, FlpContainer, ParseLimits};
use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticContext, Severity};
use crate::error::Result;
use crate::events::{parse_event_stream, KnownEvent, RawEvent};
use crate::mixer::{parse_mixer_param_flags, parse_routing_targets, Mixer, MixerInsert, MixerSlot};
use crate::patterns::{parse_pattern_controllers, parse_pattern_notes, Pattern};
use crate::playlist::{parse_playlist_items, Arrangement, PlaylistTrack};
use crate::plugins::PluginState;
use crate::reader::{decode_ansi_string, decode_flp_string, StringEncoding};
use crate::samples::SampleReference;
use crate::versions::{
    compatibility_matrix, CompatibilityEntry, FlVersion, FormatProfile, VersionSeries,
};

/// Options controlling parsing limits and diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ParseOptions {
    /// Safety limits applied to file, chunk, event, and record sizes.
    pub limits: ParseLimits,
    /// Optional explicit FL Studio version override when event `199` is absent or malformed.
    pub version_override: Option<FlVersion>,
}

/// Time signature representation (`numerator / denominator`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TimeSignature {
    /// Numerator (beats per bar, e.g., `4`).
    pub numerator: u8,
    /// Denominator (beat unit, e.g., `4`).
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

/// Action kind encoded in the upper byte of a time marker (`eid 148`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum TimeMarkerAction {
    /// `0` — Standard section/marker label.
    None,
    /// `1` — Jump to marker.
    Jump,
    /// `2` — Loop marker.
    Loop,
    /// `3` — Pause playback.
    Pause,
    /// `4` — Skip marker.
    Skip,
    /// `5` — Start marker.
    Start,
    /// `6` — Punch in.
    PunchIn,
    /// `7` — Punch out.
    PunchOut,
    /// `8` — Time signature change (`33` / `34`).
    TimeSignature,
    /// `9` — Song start.
    SongStart,
    /// Other raw action byte.
    Unknown(u8),
}

impl TimeMarkerAction {
    /// Maps raw action byte from `eid 148 >> 24`.
    pub const fn from_u8(val: u8) -> Self {
        match val {
            0 => Self::None,
            1 => Self::Jump,
            2 => Self::Loop,
            3 => Self::Pause,
            4 => Self::Skip,
            5 => Self::Start,
            6 => Self::PunchIn,
            7 => Self::PunchOut,
            8 => Self::TimeSignature,
            9 => Self::SongStart,
            other => Self::Unknown(other),
        }
    }
}

/// A timeline marker or time signature change (`eid 148` + `33` + `34` + `205`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TimeMarker {
    /// Marker position in ticks (`raw_148 & 0x00FF_FFFF`).
    pub position: u32,
    /// Marker action (`raw_148 >> 24`).
    pub action: TimeMarkerAction,
    /// Marker label (`eid 205`).
    pub name: String,
    /// Numerator when `action == TimeMarkerAction::TimeSignature` (`eid 33`).
    pub numerator: Option<u8>,
    /// Denominator when `action == TimeMarkerAction::TimeSignature` (`eid 34`).
    pub denominator: Option<u8>,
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
    /// Currently selected pattern index (`eid 67`).
    pub current_pattern: Option<u16>,
    /// Currently active arrangement index (`eid 36`).
    pub current_arrangement: Option<u16>,
    /// Loop/Song mode active flag (`eid 9`).
    pub loop_active: bool,
    /// Show info dialog on load (`eid 10`).
    pub show_info: bool,
    /// Global shuffle amount (`eid 11`).
    pub shuffle: u8,
    /// Main pitch offset in cents (`eid 12`).
    pub main_pitch: Option<i8>,
    /// Master volume word (`eid 80`).
    pub master_volume_raw: Option<u16>,
    /// Play truncated notes in clips (`eid 35`).
    pub play_truncated_notes: Option<bool>,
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
    /// Timeline markers and time signature changes.
    pub markers: Vec<TimeMarker>,
    /// Mixer state (inserts, effect slots, and routing).
    pub mixer: Mixer,
    /// Automation clip curves (`eid 234`).
    pub automations: Vec<AutomationClip>,
    /// Remote parameter links (`eid 226`).
    pub remote_links: Vec<RemoteControllerLink>,
    /// Initialized parameter entries (`eid 225`).
    pub init_controls: Vec<InitControlEntry>,
    /// Complete ordered list of raw FLP events from `FLdt`.
    pub raw_events: Vec<RawEvent>,
    /// Subset of `raw_events` whose event ID is not yet cataloged, with context.
    pub unknown_events: Vec<UnknownEvent>,
    /// Compatibility warnings and notices collected during parsing.
    pub diagnostics: Vec<Diagnostic>,
}

impl Project {
    /// Opens and parses an `.flp` file from disk using default [`ParseOptions`].
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        Self::open_with_options(path, &ParseOptions::default())
    }

    /// Opens and parses an `.flp` file from disk using custom [`ParseOptions`].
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
        Self::parse_with_options(&bytes, options)
    }

    /// Parses an `.flp` project from an in-memory byte slice using default [`ParseOptions`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        Self::parse_with_options(bytes, &ParseOptions::default())
    }

    /// Parses an `.flp` project from an in-memory byte slice using custom [`ParseOptions`].
    pub fn parse_with_options(bytes: &[u8], options: &ParseOptions) -> Result<Self> {
        let container = FlpContainer::parse(bytes, &options.limits)?;
        let stream = parse_event_stream(
            container.data_payload,
            container.data_offset,
            &options.limits,
            options.version_override.as_ref(),
        )?;

        let mut diagnostics = Vec::new();
        if !container.trailing_bytes.is_empty() {
            diagnostics.push(Diagnostic {
                severity: Severity::Warning,
                code: DiagnosticCode::TrailingBytesAfterDataChunk,
                offset: Some(container.data_offset + container.data_payload.len()),
                event_id: None,
                context: DiagnosticContext::Project,
                message: format!(
                    "{} trailing byte(s) found after FLdt chunk",
                    container.trailing_bytes.len()
                ),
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
            container.header,
            stream.detected_version,
            raw_version_string,
            stream.profile,
            options.limits,
            diagnostics,
        );
        Ok(interpreter.interpret(stream.events))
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
    remote_links: Vec<RemoteControllerLink>,
    init_controls: Vec<InitControlEntry>,
    unknown_events: Vec<UnknownEvent>,
    diagnostics: Vec<Diagnostic>,

    section: ActiveSection,
    current_group: Option<String>,
    pending_plugin_name: Option<String>,
    pending_marker: Option<PendingMarker>,
    next_mixer_insert: usize,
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
            tempo_bpm: 140.0, // FL Studio classic default if no tempo event emitted
            ..Default::default()
        };
        Self {
            header,
            version,
            raw_version_string,
            profile,
            limits,
            info,
            channels: Vec::new(),
            patterns: Vec::new(),
            arrangements: Vec::new(),
            markers: Vec::new(),
            mixer: Mixer::default(),
            automations: Vec::new(),
            remote_links: Vec::new(),
            init_controls: Vec::new(),
            unknown_events: Vec::new(),
            diagnostics,
            section: ActiveSection::Project,
            current_group: None,
            pending_plugin_name: None,
            pending_marker: None,
            next_mixer_insert: 0,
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
        while self.mixer.inserts.len() <= idx {
            let next_id = self.mixer.inserts.len();
            self.mixer.inserts.push(MixerInsert::new(next_id));
        }
        idx
    }

    fn interpret(mut self, raw_events: Vec<RawEvent>) -> Project {
        for ev in &raw_events {
            self.process_event(ev);
        }

        // Flush trailing pending time marker if any
        if let Some(m) = self.pending_marker.take() {
            self.markers.push(TimeMarker {
                position: m.position,
                action: m.action,
                name: String::new(),
                numerator: m.numerator,
                denominator: m.denominator,
            });
        }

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
            remote_links: self.remote_links,
            init_controls: self.init_controls,
            raw_events,
            unknown_events: self.unknown_events,
            diagnostics: self.diagnostics,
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

        match known {
            // Section transitions
            KnownEvent::NewChannel => {
                let ch_idx = ev.payload.as_u32().unwrap_or(0) as u16;
                let vec_idx = self.channels.len();
                let mut ch = Channel::new(ch_idx);
                ch.group_name = self.current_group.clone();
                self.channels.push(ch);
                self.pending_plugin_name = None;
                self.section = ActiveSection::Channel(vec_idx);
            }
            KnownEvent::NewPattern => {
                let pat_idx = ev.payload.as_u32().unwrap_or(0) as u16;
                let vec_idx = self.patterns.len();
                self.patterns.push(Pattern::new(pat_idx));
                self.pending_plugin_name = None;
                self.section = ActiveSection::Pattern(vec_idx);
            }
            KnownEvent::NewArrangement => {
                let arr_idx = ev.payload.as_u32().unwrap_or(0) as u16;
                let vec_idx = self.arrangements.len();
                self.arrangements.push(Arrangement::new(arr_idx));
                self.pending_plugin_name = None;
                self.section = ActiveSection::Arrangement(vec_idx);
            }
            KnownEvent::MixerInsertParams => {
                let insert_idx = self.next_mixer_insert;
                self.next_mixer_insert += 1;
                self.ensure_mixer_insert(insert_idx);
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    let flags = parse_mixer_param_flags(arc);
                    let ins = &mut self.mixer.inserts[insert_idx];
                    ins.raw_params = Some(Arc::clone(arc));
                    ins.param_flags = flags;
                }
                self.pending_plugin_name = None;
                self.section = ActiveSection::MixerInsert {
                    insert_idx,
                    slot_idx: None,
                };
            }
            KnownEvent::MixerSlotIndex => {
                let slot_num = ev.payload.as_u32().unwrap_or(0) as u16;
                let insert_idx = match self.section {
                    ActiveSection::MixerInsert { insert_idx, .. } => insert_idx,
                    _ => self.ensure_mixer_insert(self.next_mixer_insert.saturating_sub(1)),
                };
                let ins = &mut self.mixer.inserts[insert_idx];
                let slot_vec_idx =
                    if let Some(pos) = ins.slots.iter().position(|s| s.index == slot_num) {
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
                    let num = v as u8;
                    if let Some(ref mut pm) = self.pending_marker {
                        pm.numerator = Some(num);
                    } else {
                        self.info.time_signature.numerator = num;
                    }
                }
            }
            KnownEvent::TimeSigDenominator => {
                if let Some(v) = ev.payload.as_u32() {
                    let den = v as u8;
                    if let Some(ref mut pm) = self.pending_marker {
                        pm.denominator = Some(den);
                    } else {
                        self.info.time_signature.denominator = den;
                    }
                }
            }
            KnownEvent::CurrentPattern => {
                self.info.current_pattern = ev.payload.as_u32().map(|v| v as u16);
            }
            KnownEvent::CurrentArrangement => {
                self.info.current_arrangement = ev.payload.as_u32().map(|v| v as u16);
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
            KnownEvent::MainPitch => {
                self.info.main_pitch = ev.payload.as_u32().map(|v| v as u8 as i8);
            }
            KnownEvent::MasterVolume => {
                self.info.master_volume_raw = ev.payload.as_u32().map(|v| v as u16);
            }
            KnownEvent::PlayTruncatedNotes => {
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
            KnownEvent::LicenseKey => {
                if let Some(b) = ev.payload.as_bytes() {
                    self.info.license_key = Some(self.decode_text(b, ev.offset, ev.id));
                }
            }
            KnownEvent::ProjectTimestamp => {
                self.info.raw_timestamp = ev.payload.as_arc_bytes().cloned();
            }
            KnownEvent::ChannelGroupName => {
                if let Some(b) = ev.payload.as_bytes() {
                    let name = self.decode_text(b, ev.offset, ev.id);
                    self.current_group = Some(name);
                }
            }
            KnownEvent::MixerCurrentInsert => {
                self.mixer.current_insert = ev.payload.as_u32().map(|v| v as u16);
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
                                ch.plugin =
                                    PluginState::from_raw(Some(name), ch.plugin.state.clone());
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
                                slot.plugin =
                                    PluginState::from_raw(Some(name), slot.plugin.state.clone());
                            }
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
                                let name = if ch.plugin.name.is_empty() {
                                    self.pending_plugin_name.take()
                                } else {
                                    Some(ch.plugin.name.clone())
                                };
                                ch.plugin = PluginState::from_raw(name, Some(Arc::clone(arc)));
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
                                let name = if slot.plugin.name.is_empty() {
                                    self.pending_plugin_name.take()
                                } else {
                                    Some(slot.plugin.name.clone())
                                };
                                slot.plugin = PluginState::from_raw(name, Some(Arc::clone(arc)));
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
            KnownEvent::ChannelIcon => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.icon = Some(v);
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
            KnownEvent::ChannelVolByte => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        if ch.raw_volume.is_none() {
                            let w = v as u16;
                            ch.raw_volume = Some(w);
                            ch.volume = Some(f32::from(w) / 128.0);
                        }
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
                        if ch.raw_pan.is_none() {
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
            KnownEvent::ChannelPitchRange => {
                if let (ActiveSection::Channel(ci), Some(v)) = (self.section, ev.payload.as_u32()) {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.pitch_range = Some(v);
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
                        ch.raw_params = Some(Arc::clone(arc));
                    }
                }
            }
            KnownEvent::ChannelPolyphony => {
                if let (ActiveSection::Channel(ci), Some(arc)) =
                    (self.section, ev.payload.as_arc_bytes())
                {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.raw_polyphony = Some(Arc::clone(arc));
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
            KnownEvent::ChannelFilter => {
                if let (ActiveSection::Channel(ci), Some(arc)) =
                    (self.section, ev.payload.as_arc_bytes())
                {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.raw_filter = Some(Arc::clone(arc));
                    }
                }
            }
            KnownEvent::ChannelEnvelope => {
                if let (ActiveSection::Channel(ci), Some(arc)) =
                    (self.section, ev.payload.as_arc_bytes())
                {
                    if let Some(ch) = self.channels.get_mut(ci) {
                        ch.raw_envelopes.push(Arc::clone(arc));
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
                        pat.notes.extend(notes);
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
                        pat.controllers.extend(ctrls);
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
            KnownEvent::ArrangementSummary => {
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    let arr_idx = match self.section {
                        ActiveSection::Arrangement(ai) => ai,
                        _ => self.ensure_primary_arrangement(),
                    };
                    if let Some(arr) = self.arrangements.get_mut(arr_idx) {
                        arr.raw_summary = Some(Arc::clone(arc));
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
                        arr.items.extend(items);
                    }
                }
            }
            KnownEvent::PlaylistTrackInfo => {
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    let arr_idx = match self.section {
                        ActiveSection::Arrangement(ai) => ai,
                        _ => self.ensure_primary_arrangement(),
                    };
                    let track = PlaylistTrack::from_raw(Arc::clone(arc));
                    if let Some(arr) = self.arrangements.get_mut(arr_idx) {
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

            // Time markers
            KnownEvent::TimeMarkerAction => {
                if let Some(raw) = ev.payload.as_u32() {
                    if let Some(prev) = self.pending_marker.take() {
                        self.markers.push(TimeMarker {
                            position: prev.position,
                            action: prev.action,
                            name: String::new(),
                            numerator: prev.numerator,
                            denominator: prev.denominator,
                        });
                    }
                    let action = TimeMarkerAction::from_u8((raw >> 24) as u8);
                    let position = raw & 0x00FF_FFFF;
                    self.pending_marker = Some(PendingMarker {
                        position,
                        action,
                        numerator: None,
                        denominator: None,
                    });
                }
            }
            KnownEvent::TimeMarkerName => {
                if let Some(b) = ev.payload.as_bytes() {
                    let name = self.decode_text(b, ev.offset, ev.id);
                    if let Some(pm) = self.pending_marker.take() {
                        self.markers.push(TimeMarker {
                            position: pm.position,
                            action: pm.action,
                            name,
                            numerator: pm.numerator,
                            denominator: pm.denominator,
                        });
                    }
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
            KnownEvent::MixerInsertInput => {
                if let (ActiveSection::MixerInsert { insert_idx, .. }, Some(raw)) =
                    (self.section, ev.payload.as_u32())
                {
                    let signed = raw as i32;
                    if let Some(ins) = self.mixer.inserts.get_mut(insert_idx) {
                        ins.input = if signed < 0 { None } else { Some(signed) };
                    }
                }
            }
            KnownEvent::MixerInsertOutput => {
                if let (ActiveSection::MixerInsert { insert_idx, .. }, Some(raw)) =
                    (self.section, ev.payload.as_u32())
                {
                    let signed = raw as i32;
                    if let Some(ins) = self.mixer.inserts.get_mut(insert_idx) {
                        ins.output = if signed < 0 { None } else { Some(signed) };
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
                    self.automations.push(AutomationClip {
                        channel_index: ch_idx,
                        name: ch_name,
                        declared_points,
                        points,
                        raw_data: Arc::clone(arc),
                    });
                }
            }
            KnownEvent::RemoteControllerLink => {
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    self.remote_links
                        .push(RemoteControllerLink::from_arc(Arc::clone(arc)));
                }
            }
            KnownEvent::InitControlValues => {
                if let Some(arc) = ev.payload.as_arc_bytes() {
                    let (entries, remainder) =
                        parse_init_controls(arc, self.limits.max_records_per_event);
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
                    self.init_controls.extend(entries);
                }
            }

            // Preserved known events whose binary internals are channel/window/aux metadata
            KnownEvent::ChannelMixFlag
            | KnownEvent::ChannelFxFlag
            | KnownEvent::RegisteredFlag
            | KnownEvent::ChannelClipUseLoopPoints
            | KnownEvent::ChannelFxDelayFlag
            | KnownEvent::ChannelResonance
            | KnownEvent::ChannelCutoff
            | KnownEvent::ChannelFxSlot
            | KnownEvent::ChannelDelayPitch
            | KnownEvent::ChannelDelayFeedback
            | KnownEvent::ChannelDelayMod
            | KnownEvent::ChannelDelayPan
            | KnownEvent::ChannelCutoffWord
            | KnownEvent::ChannelResonanceWord
            | KnownEvent::ChannelPreamp
            | KnownEvent::ChannelShift
            | KnownEvent::ChannelDelayTime
            | KnownEvent::ChannelSwingMix
            | KnownEvent::WindowLayoutId
            | KnownEvent::ChannelLayerFlags
            | KnownEvent::ChannelSampleRange
            | KnownEvent::ChannelFineTune
            | KnownEvent::CurrentInsertId
            | KnownEvent::ProjectTimeOffset
            | KnownEvent::ProjectHeaderFlag
            | KnownEvent::Event172Extended
            | KnownEvent::WindowPositions
            | KnownEvent::TimeMarkerData
            | KnownEvent::Event227
            | KnownEvent::ChannelExtraData
            | KnownEvent::ChannelTracking
            | KnownEvent::TimeMarkerFooter => {}
        }
    }
}
