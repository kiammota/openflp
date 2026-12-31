//! Raw FLP event IDs, wire-level payloads, and low-level event stream parsing.

use std::sync::{Arc, OnceLock};

use crate::container::ParseLimits;
use crate::error::{OpenFlpError, Result};
use crate::reader::{decode_ansi_string, minimal_varint_len};
use crate::versions::{FlVersion, FormatProfile};

/// Known FLP event IDs cataloged across FL Studio 10 through 2026.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum KnownEvent {
    // 0..63 (1-byte)
    /// `0` — Channel enabled/unmuted flag.
    ChannelEnabled = 0,
    /// `9` — Loop/Song mode active flag (`1` = song, `0` = pattern).
    LoopActive = 9,
    /// `10` — Show project info dialog on open.
    ShowInfo = 10,
    /// `11` — Global channel rack shuffle amount (`0..=128`).
    Shuffle = 11,
    /// `12` — Main pitch offset (legacy byte).
    MainPitch = 12,
    /// `15` — Channel zipped flag in Channel Rack.
    ChannelZipped = 15,
    /// `17` — Time signature numerator (beats per bar).
    TimeSigNumerator = 17,
    /// `18` — Time signature steps per beat (time division) or denominator.
    TimeSigDenominator = 18,
    /// `20` — Sampler ping-pong loop flag.
    ChannelMixFlag = 20,
    /// `21` — Channel kind (`0` sampler, `1` TS404, `2` generator, `3` layer, `4` audio clip, `5` automation).
    ChannelType = 21,
    /// `22` — Channel pan (legacy 1-byte).
    ChannelPan = 22,
    /// `23` — Panning law (`0` circular, `2` triangular).
    ChannelFxFlag = 23,
    /// `26` — Pattern loop mode off/on flag.
    PatternLoopOff = 26,
    /// `28` — Registered/license flag.
    RegisteredFlag = 28,
    /// `30` — Play truncated notes in clips.
    PlayTruncatedNotesAlt = 30,
    /// `31` — Performance mode active flag.
    PerformanceMode = 31,
    /// `32` — Channel locked flag (modern FL) or legacy byte volume.
    ChannelLockedOrVolByte = 32,
    /// `33` — Time marker time signature numerator.
    TimeMarkerNumerator = 33,
    /// `34` — Time marker time signature denominator / steps per beat.
    TimeMarkerDenominator = 34,
    /// `35` — Bar display mode (`1` = time signature, `0` = time division).
    BarDisplayMode = 35,
    /// `36` — Active playlist arrangement index (legacy/alternate).
    CurrentArrangement = 36,
    /// `40` — Fast declick for cut groups.
    FastDeclick = 40,
    /// `41` — Channel custom color / use loop points flag.
    ChannelClipUseLoopPoints = 41,
    /// `42` — Mixer insert color/flags byte.
    MixerInsertFlags = 42,
    /// `43` — Playlist track color/lock byte.
    PlaylistTrackLocked = 43,
    /// `44` — Automatic crossfades enabled flag.
    AutoCrossfades = 44,
    /// `45` — Key marker default/scale flag.
    MarkerFlag = 45,
    /// `46` — Key marker root note.
    MarkerRoot = 46,
    /// `47` — End-of-file marker byte.
    FileEnd = 47,
    /// `48` — Truncate swing notes flag.
    ChannelFxDelayFlag = 48,
    /// `49` — Mixer insert route-to-master flag.
    MixerInsertRouteToMaster = 49,
    /// `50` — Channel filter resonance (legacy byte).
    ChannelResonance = 50,
    /// `51` — Channel filter cutoff (legacy byte) / end of channel block.
    ChannelCutoff = 51,
    /// `53` — Number of dynamic mixer effect slots on the current insert (`FL 26.2+`, typically `10..=25`).
    MixerInsertSlotCount = 53,

    // 64..127 (2-byte)
    /// `64` — Begins a new Channel Rack entry with its 16-bit index.
    NewChannel = 64,
    /// `65` — Begins a new Pattern entry with its 16-bit index.
    NewPattern = 65,
    /// `66` — Legacy integer tempo (BPM, pre-millis encoding).
    TempoLegacy = 66,
    /// `67` — Currently selected pattern index.
    CurrentPattern = 67,
    /// `69` — Sampler precomputed feedback (word).
    ChannelPanWord = 69,
    /// `70` — Sampler precomputed flags (word).
    ChannelPitchWord = 70,
    /// `71` — Sampler precomputed cutoff (word).
    ChannelVolumeWord = 71,
    /// `72` — Channel FX/send slot.
    ChannelFxSlot = 72,
    /// `74` — Sampler precomputed boost.
    ChannelDelayPitch = 74,
    /// `75` — Sampler fade out.
    ChannelDelayFeedback = 75,
    /// `76` — Sampler fade in.
    ChannelDelayMod = 76,
    /// `80` — Main project pitch in cents (`i16`, `-1200..=1200`).
    MainPitchCents = 80,
    /// `83` — Sampler precomputed resonance.
    ChannelDelayPan = 83,
    /// `85` — Sampler stereo delay.
    ChannelCutoffWord = 85,
    /// `86` — Sampler pogo.
    ChannelResonanceWord = 86,
    /// `89` — Channel time shift (`0..=1024`).
    ChannelTimeShift = 89,
    /// `91` — Legacy FL 10/11 Step Sequencer active step (`(channel_u8 << 8) | step_u8`, step = `PPQ/4`).
    PatternStep = 91,
    /// `94` — Layer child channel index.
    ChannelLayerChild = 94,
    /// `95` — Mixer insert icon index.
    MixerInsertIcon = 95,
    /// `97` — Channel swing mix share (`0..=128`).
    ChannelShift = 97,
    /// `98` — Mixer effect slot index (`0..=9` or `0..=24`).
    MixerSlotIndex = 98,
    /// `99` — Begins a new playlist arrangement with its 16-bit index.
    NewArrangement = 99,
    /// `100` — Currently selected arrangement (modern) or mixer insert (legacy).
    CurrentArrangementOrMixer = 100,
    /// `101` — Key marker scale bitmask.
    MarkerScale = 101,
    /// `103` — Number of stored mixer inserts (`FL 24.2+` dynamic mixer).
    MixerInsertCount = 103,
    /// `104` — Target mixer track index for the current channel.
    ChannelTargetMixerTrack = 104,

    // 128..191 (4-byte, except 172 which is 3-byte in FL 25.2+)
    /// `128` — Channel or slot RGB color (`0x00BBGGRR`).
    ChannelColor = 128,
    /// `131` — Sampler ring modulation.
    ChannelDelayTime = 131,
    /// `132` — Channel cut groups (`cut` low word, `cut_by` high word).
    ChannelCutGroups = 132,
    /// `133` — Window layout / UI identifier.
    WindowLayoutId = 133,
    /// `135` — Channel root note (`0..=127`, `60` = C5).
    ChannelRootNote = 135,
    /// `138` — Channel echo delay mod X/Y (`u16` low/high words).
    ChannelEchoMod = 138,
    /// `139` — Sampler precomputed reverb.
    ChannelSampleRange = 139,
    /// `142` — Channel fine tune in cents (`i32`).
    ChannelFineTuneCents = 142,
    /// `143` — Channel sampler flags.
    ChannelSamplerFlags = 143,
    /// `144` — Channel layer flags.
    ChannelLayerFlags = 144,
    /// `145` — Channel filter group index (modern FL) / pitch range (legacy).
    ChannelGroupIndex = 145,
    /// `146` — Active Channel Rack filter group index (`u32::MAX` = All).
    CurrentGroupIndex = 146,
    /// `147` — Mixer insert external audio output index (`-1` = none).
    MixerInsertOutput = 147,
    /// `148` — Time marker position and action (`(action << 24) | (pos & 0x00FF_FFFF)`).
    TimeMarkerAction = 148,
    /// `149` — Mixer insert RGB color (`0x00BBGGRR`).
    MixerInsertColor = 149,
    /// `150` — Pattern RGB color (`0x00BBGGRR`).
    PatternColor = 150,
    /// `154` — Mixer insert external audio input index (`-1` = none).
    MixerInsertInput = 154,
    /// `155` — Object icon index.
    ObjectIcon = 155,
    /// `156` — Project tempo in millibeats per minute (`130000` = `130.000 BPM`).
    TempoMillis = 156,
    /// `159` — FL Studio numeric build number (e.g., `5654`).
    ProjectBuild = 159,
    /// `160` — Pattern per-channel loop target channel index.
    PatternLoopChannel = 160,
    /// `161` — Pattern per-channel loop step count.
    PatternLoopSteps = 161,
    /// `162` — Pattern loop type.
    PatternLoopType = 162,
    /// `164` — Pattern length in ticks (`0` = auto).
    PatternLength = 164,
    /// `165` — Mixer insert record source.
    MixerInsertRecSource = 165,
    /// `166` — Mixer insert monitor mode.
    MixerInsertMonitor = 166,
    /// `167` — Project data folder mode choice.
    ProjectDataFolderMode = 167,
    /// `168` — Key marker scale list index (`-1` Default, `-2` Black notes).
    MarkerScaleIndex = 168,
    /// `169` — Project header metadata dword.
    ProjectHeaderFlag = 169,
    /// `172` (`0xAC`) — Extended 3-byte event in FL Studio 25.2+ (4-byte legacy range).
    Event172Extended = 172,

    // 192..255 (varint length-prefixed)
    /// `192` — Legacy channel name (FL 10-11) or host application string (FL 25+).
    LegacyChannelNameOrHostApp = 192,
    /// `193` — Pattern name.
    PatternName = 193,
    /// `194` — Project title.
    ProjectTitle = 194,
    /// `195` — Project comments (plain text).
    ProjectComments = 195,
    /// `196` — Sample file path.
    SampleFileName = 196,
    /// `197` — Project URL.
    ProjectUrl = 197,
    /// `198` — Project comments (RTF).
    ProjectCommentsRtf = 198,
    /// `199` — FL Studio version ASCII string (e.g., `"26.1.7.5654"`).
    ProjectVersion = 199,
    /// `200` — Registered user license/key string.
    LicenseKey = 200,
    /// `201` — Plugin internal name (e.g., `"FLEX"`, `"Fruity Wrapper"`, `"Fruity Limiter"`).
    PluginName = 201,
    /// `202` — Project data folder path.
    ProjectDataPath = 202,
    /// `203` — Object display name (channel name in FL 12+, or mixer slot label).
    ObjectName = 203,
    /// `204` — Mixer insert name.
    MixerInsertName = 204,
    /// `205` — Time marker label.
    TimeMarkerName = 205,
    /// `206` — Project genre.
    ProjectGenre = 206,
    /// `207` — Project author.
    ProjectAuthor = 207,
    /// `209` — Channel echo delay struct (`feed, pan, pitch, count, time`).
    ChannelEcho = 209,
    /// `212` — Window/editor position struct.
    WindowPositions = 212,
    /// `213` — Opaque plugin state / Fruity Wrapper chunk.
    PluginData = 213,
    /// `215` — Channel extended sample/arp/key-zone parameters struct.
    ChannelParams = 215,
    /// `216` — Initialized control values block (`12` bytes per record).
    InitControlValues = 216,
    /// `218` — Channel envelope / LFO struct.
    ChannelEnvelope = 218,
    /// `219` — Channel levels struct (`pan, volume, pitch_cents, ...`).
    ChannelLevels = 219,
    /// `221` — Channel polyphony / voice settings struct.
    ChannelPolyphony = 221,
    /// `223` — Pattern controller/automation event stream (`12` bytes per record).
    PatternControllers = 223,
    /// `224` — Pattern piano-roll notes array (`24` bytes per note).
    PatternNotes = 224,
    /// `225` — Mixer parameter records block (`12` bytes per record: volume, pan, stereo sep, EQ, slots, sends).
    MixerParams = 225,
    /// `226` — Remote MIDI controller link record.
    RemoteControllerLink = 226,
    /// `227` — Automation clip link / internal controller link (`20` bytes).
    AutomationLink = 227,
    /// `228` — Channel key/volume tracking struct (`16` bytes, emitted twice).
    ChannelTracking = 228,
    /// `229` — Channel misc level adjustments struct (`20` bytes).
    ChannelAdjust = 229,
    /// `230` — Link mapping formula text (follows `227`).
    LinkFormula = 230,
    /// `231` — Channel Rack filter group name.
    ChannelGroupName = 231,
    /// `233` — Playlist clip placement records (`32`/`60`/`80`/`88` bytes per item).
    PlaylistItems = 233,
    /// `234` — Automation clip curve and points block.
    AutomationData = 234,
    /// `235` — Mixer insert routing matrix row.
    MixerRouting = 235,
    /// `236` — Mixer insert parameters struct (`5`/`8`/`12` bytes).
    MixerInsertParams = 236,
    /// `237` — Project creation/edit timestamp block (`16` bytes).
    ProjectTimestamp = 237,
    /// `238` — Playlist track metadata struct (`47`/`49`/`61`/`62`/`66`/`70` bytes).
    PlaylistTrackInfo = 238,
    /// `239` — Playlist track name (text event).
    PlaylistTrackLegacyName = 239,
    /// `241` — Arrangement display name.
    ArrangementName = 241,
    /// `242` — Playlist view (scroll, zoom, track height) block (`28` bytes).
    PlaylistView = 242,
    /// `243` — Piano roll scale highlighting (`mode, root`, `8` bytes).
    ScaleHighlight = 243,
    /// `251` — Sample loop start and end points in frames (`8` bytes).
    ChannelLoopPoints = 251,
}

