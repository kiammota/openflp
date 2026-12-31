//! Raw FLP event IDs, wire-level payloads, and low-level event stream parsing.

use std::sync::Arc;

use crate::container::ParseLimits;
use crate::error::{OpenFlpError, Result};
use crate::reader::{decode_ansi_string, BinaryReader};
use crate::versions::{FlVersion, FormatProfile};

/// Known FLP event IDs cataloged across FL Studio 10 through 2026.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum KnownEvent {
    // 0..63 (1-byte)
    /// `0` — Channel enabled/unmuted flag.
    ChannelEnabled = 0,
    /// `9` — Loop/Song mode active flag.
    LoopActive = 9,
    /// `10` — Show project info dialog on open.
    ShowInfo = 10,
    /// `11` — Global channel rack shuffle amount.
    Shuffle = 11,
    /// `12` — Main pitch offset.
    MainPitch = 12,
    /// `17` — Time signature numerator.
    TimeSigNumerator = 17,
    /// `18` — Time signature denominator.
    TimeSigDenominator = 18,
    /// `20` — Channel mix/output flag.
    ChannelMixFlag = 20,
    /// `21` — Channel kind (`0` sampler, `2` generator, `3` layer, `4` audio clip, `5` automation).
    ChannelType = 21,
    /// `22` — Channel pan (legacy 1-byte).
    ChannelPan = 22,
    /// `23` — Channel FX enable flag.
    ChannelFxFlag = 23,
    /// `28` — Registered/license flag.
    RegisteredFlag = 28,
    /// `32` — Channel volume (legacy 1-byte).
    ChannelVolByte = 32,
    /// `35` — Play truncated notes in clips.
    PlayTruncatedNotes = 35,
    /// `36` — Active playlist arrangement index.
    CurrentArrangement = 36,
    /// `41` — Use loop points in sampler/audio clip.
    ChannelClipUseLoopPoints = 41,
    /// `42` — Mixer insert flags byte.
    MixerInsertFlags = 42,
    /// `43` — Playlist track lock/grouping byte.
    PlaylistTrackLocked = 43,
    /// `48` — Channel delay/echo flags.
    ChannelFxDelayFlag = 48,
    /// `49` — Mixer insert route-to-master flag.
    MixerInsertRouteToMaster = 49,
    /// `50` — Channel filter resonance (legacy byte).
    ChannelResonance = 50,
    /// `51` — Channel filter cutoff (legacy byte).
    ChannelCutoff = 51,

    // 64..127 (2-byte)
    /// `64` — Begins a new Channel Rack entry with its 16-bit index.
    NewChannel = 64,
    /// `65` — Begins a new Pattern entry with its 16-bit index.
    NewPattern = 65,
    /// `66` — Legacy integer tempo (BPM, pre-millis encoding).
    TempoLegacy = 66,
    /// `67` — Currently selected pattern index.
    CurrentPattern = 67,
    /// `69` — Channel pan (word).
    ChannelPanWord = 69,
    /// `70` — Channel pitch (word).
    ChannelPitchWord = 70,
    /// `71` — Channel volume (word).
    ChannelVolumeWord = 71,
    /// `72` — Channel FX/send slot.
    ChannelFxSlot = 72,
    /// `74` — Channel echo/delay pitch.
    ChannelDelayPitch = 74,
    /// `75` — Channel echo/delay feedback.
    ChannelDelayFeedback = 75,
    /// `76` — Channel echo/delay modulation.
    ChannelDelayMod = 76,
    /// `80` — Master project volume/pitch word.
    MasterVolume = 80,
    /// `83` — Channel echo/delay pan.
    ChannelDelayPan = 83,
    /// `85` — Channel filter cutoff (word).
    ChannelCutoffWord = 85,
    /// `86` — Channel filter resonance (word).
    ChannelResonanceWord = 86,
    /// `89` — Channel preamp gain.
    ChannelPreamp = 89,
    /// `97` — Channel time shift.
    ChannelShift = 97,
    /// `98` — Mixer effect slot index (`0..=9` or `0..=24`).
    MixerSlotIndex = 98,
    /// `99` — Begins a new playlist arrangement with its 16-bit index.
    NewArrangement = 99,
    /// `100` — Currently selected mixer insert.
    MixerCurrentInsert = 100,
    /// `104` — Target mixer track index for the current channel.
    ChannelTargetMixerTrack = 104,

    // 128..191 (4-byte, except 172 which is 3-byte in FL 25.2+)
    /// `128` — Channel or slot RGB color (`0x00BBGGRR`).
    ChannelColor = 128,
    /// `131` — Channel delay time.
    ChannelDelayTime = 131,
    /// `132` — Channel swing mix / routing flags.
    ChannelSwingMix = 132,
    /// `133` — Window layout / UI identifier.
    WindowLayoutId = 133,
    /// `138` — Channel layer / playback flags.
    ChannelLayerFlags = 138,
    /// `139` — Channel sample range / key split.
    ChannelSampleRange = 139,
    /// `143` — Channel icon index.
    ChannelIcon = 143,
    /// `144` — Channel fine tune.
    ChannelFineTune = 144,
    /// `145` — Channel pitch bend range.
    ChannelPitchRange = 145,
    /// `146` — Current arrangement/insert ID.
    CurrentInsertId = 146,
    /// `147` — Mixer insert external audio input index.
    MixerInsertInput = 147,
    /// `148` — Time marker action code.
    TimeMarkerAction = 148,
    /// `149` — Mixer insert RGB color (`0x00BBGGRR`).
    MixerInsertColor = 149,
    /// `150` — Pattern RGB color (`0x00BBGGRR`).
    PatternColor = 150,
    /// `154` — Mixer insert external audio output index.
    MixerInsertOutput = 154,
    /// `155` — Object icon index.
    ObjectIcon = 155,
    /// `156` — Project tempo in millibeats per minute (`130000` = `130.000 BPM`).
    TempoMillis = 156,
    /// `159` — FL Studio numeric build number (e.g., `5654`).
    ProjectBuild = 159,
    /// `167` — Project timestamp/header dword.
    ProjectTimeOffset = 167,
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
    /// `209` — Channel polyphony/arpeggiator settings.
    ChannelPolyphony = 209,
    /// `212` — Window/editor position struct.
    WindowPositions = 212,
    /// `213` — Opaque plugin state / Fruity Wrapper chunk.
    PluginData = 213,
    /// `215` — Channel extended parameters struct.
    ChannelParams = 215,
    /// `216` — Time marker binary position/flags struct.
    TimeMarkerData = 216,
    /// `218` — Channel envelope / LFO struct.
    ChannelEnvelope = 218,
    /// `219` — Channel levels/modulation struct.
    ChannelLevels = 219,
    /// `221` — Channel filter settings struct.
    ChannelFilter = 221,
    /// `223` — Pattern controller/automation event stream.
    PatternControllers = 223,
    /// `224` — Pattern piano-roll notes array (`24` bytes per note).
    PatternNotes = 224,
    /// `225` — Initialized control values block.
    InitControlValues = 225,
    /// `226` — Remote controller / parameter link record.
    RemoteControllerLink = 226,
    /// `227` — Time marker or controller auxiliary block.
    Event227 = 227,
    /// `228` — Channel extra properties block.
    ChannelExtraData = 228,
    /// `229` — Channel key/velocity tracking block.
    ChannelTracking = 229,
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
    /// `237` — Project creation/edit timestamp block.
    ProjectTimestamp = 237,
    /// `238` — Playlist track metadata struct (`47`/`49`/`61`/`62`/`66`/`70` bytes).
    PlaylistTrackInfo = 238,
    /// `239` — Playlist track name (text event).
    PlaylistTrackLegacyName = 239,
    /// `241` — Arrangement display name.
    ArrangementName = 241,
    /// `242` — Arrangement summary/scroll metadata block.
    ArrangementSummary = 242,
    /// `243` — Time marker / arrangement footer block.
    TimeMarkerFooter = 243,
}

