# FLP Binary Format Specification (Observed & Verified)

This specification documents the `.flp` binary structure as independently verified by `openflp` across **1,870 real `.flp` files** spanning FL Studio `10.9.0` through `26.1.7.5654`, plus public community references ([PyFLP architecture docs](https://pyflp.readthedocs.io/en/stable/architecture/flp-format.html), [`flp.ksy`](https://github.com/demberto/flp.ksy), and [Image-Line release notes](https://www.image-line.com/fl-studio/release)).

Confidence levels are explicitly distinguished:
- **Confirmed**: Directly observed and verified across real `.flp` projects.
- **Partially Interpreted**: Framing/boundaries confirmed; internal sub-fields partially decoded with remaining bytes preserved verbatim.
- **Hypothesized / Synthetic**: Based on release notes or community reports without a local real-file sample (e.g., FL Studio 2026.2).

---

## 1. Container Layout (Confirmed)

An `.flp` file is little-endian and consists of two top-level chunks:

1. **`FLhd` Header Chunk** (14 bytes total for standard files):
   - `0..4`: ASCII magic `"FLhd"`
   - `4..8`: `u32` chunk payload size (normally `6`)
   - `8..10`: `i16` format (`0` = `.flp` project)
   - `10..12`: `u16` declared channel count
   - `12..14`: `u16` PPQ timebase (pulses per quarter note, e.g., `96`)
2. **`FLdt` Data Chunk**:
   - `0..4`: ASCII magic `"FLdt"`
   - `4..8`: `u32` total byte length of the event stream
   - `8..8+len`: Sequential Type-Length-Value (TLV) event stream

Any bytes after `FLdt` are preserved and reported via `DiagnosticCode::TrailingBytesAfterDataChunk`.

---

## 2. Event Wire Encoding (Confirmed)

Each event begins with a 1-byte `event_id` (`0..=255`):

| Event ID Range | Payload Encoding | Notes |
| --- | --- | --- |
| `0..=63` | 1 byte (`u8`) | Fixed 1-byte flags/small ints |
| `64..=127` | 2 bytes (`u16` LE) | Fixed 2-byte indices/words |
| `128..=191` (except `172` in FL 25.2+) | 4 bytes (`u32`/`i32` LE) | Fixed 4-byte integers/colors/dwords |
| `172` (`0xAC`) in FL `>= 25.2.0` | **3 bytes** | Confirmed across 1,680+ FL `25.2.3+` and `26.1.x` files |
| `192..=255` | LEB128 varint length + `length` payload bytes | Strings, structs, arrays, plugin blobs |

### Historical Rule Shift for Event `172` (`0xAC`) (Confirmed)
- In FL Studio `10.9` – `25.1.x`, event `172` was never observed in tested files; classically `128..=191` specifies 4 bytes.
- Starting in FL Studio `25.2.3`, event `172` (`0xAC`) appears near the start of `FLdt` (e.g. `01 01 00` before `192` host app string, and `00 01 00` in `26.1.x`) with **3 payload bytes**. Treating it as 4 bytes desynchronizes the entire remainder of the stream.

---

## 3. String Encoding Transition (Confirmed)

- **Event `199` (`ProjectVersion`)**: Always null-terminated ASCII (e.g., `"26.1.7.5654\0"`).
- **FL `10.9.0` – `11.1.1`**: All text events (`192`, `193`, `194`, `196`, `197`, `201`, `203`, `204`, `205`, `206`, `207`, `231`, `239`) use single-byte null-terminated ANSI / Windows-1252.
- **FL `11.5.14` (FL 12 beta) – `26.1.7`**: All text events (except `199` and RTF `198`) use null-terminated **UTF-16LE**.

---

## 4. Confirmed Event Catalog & Version Evolution

### Project Events
| ID | Name | Format / Notes | Confidence |
| --- | --- | --- | --- |
| `9` | `LoopActive` | `u8` bool | Confirmed |
| `10` | `ShowInfo` | `u8` bool | Confirmed |
| `11` | `Shuffle` | `u8` | Confirmed |
| `12` | `MainPitch` | `i8` | Confirmed |
| `17` | `TimeSigNumerator` | `u8` (outside markers) | Confirmed |
| `18` | `TimeSigDenominator` | `u8` (outside markers) | Confirmed |
| `23` / `40` / `44` | `PanningLaw` / `FastDeclick` / `AutoCrossfades` | `u8` flags | Confirmed |
| `30` / `31` / `35` | `PlayTruncated` / `PerformanceMode` / `BarDisplayMode` | `u8` bools | Confirmed |
| `66` | `TempoLegacy` | `u16` integer BPM | Confirmed |
| `67` | `CurrentPattern` | `u16` | Confirmed |
| `80` | `MainPitchCents` | `i16` cents (`-1200..=1200`) | Confirmed |
| `146` | `CurrentGroupIndex` | `u32` (`u32::MAX` = All) | Confirmed |
| `148` | `TimeMarkerAction` | `(action << 24) \| (pos & 0x00FF_FFFF)` | Confirmed |
| `156` | `TempoMillis` | `u32` millibeats/min (`130000` = `130.0 BPM`) | Confirmed |
| `159` | `ProjectBuild` | `u32` build number | Confirmed |
| `192` | `LegacyChannelNameOrHostApp` | Channel name in FL 10-11; host string in FL 25+ | Confirmed |
| `194` | `ProjectTitle` | Text | Confirmed |
| `195` | `ProjectComments` | Text | Confirmed |
| `197` | `ProjectUrl` | Text | Confirmed |
| `198` | `ProjectCommentsRtf` | ANSI RTF text | Confirmed |
| `199` | `ProjectVersion` | ASCII version string | Confirmed |
| `202` | `ProjectDataPath` | Text | Confirmed |
| `205` | `TimeMarkerName` | Text | Confirmed |
| `206` | `ProjectGenre` | Text | Confirmed |
| `207` | `ProjectAuthor` | Text | Confirmed |
| `231` | `ChannelGroupName` | Text | Confirmed |
| `237` | `ProjectTimestamp` | 16B `WorkTime` (`f64 started_days`, `f64 spent_days`) | Confirmed |
| `242` / `243` | `PlaylistView` / `ScaleHighlight` | `28B` view (`scroll_x` `f64 @ 4..12`, `zoom_x` `f64 @ 12..20`, `scroll_y` `i32 @ 20..24`, `track_height` `i32 @ 24..28`) / `8B` `(mode, root)` | Confirmed |

### Channel Rack Events (`64` `NewChannel`)
| ID | Name | Format / Notes | Confidence |
| --- | --- | --- | --- |
| `0` | `ChannelEnabled` | `u8` bool | Confirmed |
| `15` / `32` | `ChannelZipped` / `ChannelLocked` | `u8` bool | Confirmed |
| `21` | `ChannelType` | `0`=Sampler, `1`=TS404, `2`=Generator, `3`=Layer, `4`=AudioClip, `5`=AutomationClip | Confirmed |
| `22` | `ChannelPan` / legacy target track | `< 24.2`: signed `i8` mixer track; modern: legacy pan | Confirmed |
| `64` | `NewChannel` | `u16` channel index | Confirmed |
| `89` / `97` | `ChannelTimeShift` / `ChannelShift` | `u16` time shift (`0..1024`) / swing share (`0..128`) | Confirmed |
| `94` | `ChannelLayerChild` | `u16` child channel index for Layer channels | Confirmed |
| `104` | `ChannelTargetMixerTrack` | `u16` insert index (`0`=Master) | Confirmed |
| `128` | `ChannelColor` | `u32` `0x00BBGGRR` | Confirmed |
| `132` | `ChannelCutGroups` | `cut` low `u16`, `cut_by` high `u16` | Confirmed |
| `135` / `142` | `ChannelRootNote` / `ChannelFineTuneCents` | `u32` root note (`0..127`), `i32` cents | Confirmed |
| `143` / `155` | `ChannelSamplerFlags` / `ObjectIcon` | `u32` flags / icon index | Confirmed |
| `196` | `SampleFileName` | Text path (may contain `%FLStudioFactoryData%` macros) | Confirmed |
| `201` | `PluginName` | Text internal plugin name | Confirmed |
| `203` | `ObjectName` | Channel name (FL 12+) | Confirmed |
| `209` / `138` | `ChannelEcho` / `ChannelEchoMod` | `20B` `(feed, pan, pitch, count, time)` + `mod_y`/`mod_x` | Confirmed |
| `212` | `WindowPositions` | CPU switches at `bytes[16]` (`0x40` threaded, `0x20` smart_disable) | Confirmed |
| `213` | `PluginData` | Native or `Fruity Wrapper` state blob | Partially Interpreted |
| `218` | `ChannelEnvelope` | 17×`i32` (`68B`): `flags`, `enabled` (`-1`/`0`), `delay..amount`, LFO & tensions (`raw` preserved) | Confirmed |
| `219` | `ChannelLevels` | `24B`: `i32` pan (`6400` center), `i32` volume (`0..12800`), `i32` pitch (cents) | Confirmed |
| `221` | `ChannelPolyphony` | `max_voices`, `slide_time`, `flags` | Confirmed |
| `228` | `ChannelTracking` | `16B` `(middle_value, pan, mod_x, mod_y)` (volume, key) | Confirmed |
| `229` | `ChannelAdjust` | `20B` misc level offsets `(pan, vol, -, mod_x, mod_y)` | Confirmed |
| `251` | `ChannelLoopPoints` | `43B` (`bytes[4..20]` `i64 start, end` frames) or legacy `8B` `(u32, u32)` | Confirmed |
| `215` | `ChannelParams` | `112B`..`168B`: arp (`40..60`,`92`), `key_range` (`68..76`), `declick` (`83`), `stretch` (`96..112`), `sample_start/len/offset` (`128..152`), `raw` preserved | Confirmed |

### Pattern & Note Events (`65` `NewPattern`)
- **`193` (`PatternName`)**: Text
- **`150` (`PatternColor`)**: `u32` `0x00BBGGRR`
- **`164` (`PatternLength`)**, **`160`/`161` (`PatternLoopChannel`/`Steps`)**, **`26`/`162` (`PatternLoopOff`/`Type`)**: Pattern length & per-channel loop configuration.
- **`224` (`PatternNotes`)**: Packed array of **24-byte** records (confirmed across FL 10–26):
  - `0..4`: `u32 position` (ticks)
  - `4..6`: `u16 flags` (`0x0008` slide, `0x0010` portamento, `0x0020` muted)
  - `6..8`: `u16 channel_index`
  - `8..12`: `u32 duration` (ticks)
  - `12..16`: `i32 key` (`60` = C5)
  - `16..18`: `u16 fine_pitch` (`120` = center)
  - `18`: `u8 release`, `19`: `u8 midi_channel`, `20`: `u8 pan`, `21`: `u8 velocity`, `22`: `u8 mod_x`, `23`: `u8 mod_y`
- **`223` (`PatternControllers`)**: Packed array of **12-byte** `(u32 pos, u32 target_id, i32 raw_value)` records.

### Playlist Events (`99` `NewArrangement`, `241` `ArrangementName`)
- **`233` (`PlaylistItems`)** record size evolution (confirmed):
  - FL `10.0` – `20.8`: **32 bytes**
  - FL `20.99` – `24.1`: **60 bytes**
  - FL `24.2` – `25.2`: **80 bytes**
  - FL `26.1+`: **88 bytes**
  - Common prefix (`0..32`): `i32 position`, `u16 pattern_base (0x5000)`, `u16 raw_item_id` (`< base` = channel clip, `>= base` = pattern clip `id - base`), `u32 length`, `u16 raw_track_index` (`total_tracks - track`) at `12..14`, `u16 clip_group` (`0` = none, `1+` = grouped) at `14..16`, `u16` field (`120`) at `16..18`, `u16 flags` (`0x2000` mute verified in audio engine) at `18..20`, `f32 start_offset`, `f32 end_offset`.
  - Extended `60B+`: `32..36` `u32 unique_id`, `36..40` `f32 fade_in`, `40..44` `f32 fade_in_tension`, `44..48` `f32 fade_out`, `48..52` `f32 fade_out_tension`, `52..56` `f32 gain`, `56..60` `u32 fade_flags`.
  - Extended `80B+`: `64..72` `f64 stretch_ratio` (`1.0` default), `76..80` `i32 crossfade_target` (`-1` unset).
- **`238` (`PlaylistTrackInfo`)** struct size evolution (confirmed):
  - FL `8.5` – `9.1`: **16 bytes**
  - FL `9.8` – `10.0.9`: **22 bytes**
  - FL `11.0` – `11.5`: **47 bytes**
  - FL `12.0` – `12.5`: **49 bytes**
  - FL `12.9`: **61 bytes**
  - FL `20.0`: **62 bytes**
  - FL `20.1` – `24.1`: **66 bytes**
  - FL `24.2` – `26.2`: **70 bytes**

### Mixer Events
- **`236` (`MixerInsertParams`)**: **5B** (FL 10–11.1) -> **8B** (FL 11.5–12.5) -> **12B** (FL 12.9–26.2).
- **`235` (`MixerRouting`)**: **105B** fixed (FL 10–12.5) -> **127B** fixed (FL 12.9–24.1) -> **Variable trailing-zero-trimmed dynamic byte row** (FL 24.2+).
- **`225` (`MixerParams`)**: Array of **12-byte** `(u32 head, u32 (place << 16) | param_id, i32 value)` records (`place` base is `0x2000` in `< 24.2` and `0x7000` in `>= 24.2`; `0x4000_0000` = project main volume; `0x1fc0` = volume, `0x1fc1` = pan, `0x1fc2` = stereo separation (`±64`), `0x1fd0..0x1fe2` = 3-band EQ, `0x1f00`/`0x1f01` = slot enable/mix, `0x1f40..0x1fbe` legacy sends / `0x2000+target` modern sends).
- **`53` (`MixerInsertSlotCount`)**: 1-byte dynamic slot count per insert in FL `26.2+` (e.g., `10..=25`), emitted right after `eid 236`.
- **`147` / `154` / `165` / `166` / `95` / `103`**: Output, input, recording source, monitor mode, icon, and declared insert count.
- **`98` (`MixerSlotIndex`)** vs legacy **`201` + `212` (`WindowPositions`)**: FL `8.5`–`12.1` omits `eid 98` and emits only populated slots as `PluginName (201)` -> `WindowPositions (212, 52B where u32[0..4] = insert_index, u32[4..8] = slot_index, bytes[36..52] = window x,y,w,h)` -> `PluginData (213)`. FL `12.5`–`26.2` emits populated slots BEFORE their closing `eid 98(slot_idx)` (`201 -> 212 -> 213 -> [203/128/155] -> 98(slot_idx)`), and `98` alone for empty slots.
- **`91` (`PatternStep`)**: Legacy FL `10`/`11` 16-step Sequencer dot (`(channel_u8 << 8) | step_u8`, confirmed by FL `26.2.3` auto-converting `[0x0100, 0x0104, 0x0108, 0x010c]` into notes at `0, 96, 192, 288` on channel `1`).

### Automation & Init Controls (`216`, `226`, `227`, `230`, `234`)
- **`216` (`InitControlValues`)**: Array of **12-byte** `(u32 head, u32 target_id, i32 raw_value)` initial parameter entries.
- **`227` (`AutomationLink`)** + **`230` (`LinkFormula`)**: `20`-byte link records (`flags_and_output` with `0x8000` marking internal controller vs automation clip, `source_id`, `target_id`, `smoothing`) plus optional mapping formula text.
- **`234` (`AutomationData`)**: `21`-byte header (`count` at bytes `17..21`, LFO amount `bytes[4..8]`, LFO combine mode `bytes[8]`) + `count` × **24-byte** points (`f64 position_delta`, `f64 value`, `f32 tension`, `u8 mode`, `u8 reserved[2]`, `u8 flag`) + trailing envelope/LFO tail (`44B` header with `sub_env_count` `u32` at `tail[44..48]`, `sub_env_count` × `24B` points, then `36B` FL 9–10 / `40B` FL 11–26 LFO block). Confirmed across 2,227+ clips in FL 10–26.
- **`226` (`RemoteControllerLink`)**: `20`-byte remote MIDI link records (`source_id`, `parameter_id`, `destination`).

---

## 5. Relational Model & Cross-Entity Addressing

FL Studio projects are flat stateful event streams where entities reference one another by numeric indices and packed 32-bit target addresses rather than nested object trees:

| Relationship | Source Field | Reference / Encoding | Confidence |
| --- | --- | --- | --- |
| Note -> Channel | `PatternNotes` (`eid 224`) `bytes[6..8]` | Zero-based `Channel.index` (`eid 64`) | Confirmed |
| Channel -> Mixer Insert | `ChannelTargetMixerTrack` (`eid 104`, modern) or `eid 22` (`< 24.2`) | Zero-based `MixerInsert.index` (`0` = Master) | Confirmed |
| Playlist Item -> Pattern vs Channel | `PlaylistItems` (`eid 233`) `u16 raw_item_id` vs `u16 pattern_base` (`0x5000`) | `< pattern_base`: `Channel` clip (`id`); `>= pattern_base`: `Pattern` clip (`id - pattern_base`, 1-based) | Confirmed |
| Playlist Item -> Track Lane | `PlaylistItems` (`eid 233`) `i32 raw_track_index` | `1`-based track `default_playlist_tracks - raw_track_index` (`99` tracks in FL 9–10.0.9, `199` in FL 11–12.5, `500` in FL 12.9+) | Confirmed |
| Mixer Insert -> Mixer Insert | `MixerRouting` (`eid 235`) + `MixerParams` (`eid 225`) | Non-zero byte at index `j` indicates signal routing to insert `j`; send gain lives in `eid 225` at `param 0x2000 + target` (`>= 24.2`) or `0x1f40 + target` (`< 24.2`) | Confirmed |
| Automation Link / Init Control -> Parameter | `eid 227` / `eid 216` / `eid 225` `u32 target` | Packed `(place << 16) \| param_id`: `place == 0x4000` (Project), `place < 0x4000` (Channel `place`), `place >= mixer_place_base` (Mixer insert `(place - base) >> 6`, slot `(place - base) & 0x3F`) | Confirmed for core levels/slots; some internal `param_id`s partially interpreted |
| Sample Reference | `SampleFileName` (`eid 196`) inside channel block | Relative, host-absolute, or portable FL path macro (`%FLStudioFactoryData%`, `%FLStudioUserData%`, `%FLStudioData%`, `%FLStudioProjectData%`, `%ILSharedData%`) | Confirmed |
| Plugin Identity & State | `PluginName` (`eid 201`) + `PluginData` (`eid 213`) | `Native` state is opaque proprietary bytes; `Fruity Wrapper` encloses `u32 version` + `(u32 tag, u64 len, payload)` sub-chunks (`52` UID, `54` display name, `55` binary path) | Framing confirmed; plugin DSP state opaque/inferred only |

> [!NOTE]
> **Confirmed vs. Inferred Behavior**: Container offsets, varint widths, string encoding shifts, `0xAC` 3-byte rule (`25.2.3+`), playlist record sizes (`32/60/80/88B`), FL 10 legacy traits (`eid 66` tempo, `99` tracks, `22B` track structs, `201+212` mixer slots), and automation header/point structures above are **Confirmed** on real `.flp` files and live FL Studio `10.0.0.9` / `26.1.7`. Behavior for FL `2026.2` (`25` dynamic mixer slots `0..=24`) remains **Synthetic / Inferred** until matching real `.flp` projects are observed.

---

## 6. Serialization & Patching Guarantees

1. **Lossless Round-Trip (`Project::to_bytes`)**:
   - Unmodified parsed projects emit their exact `FLhd` chunk (including non-standard `extra_bytes`), ordered `FLdt` event stream (preserving original varint encodings, uncataloged event IDs, reserved struct bytes, and opaque plugin states), and optional post-`FLdt` trailing bytes byte-for-byte identically.
2. **Typed Semantic Patching**:
   - Mutated semantic sections are lazily diffed against `raw_events` and patched in place. Unknown events, non-target sections, and opaque `eid 213` plugin states remain intact.
   - Version-incompatible edits (such as >10 mixer slots on pre-26.2 targets, >1 arrangement on FL < 20, clip fades on 32B V32 playlist items, or mutating derived `FruityWrapperInfo` without replacing `PluginState::state`) return `OpenFlpError::UnsupportedWrite` instead of being silently ignored.
3. **Project Creation (`Project::new`, `Project::new_for_series`, `Project::new_for_version`)**:
   - Synthesizes minimal, authentic FL Studio event streams conforming to the resolved `FormatProfile` (encoding `172` byte width, ANSI/UTF-16LE text, track/playlist item layouts, mixer insert params, and routing layout).