impl KnownEvent {
    const fn from_u8_match(id: u8) -> Option<Self> {
        match id {
            0 => Some(Self::ChannelEnabled),
            9 => Some(Self::LoopActive),
            10 => Some(Self::ShowInfo),
            11 => Some(Self::Shuffle),
            12 => Some(Self::MainPitch),
            15 => Some(Self::ChannelZipped),
            17 => Some(Self::TimeSigNumerator),
            18 => Some(Self::TimeSigDenominator),
            20 => Some(Self::ChannelMixFlag),
            21 => Some(Self::ChannelType),
            22 => Some(Self::ChannelPan),
            23 => Some(Self::ChannelFxFlag),
            26 => Some(Self::PatternLoopOff),
            28 => Some(Self::RegisteredFlag),
            30 => Some(Self::PlayTruncatedNotesAlt),
            31 => Some(Self::PerformanceMode),
            32 => Some(Self::ChannelLockedOrVolByte),
            33 => Some(Self::TimeMarkerNumerator),
            34 => Some(Self::TimeMarkerDenominator),
            35 => Some(Self::BarDisplayMode),
            36 => Some(Self::CurrentArrangement),
            40 => Some(Self::FastDeclick),
            41 => Some(Self::ChannelClipUseLoopPoints),
            42 => Some(Self::MixerInsertFlags),
            43 => Some(Self::PlaylistTrackLocked),
            44 => Some(Self::AutoCrossfades),
            45 => Some(Self::MarkerFlag),
            46 => Some(Self::MarkerRoot),
            47 => Some(Self::FileEnd),
            48 => Some(Self::ChannelFxDelayFlag),
            49 => Some(Self::MixerInsertRouteToMaster),
            50 => Some(Self::ChannelResonance),
            51 => Some(Self::ChannelCutoff),
            53 => Some(Self::MixerInsertSlotCount),
            64 => Some(Self::NewChannel),
            65 => Some(Self::NewPattern),
            66 => Some(Self::TempoLegacy),
            67 => Some(Self::CurrentPattern),
            69 => Some(Self::ChannelPanWord),
            70 => Some(Self::ChannelPitchWord),
            71 => Some(Self::ChannelVolumeWord),
            72 => Some(Self::ChannelFxSlot),
            74 => Some(Self::ChannelDelayPitch),
            75 => Some(Self::ChannelDelayFeedback),
            76 => Some(Self::ChannelDelayMod),
            80 => Some(Self::MainPitchCents),
            83 => Some(Self::ChannelDelayPan),
            85 => Some(Self::ChannelCutoffWord),
            86 => Some(Self::ChannelResonanceWord),
            89 => Some(Self::ChannelTimeShift),
            91 => Some(Self::PatternStep),
            94 => Some(Self::ChannelLayerChild),
            95 => Some(Self::MixerInsertIcon),
            97 => Some(Self::ChannelShift),
            98 => Some(Self::MixerSlotIndex),
            99 => Some(Self::NewArrangement),
            100 => Some(Self::CurrentArrangementOrMixer),
            101 => Some(Self::MarkerScale),
            103 => Some(Self::MixerInsertCount),
            104 => Some(Self::ChannelTargetMixerTrack),
            128 => Some(Self::ChannelColor),
            131 => Some(Self::ChannelDelayTime),
            132 => Some(Self::ChannelCutGroups),
            133 => Some(Self::WindowLayoutId),
            135 => Some(Self::ChannelRootNote),
            138 => Some(Self::ChannelEchoMod),
            139 => Some(Self::ChannelSampleRange),
            142 => Some(Self::ChannelFineTuneCents),
            143 => Some(Self::ChannelSamplerFlags),
            144 => Some(Self::ChannelLayerFlags),
            145 => Some(Self::ChannelGroupIndex),
            146 => Some(Self::CurrentGroupIndex),
            147 => Some(Self::MixerInsertOutput),
            148 => Some(Self::TimeMarkerAction),
            149 => Some(Self::MixerInsertColor),
            150 => Some(Self::PatternColor),
            154 => Some(Self::MixerInsertInput),
            155 => Some(Self::ObjectIcon),
            156 => Some(Self::TempoMillis),
            159 => Some(Self::ProjectBuild),
            160 => Some(Self::PatternLoopChannel),
            161 => Some(Self::PatternLoopSteps),
            162 => Some(Self::PatternLoopType),
            164 => Some(Self::PatternLength),
            165 => Some(Self::MixerInsertRecSource),
            166 => Some(Self::MixerInsertMonitor),
            167 => Some(Self::ProjectDataFolderMode),
            168 => Some(Self::MarkerScaleIndex),
            169 => Some(Self::ProjectHeaderFlag),
            172 => Some(Self::Event172Extended),
            192 => Some(Self::LegacyChannelNameOrHostApp),
            193 => Some(Self::PatternName),
            194 => Some(Self::ProjectTitle),
            195 => Some(Self::ProjectComments),
            196 => Some(Self::SampleFileName),
            197 => Some(Self::ProjectUrl),
            198 => Some(Self::ProjectCommentsRtf),
            199 => Some(Self::ProjectVersion),
            200 => Some(Self::LicenseKey),
            201 => Some(Self::PluginName),
            202 => Some(Self::ProjectDataPath),
            203 => Some(Self::ObjectName),
            204 => Some(Self::MixerInsertName),
            205 => Some(Self::TimeMarkerName),
            206 => Some(Self::ProjectGenre),
            207 => Some(Self::ProjectAuthor),
            209 => Some(Self::ChannelEcho),
            212 => Some(Self::WindowPositions),
            213 => Some(Self::PluginData),
            215 => Some(Self::ChannelParams),
            216 => Some(Self::InitControlValues),
            218 => Some(Self::ChannelEnvelope),
            219 => Some(Self::ChannelLevels),
            221 => Some(Self::ChannelPolyphony),
            223 => Some(Self::PatternControllers),
            224 => Some(Self::PatternNotes),
            225 => Some(Self::MixerParams),
            226 => Some(Self::RemoteControllerLink),
            227 => Some(Self::AutomationLink),
            228 => Some(Self::ChannelTracking),
            229 => Some(Self::ChannelAdjust),
            230 => Some(Self::LinkFormula),
            231 => Some(Self::ChannelGroupName),
            233 => Some(Self::PlaylistItems),
            234 => Some(Self::AutomationData),
            235 => Some(Self::MixerRouting),
            236 => Some(Self::MixerInsertParams),
            237 => Some(Self::ProjectTimestamp),
            238 => Some(Self::PlaylistTrackInfo),
            239 => Some(Self::PlaylistTrackLegacyName),
            241 => Some(Self::ArrangementName),
            242 => Some(Self::PlaylistView),
            243 => Some(Self::ScaleHighlight),
            251 => Some(Self::ChannelLoopPoints),
            _ => None,
        }
    }