impl KnownEvent {
    /// Looks up a known semantic meaning for a raw event byte ID.
    pub const fn from_u8(id: u8) -> Option<Self> {
        match id {
            0 => Some(Self::ChannelEnabled),
            9 => Some(Self::LoopActive),
            10 => Some(Self::ShowInfo),
            11 => Some(Self::Shuffle),
            12 => Some(Self::MainPitch),
            17 => Some(Self::TimeSigNumerator),
            18 => Some(Self::TimeSigDenominator),
            20 => Some(Self::ChannelMixFlag),
            21 => Some(Self::ChannelType),
            22 => Some(Self::ChannelPan),
            23 => Some(Self::ChannelFxFlag),
            28 => Some(Self::RegisteredFlag),
            32 => Some(Self::ChannelVolByte),
            35 => Some(Self::PlayTruncatedNotes),
            36 => Some(Self::CurrentArrangement),
            41 => Some(Self::ChannelClipUseLoopPoints),
            42 => Some(Self::MixerInsertFlags),
            43 => Some(Self::PlaylistTrackLocked),
            48 => Some(Self::ChannelFxDelayFlag),
            49 => Some(Self::MixerInsertRouteToMaster),
            50 => Some(Self::ChannelResonance),
            51 => Some(Self::ChannelCutoff),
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
            80 => Some(Self::MasterVolume),
            83 => Some(Self::ChannelDelayPan),
            85 => Some(Self::ChannelCutoffWord),
            86 => Some(Self::ChannelResonanceWord),
            89 => Some(Self::ChannelPreamp),
            97 => Some(Self::ChannelShift),
            98 => Some(Self::MixerSlotIndex),
            99 => Some(Self::NewArrangement),
            100 => Some(Self::MixerCurrentInsert),
            104 => Some(Self::ChannelTargetMixerTrack),
            128 => Some(Self::ChannelColor),
            131 => Some(Self::ChannelDelayTime),
            132 => Some(Self::ChannelSwingMix),
            133 => Some(Self::WindowLayoutId),
            138 => Some(Self::ChannelLayerFlags),
            139 => Some(Self::ChannelSampleRange),
            143 => Some(Self::ChannelIcon),
            144 => Some(Self::ChannelFineTune),
            145 => Some(Self::ChannelPitchRange),
            146 => Some(Self::CurrentInsertId),
            147 => Some(Self::MixerInsertInput),
            148 => Some(Self::TimeMarkerAction),
            149 => Some(Self::MixerInsertColor),
            150 => Some(Self::PatternColor),
            154 => Some(Self::MixerInsertOutput),
            155 => Some(Self::ObjectIcon),
            156 => Some(Self::TempoMillis),
            159 => Some(Self::ProjectBuild),
            167 => Some(Self::ProjectTimeOffset),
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
            209 => Some(Self::ChannelPolyphony),
            212 => Some(Self::WindowPositions),
            213 => Some(Self::PluginData),
            215 => Some(Self::ChannelParams),
            216 => Some(Self::TimeMarkerData),
            218 => Some(Self::ChannelEnvelope),
            219 => Some(Self::ChannelLevels),
            221 => Some(Self::ChannelFilter),
            223 => Some(Self::PatternControllers),
            224 => Some(Self::PatternNotes),
            225 => Some(Self::InitControlValues),
            226 => Some(Self::RemoteControllerLink),
            227 => Some(Self::Event227),
            228 => Some(Self::ChannelExtraData),
            229 => Some(Self::ChannelTracking),
            231 => Some(Self::ChannelGroupName),
            233 => Some(Self::PlaylistItems),
            234 => Some(Self::AutomationData),
            235 => Some(Self::MixerRouting),
            236 => Some(Self::MixerInsertParams),
            237 => Some(Self::ProjectTimestamp),
            238 => Some(Self::PlaylistTrackInfo),
            239 => Some(Self::PlaylistTrackLegacyName),
            241 => Some(Self::ArrangementName),
            242 => Some(Self::ArrangementSummary),
            243 => Some(Self::TimeMarkerFooter),
            _ => None,
        }
    }
}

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
    let mut reader = BinaryReader::with_base_offset(data_payload, data_offset);
    let mut events = Vec::new();
    let mut detected_version: Option<FlVersion> = version_override.cloned();
    let mut profile = FormatProfile::for_version(detected_version.as_ref());

    while !reader.is_eof() {
        if events.len() >= limits.max_events {
            return Err(OpenFlpError::LimitExceeded {
                limit: "max_events",
                actual: events.len() + 1,
                max: limits.max_events,
                offset: reader.offset(),
            });
        }

        let event_offset = reader.offset();
        let id = reader.read_u8("event id")?;

        let payload = match id {
            0..=63 => EventPayload::Byte(reader.read_u8("byte event payload")?),
            64..=127 => EventPayload::Word(reader.read_u16_le("word event payload")?),
            172 => {
                if profile.event_172_bytes == 3 {
                    EventPayload::ThreeBytes(reader.read_array::<3>("event 172 (3-byte) payload")?)
                } else {
                    EventPayload::DWord(reader.read_u32_le("event 172 (4-byte) payload")?)
                }
            }
            128..=191 => EventPayload::DWord(reader.read_u32_le("dword event payload")?),
            192..=255 => {
                let len = reader.read_varint()?;
                if len > limits.max_event_payload_bytes {
                    return Err(OpenFlpError::LimitExceeded {
                        limit: "max_event_payload_bytes",
                        actual: len,
                        max: limits.max_event_payload_bytes,
                        offset: event_offset,
                    });
                }
                let slice = reader
                    .read_bytes(len, "variable-length event payload")
                    .map_err(|err| match err {
                        OpenFlpError::UnexpectedEof { .. } => OpenFlpError::StreamMisaligned {
                            event_id: id,
                            offset: event_offset,
                            context: "variable-length payload extends past FLdt end",
                        },
                        other => other,
                    })?;

                if id == 199 && detected_version.is_none() {
                    let (ver_str, _) = decode_ansi_string(slice);
                    if let Some(parsed) = FlVersion::parse(&ver_str) {
                        profile = FormatProfile::for_version(Some(&parsed));
                        detected_version = Some(parsed);
                    }
                }

                EventPayload::Bytes(Arc::from(slice))
            }
        };

        events.push(RawEvent {
            index: events.len(),
            offset: event_offset,
            id,
            payload,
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
    reader: BinaryReader<'a>,
    index: usize,
    event_172_bytes: usize,
    auto_detect_version: bool,
}

impl<'a> EventIter<'a> {
    /// Creates a new zero-copy iterator over `data_payload` starting at `data_offset`.
    pub fn new(data_payload: &'a [u8], data_offset: usize, profile: Option<FormatProfile>) -> Self {
        Self {
            reader: BinaryReader::with_base_offset(data_payload, data_offset),
            index: 0,
            event_172_bytes: profile.map(|p| p.event_172_bytes).unwrap_or(4),
            auto_detect_version: profile.is_none(),
        }
    }
}

impl<'a> Iterator for EventIter<'a> {
    type Item = Result<RawEventRef<'a>>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.reader.is_eof() {
            return None;
        }
        let offset = self.reader.offset();
        let id = match self.reader.read_u8("event id") {
            Ok(v) => v,
            Err(e) => return Some(Err(e)),
        };

        let payload_res = match id {
            0..=63 => self.reader.read_bytes(1, "byte event payload"),
            64..=127 => self.reader.read_bytes(2, "word event payload"),
            172 => self
                .reader
                .read_bytes(self.event_172_bytes, "event 172 payload"),
            128..=191 => self.reader.read_bytes(4, "dword event payload"),
            192..=255 => match self.reader.read_varint() {
                Ok(len) => {
                    let slice_res = self.reader.read_bytes(len, "variable event payload");
                    if let Ok(slice) = slice_res {
                        if self.auto_detect_version && id == 199 {
                            let (ver_str, _) = decode_ansi_string(slice);
                            if let Some(parsed) = FlVersion::parse(&ver_str) {
                                self.event_172_bytes =
                                    FormatProfile::for_version(Some(&parsed)).event_172_bytes;
                            }
                            self.auto_detect_version = false;
                        }
                    }
                    slice_res
                }
                Err(e) => return Some(Err(e)),
            },
        };

        match payload_res {
            Ok(payload) => {
                let item = RawEventRef {
                    index: self.index,
                    offset,
                    id,
                    payload,
                };
                self.index += 1;
                Some(Ok(item))
            }
            Err(e) => Some(Err(e)),
        }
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