    /// Looks up a known semantic meaning for a raw event byte ID in O(1) via compile-time LUT.
    #[inline]
    pub const fn from_u8(id: u8) -> Option<Self> {
        KNOWN_EVENT_TABLE[id as usize]
    }
}

const KNOWN_EVENT_TABLE: [Option<KnownEvent>; 256] = {
    let mut table = [None; 256];
    let mut i = 0usize;
    while i < 256 {
        table[i] = KnownEvent::from_u8_match(i as u8);
        i += 1;
    }
    table
};

/// Wire category implied by the event ID range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum EventKind {
    /// Event IDs `0..=63` (1-byte fixed value).
    Byte,
    /// Event IDs `64..=127` (2-byte fixed value).
    Word,
    /// Event IDs `128..=191` (4-byte fixed value, or 3 bytes for `0xAC` in FL 25.2+).
    DWord,
    /// Event IDs `192..=255` (LEB128 varint length-prefixed payload).
    VarBytes,
}

/// Owned, compact representation of an event payload.
///
/// Fixed-width payloads (`1..=4` bytes) avoid heap allocation altogether;
/// variable-length payloads use `Arc<[u8]>` so large plugin/notes blobs can be
/// shared with semantic structs without duplicating memory.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum EventPayload {
    /// 1-byte payload (`eid < 64`).
    Byte(u8),
    /// 2-byte little-endian payload (`64..=127`).
    Word(u16),
    /// 3-byte payload (used by `0xAC` / `172` in FL 25.2+).
    ThreeBytes([u8; 3]),
    /// 4-byte little-endian payload (`128..=191`).
    DWord(u32),
    /// Variable-length payload (`192..=255`).
    Bytes(Arc<[u8]>),
}

impl EventPayload {
    /// Returns the payload byte length.
    #[inline]
    pub fn len(&self) -> usize {
        match self {
            Self::Byte(_) => 1,
            Self::Word(_) => 2,
            Self::ThreeBytes(_) => 3,
            Self::DWord(_) => 4,
            Self::Bytes(b) => b.len(),
        }
    }

    /// Returns `true` if a variable-length payload is empty.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns the integer value if this is a 1-, 2-, or 4-byte integer event.
    #[inline]
    pub fn as_u32(&self) -> Option<u32> {
        match self {
            Self::Byte(v) => Some(u32::from(*v)),
            Self::Word(v) => Some(u32::from(*v)),
            Self::DWord(v) => Some(*v),
            Self::ThreeBytes(_) | Self::Bytes(_) => None,
        }
    }

    /// Returns the underlying shared byte slice if this is a variable-length payload.
    #[inline]
    pub fn as_arc_bytes(&self) -> Option<&Arc<[u8]>> {
        match self {
            Self::Bytes(b) => Some(b),
            _ => None,
        }
    }

    /// Returns the payload slice for variable-length payloads.
    #[inline]
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(b) => Some(b.as_ref()),
            _ => None,
        }
    }

    /// Copies the raw payload bytes into a `Vec<u8>`.
    pub fn to_vec(&self) -> Vec<u8> {
        match self {
            Self::Byte(v) => vec![*v],
            Self::Word(v) => v.to_le_bytes().to_vec(),
            Self::ThreeBytes(v) => v.to_vec(),
            Self::DWord(v) => v.to_le_bytes().to_vec(),
            Self::Bytes(b) => b.to_vec(),
        }
    }
}

/// A single raw FLP event preserving its exact file offset, order, and payload.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RawEvent {
    /// Zero-based index of this event in the `FLdt` stream.
    pub index: usize,
    /// Absolute byte offset of the event ID byte inside the `.flp` file.
    pub offset: usize,
    /// Raw 8-bit event identifier.
    pub id: u8,
    /// Wire payload.
    pub payload: EventPayload,
    /// Exact raw varint prefix bytes if original encoding was non-minimal.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub raw_varint: Option<Box<[u8]>>,
}

impl RawEvent {
    /// Returns the known semantic tag if `id` is cataloged.
    #[inline]
    pub const fn known(&self) -> Option<KnownEvent> {
        KnownEvent::from_u8(self.id)
    }

    /// Returns the wire category of this event ID.
    #[inline]
    pub const fn kind(&self) -> EventKind {
        match self.id {
            0..=63 => EventKind::Byte,
            64..=127 => EventKind::Word,
            128..=191 => EventKind::DWord,
            192..=255 => EventKind::VarBytes,
        }
    }
}

/// Zero-copy borrowed reference to a raw event during streaming iteration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawEventRef<'a> {
    /// Zero-based index in the stream.
    pub index: usize,
    /// Absolute byte offset in the outer `.flp` file.
    pub offset: usize,
    /// Raw 8-bit event identifier.
    pub id: u8,
    /// Borrowed payload bytes (exact slice inside the input buffer).
    pub payload: &'a [u8],
}

/// Result of low-level `FLdt` stream decoding.
#[derive(Debug, Clone)]
pub struct ParsedEventStream {
    /// Detected FL Studio version from event `199` (if present and parseable).
    pub detected_version: Option<FlVersion>,
    /// Resolved format profile used while scanning.
    pub profile: FormatProfile,
    /// All raw events in exact file order.
    pub events: Vec<RawEvent>,
}

static EMPTY_ARC_BYTES: OnceLock<Arc<[u8]>> = OnceLock::new();

#[inline]
fn empty_arc_bytes() -> Arc<[u8]> {
    Arc::clone(EMPTY_ARC_BYTES.get_or_init(|| Arc::from(&[][..])))
}

#[inline]
fn hash_small_blob(slice: &[u8]) -> usize {
    let len = slice.len();
    let head = if len >= 4 {
        u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]])
    } else {
        u32::from(slice[0]) | (u32::from(slice[len >> 1]) << 8) | (u32::from(slice[len - 1]) << 16)
    };
    let tail = if len >= 8 {
        u32::from_le_bytes([
            slice[len - 4],
            slice[len - 3],
            slice[len - 2],
            slice[len - 1],
        ])
    } else {
        head
    };
    let mid = slice[len >> 1];
    let mut h = (len as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    h ^= u64::from(head) | (u64::from(tail) << 32) ^ (u64::from(mid) << 17);
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    ((h ^ (h >> 27)) as usize) & 63
}

#[inline]
fn intern_arc_bytes(
    slice: &[u8],
    cache: &mut [Option<Arc<[u8]>>; 64],
    use_cache: bool,
) -> Arc<[u8]> {
    if slice.is_empty() {
        return empty_arc_bytes();
    }
    if use_cache && slice.len() <= 256 {
        let slot = hash_small_blob(slice);
        if let Some(existing) = &cache[slot] {
            if existing.as_ref() == slice {
                return Arc::clone(existing);
            }
        }
        let arc: Arc<[u8]> = Arc::from(slice);
        cache[slot] = Some(Arc::clone(&arc));
        return arc;
    }
    Arc::from(slice)
}

#[inline]
fn read_varint_with_raw_fast(
    data: &[u8],
    pos: &mut usize,
    base_offset: usize,
    preserve_raw: bool,
) -> Result<(usize, Option<Box<[u8]>>)> {
    let start_pos = *pos;
    if start_pos >= data.len() {
        return Err(OpenFlpError::UnexpectedEof {
            context: "varint length",
            offset: base_offset + start_pos,
            needed: 1,
            available: 0,
        });
    }
    let first = data[start_pos];
    if first < 0x80 {
        *pos = start_pos + 1;
        return Ok((usize::from(first), None));
    }

    let start_offset = base_offset + start_pos;
    let mut value: u64 = 0;
    let mut shift = 0u32;
    for i in 0..5 {
        let cur = *pos;
        if cur >= data.len() {
            return Err(OpenFlpError::UnexpectedEof {
                context: "varint length",
                offset: base_offset + cur,
                needed: 1,
                available: 0,
            });
        }
        let byte = data[cur];
        *pos = cur + 1;
        if i == 4 && (byte & 0xF0) != 0 {
            return Err(OpenFlpError::InvalidVarint {
                offset: start_offset,
            });
        }
        value |= u64::from(byte & 0x7F) << shift;
        if (byte & 0x80) == 0 {
            let len = usize::try_from(value).map_err(|_| OpenFlpError::InvalidVarint {
                offset: start_offset,
            })?;
            let consumed = *pos - start_pos;
            let raw = if preserve_raw && consumed != minimal_varint_len(len) {
                Some(Box::from(&data[start_pos..*pos]))
            } else {
                None
            };
            return Ok((len, raw));
        }
        shift += 7;
    }
    Err(OpenFlpError::InvalidVarint {
        offset: start_offset,
    })
}

/// Parses all raw events from an `FLdt` payload slice.
///
/// Honors `limits` before every allocation and automatically adapts event `172` (`0xAC`)
/// payload length (`3` bytes in FL `25.2+`, `4` bytes otherwise) upon observing event `199`.
pub fn parse_event_stream(
    data_payload: &[u8],
    data_offset: usize,
    limits: &ParseLimits,
    version_override: Option<&FlVersion>,
) -> Result<ParsedEventStream> {
    let est_cap = (data_payload.len() / 256)
        .clamp(32, 256)
        .min(limits.max_events);
    let mut events = Vec::with_capacity(est_cap);
    let mut detected_version: Option<FlVersion> = version_override.cloned();
    let mut profile = FormatProfile::for_version(detected_version.as_ref());
    let mut event_172_bytes = profile.event_172_bytes;

    // Minimum valid FLP event is 2 bytes (1B id + >=1B payload/varint), so when
    // data_payload.len().div_ceil(2) <= limits.max_events, max_events cannot be exceeded.
    let check_max_events = data_payload.len().div_ceil(2) > limits.max_events;
    let use_cache = data_payload.len() >= 1024;
    let mut cache: [Option<Arc<[u8]>>; 64] = [const { None }; 64];

    let data = data_payload;
    let len_total = data.len();
    let mut pos = 0usize;

    while pos < len_total {
        if check_max_events && events.len() >= limits.max_events {
            return Err(OpenFlpError::LimitExceeded {
                limit: "max_events",
                actual: events.len() + 1,
                max: limits.max_events,
                offset: data_offset + pos,
            });
        }

        let event_offset = data_offset + pos;
        let id = data[pos];
        pos += 1;

        let mut raw_varint = None;
        let payload = match id {
            0..=63 => {
                if pos >= len_total {
                    return Err(OpenFlpError::UnexpectedEof {
                        context: "byte event payload",
                        offset: data_offset + pos,
                        needed: 1,
                        available: 0,
                    });
                }
                let b = data[pos];
                pos += 1;
                EventPayload::Byte(b)
            }
            64..=127 => {
                let avail = len_total - pos;
                if avail < 2 {
                    return Err(OpenFlpError::UnexpectedEof {
                        context: "word event payload",
                        offset: data_offset + pos,
                        needed: 2,
                        available: avail,
                    });
                }
                let w = u16::from_le_bytes([data[pos], data[pos + 1]]);
                pos += 2;
                EventPayload::Word(w)
            }
            172 => {
                if event_172_bytes == 3 {
                    let avail = len_total - pos;
                    if avail < 3 {
                        return Err(OpenFlpError::UnexpectedEof {
                            context: "event 172 (3-byte) payload",
                            offset: data_offset + pos,
                            needed: 3,
                            available: avail,
                        });
                    }
                    let arr = [data[pos], data[pos + 1], data[pos + 2]];
                    pos += 3;
                    EventPayload::ThreeBytes(arr)
                } else {
                    let avail = len_total - pos;
                    if avail < 4 {
                        return Err(OpenFlpError::UnexpectedEof {
                            context: "event 172 (4-byte) payload",
                            offset: data_offset + pos,
                            needed: 4,
                            available: avail,
                        });
                    }
                    let d = u32::from_le_bytes([
                        data[pos],
                        data[pos + 1],
                        data[pos + 2],
                        data[pos + 3],
                    ]);
                    pos += 4;
                    EventPayload::DWord(d)
                }
            }
            128..=191 => {
                let avail = len_total - pos;
                if avail < 4 {
                    return Err(OpenFlpError::UnexpectedEof {
                        context: "dword event payload",
                        offset: data_offset + pos,
                        needed: 4,
                        available: avail,
                    });
                }
                let d =
                    u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
                pos += 4;
                EventPayload::DWord(d)
            }
            192..=255 => {
                let (len, prefix) = read_varint_with_raw_fast(data, &mut pos, data_offset, true)?;
                raw_varint = prefix;
                if len > limits.max_event_payload_bytes {
                    return Err(OpenFlpError::LimitExceeded {
                        limit: "max_event_payload_bytes",
                        actual: len,
                        max: limits.max_event_payload_bytes,
                        offset: event_offset,
                    });
                }
                let avail = len_total - pos;
                if avail < len {
                    return Err(OpenFlpError::StreamMisaligned {
                        event_id: id,
                        offset: event_offset,
                        context: "variable-length payload extends past FLdt end",
                    });
                }
                let slice = &data[pos..pos + len];
                pos += len;

                if id == 199 && detected_version.is_none() {
                    let (ver_str, _) = decode_ansi_string(slice);
                    if let Some(parsed) = FlVersion::parse(&ver_str) {
                        profile = FormatProfile::for_version(Some(&parsed));
                        event_172_bytes = profile.event_172_bytes;
                        detected_version = Some(parsed);
                    }
                }

                EventPayload::Bytes(intern_arc_bytes(slice, &mut cache, use_cache))
            }
        };

        events.push(RawEvent {
            index: events.len(),
            offset: event_offset,
            id,
            payload,
            raw_varint,
        });
    }

    Ok(ParsedEventStream {
        detected_version,
        profile,
        events,
    })
}

/// Zero-allocation streaming iterator over raw events in an `FLdt` payload.
pub struct EventIter<'a> {
    data: &'a [u8],
    pos: usize,
    base_offset: usize,
    index: usize,
    event_172_bytes: usize,
    auto_detect_version: bool,
}

impl<'a> EventIter<'a> {
    /// Creates a new zero-copy iterator over `data_payload` starting at `data_offset`.
    pub fn new(data_payload: &'a [u8], data_offset: usize, profile: Option<FormatProfile>) -> Self {
        Self {
            data: data_payload,
            pos: 0,
            base_offset: data_offset,
            index: 0,
            event_172_bytes: profile.map(|p| p.event_172_bytes).unwrap_or(4),
            auto_detect_version: profile.is_none(),
        }
    }
}

impl<'a> Iterator for EventIter<'a> {
    type Item = Result<RawEventRef<'a>>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let len_total = self.data.len();
        if self.pos >= len_total {
            return None;
        }
        let offset = self.base_offset + self.pos;
        let id = self.data[self.pos];
        self.pos += 1;

        let need_and_ctx = match id {
            0..=63 => (1usize, "byte event payload"),
            64..=127 => (2usize, "word event payload"),
            172 => (self.event_172_bytes, "event 172 payload"),
            128..=191 => (4usize, "dword event payload"),
            192..=255 => {
                match read_varint_with_raw_fast(self.data, &mut self.pos, self.base_offset, false) {
                    Ok((len, _)) => (len, "variable event payload"),
                    Err(e) => return Some(Err(e)),
                }
            }
        };

        let (need, ctx) = need_and_ctx;
        let avail = len_total - self.pos;
        if avail < need {
            return Some(Err(OpenFlpError::UnexpectedEof {
                context: ctx,
                offset: self.base_offset + self.pos,
                needed: need,
                available: avail,
            }));
        }
        let payload = &self.data[self.pos..self.pos + need];
        self.pos += need;

        if self.auto_detect_version && id == 199 {
            let (ver_str, _) = decode_ansi_string(payload);
            if let Some(parsed) = FlVersion::parse(&ver_str) {
                self.event_172_bytes = FormatProfile::for_version(Some(&parsed)).event_172_bytes;
            }
            self.auto_detect_version = false;
        }

        let item = RawEventRef {
            index: self.index,
            offset,
            id,
            payload,
        };
        self.index += 1;
        Some(Ok(item))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fl25_2_event_172_as_3_bytes() {
        let mut payload = Vec::new();
        let ver = b"25.2.3.5171\0";
        payload.push(199);
        payload.push(ver.len() as u8);
        payload.extend_from_slice(ver);
        payload.extend_from_slice(&[172, 0x01, 0x01, 0x00]);
        payload.extend_from_slice(&[192, 6, b'H', 0, b'i', 0, 0, 0]);

        let parsed = parse_event_stream(&payload, 22, &ParseLimits::default(), None).unwrap();
        assert_eq!(parsed.events.len(), 3);
        assert_eq!(
            parsed.events[1].payload,
            EventPayload::ThreeBytes([0x01, 0x01, 0x00])
        );
        assert_eq!(parsed.events[2].id, 192);
    }

    #[test]
    fn streaming_iterator_matches_owned_stream() {
        let mut payload = Vec::new();
        let ver = b"26.1.7.5654\0";
        payload.push(199);
        payload.push(ver.len() as u8);
        payload.extend_from_slice(ver);
        payload.extend_from_slice(&[172, 0x00, 0x01, 0x00]);
        payload.extend_from_slice(&[156, 0x40, 0x1f, 0x02, 0x00]);

        let streamed: Vec<_> = EventIter::new(&payload, 22, None)
            .collect::<Result<Vec<_>>>()
            .unwrap();
        assert_eq!(streamed.len(), 3);
        assert_eq!(streamed[1].payload, &[0x00, 0x01, 0x00]);
        assert_eq!(streamed[2].id, 156);
    }
}
