# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.2] - 2026-12-31

### Fixed

- **FL Studio 11/12 & 26.2.3 stress-test fixes (`events`, `versions`, `playlist`, `project`, `writer`)**:
  - Fixed mixer effect slot decoding & serialization order (`eid 98`): real FL Studio `12.5–26.2.3` emits slot body events (`201`, `212`, `213`, `203`, `128`, `155`) **before** the slot's closing `eid 98(slot_idx)` rather than after. Previously Slot 0 of populated inserts was dropped into `pending_plugin_name` and subsequent slots shifted off-by-one; both real post-slot `98` and legacy synthetic pre-slot `98` are now handled accurately, and `writer.rs` emits real FL post-slot order (along with `eid 53` `MixerInsertSlotCount` for `FL 26.2+`).
  - Extended `FlVersion::uses_legacy_mixer_slots` to `< 12.5` (matching real `11.1.0` and `12.1.0` files that omit `eid 98`) and cataloged `eid 91` (`PatternStep`, confirmed FL 10/11 Step Sequencer dot `(channel_u8 << 8) | step_u8`).
  - Fixed `PlaylistItems` (`eid 233`) track decoding when upper 16 bits of `[12..16]` carry clip group IDs (`Adam Szabo` `12.1.0` & `26.2.3`) and fixed `PlaylistView` (`eid 242`) 28-byte viewport offsets (`scroll_x` `f64 @ 4..12`, `zoom_x` `f64 @ 12..20`, `scroll_y` `i32 @ 20..24`, plus `scroll_x_exact()` / `track_height()` helpers).
  - Fixed `parse_automation_lfo` (`eid 234`) to parse the real FL 9–26 sub-envelope tail layout (`sub_env_count` at `tail[44..48]` followed by `sub_env_count * 24` inline points and the 36B/40B LFO block), restoring `AutomationLfo` decoding on real FL 9–26 projects (`reagge.flp`, `SeamlessR`, `Adam Szabo`, and 1,961 `Fl2025/2026` clips).
- **FL Studio 10 compatibility & fidelity (`versions`, `playlist`, `project`, `writer`)**:
  - Updated `FormatProfile::for_version` for pre-FL 11 releases: `default_playlist_tracks = 99` (`< 11.0`, matching empirical `99 - track` clip coordinates `72..=98` in `10.0.0`–`10.0.9`), `playlist_track_bytes = 22` (`9.8.0..11.0`) and `16` (`< 9.8.0`), and `max_mixer_slots = 8` (`< 11.0`).
  - Removed the `47`-byte minimum clamp in `PlaylistTrack::to_bytes` (`target_len = track_bytes.max(16)`) so FL `8.5`–`10.0.9` track serialization writes canonical `16B`/`22B` structs cleanly.
  - Added legacy mixer slot decoding (`SemanticInterpreter`) and serialization (`writer`) for pre-FL 11 projects that omit `eid 98` (`MixerSlotIndex`) and encode populated FX slots as `eid 201` (`PluginName`) + `eid 212` (`WindowPositions`, `[insert_idx, slot_idx, 2]`) + `eid 213` (`PluginData`).
  - Switched pre-FL 11 project creation and missing-tempo edits in `writer.rs` from `eid 156` (`TempoMillis`) to `eid 66` (`TempoLegacy`), matching real `FL Studio 10.0.0.9` (`FL.exe`) behavior which ignores `eid 156` and reads/saves `eid 66`.

### Changed

- Accelerated event framing, varints, string decoding and fixed-size semantic records. Reuse identical small payloads and avoid repeated plugin-state parsing.
- Improved mixer lookup and routing with bounded preallocation and portable safe Rust.
- Added streaming throughput measurements and regression coverage for large mixer event counts and string boundaries.

### Validation

- Validated against **37 / 37** real FL Studio stock `.flp` files (`4.0.1`–`10.0.9`, including `NewStuff.flp` saved by `10.0.9` and `Basic with limiter.flp` saved by `10.0.0`), plus opening, editing, re-saving, and rendering temporary copies (`05_created_fl10`, edited `Basic`, and `NewStuff`) directly in installed `FL Studio 10` (`FL.exe` / `FLEngine.dll 10.0.0.9`).
- All 1,395 local modern FLPs also parsed and round-tripped byte-for-byte. Controlled edits passed on 45 primary projects and 39 selected backups, including 84 isolated tempo edits.
- Windows x86-64 release benchmarks and limitations are documented in [performance results](docs/PERFORMANCE_0.1.2.md).
## [0.1.1] - 2026-12-31

### Fixed

- **Legacy `0x2000` automation & link target decoding (`automation`, `project`)**:
  - `Project::parse_with_options` now passes `profile.mixer_place_base` (`0x2000` in FL `10–24.1`, `0x7000` in `24.2+`) into `AutomationLink::from_arc_with_base`, `RemoteControllerLink::from_arc_with_base`, and `parse_init_controls_with_base`, fixing a bug where FL `< 24.2` mixer/slot automation targets (e.g., `0x2001_1f01`, `0x2106_1f01`) misdecoded as high-index `AutomationTarget::Channel` targets instead of `AutomationTarget::Mixer`.
- **`%ILSharedData%` and macro-prefixed sample paths (`samples`)**:
  - Added `SampleReference::macro_token()` and updated `SampleReference::is_absolute_host_path()` to recognize any leading `%...%` FL Studio path macro (including `%ILSharedData%` observed in real FL `20.9.2` projects) without breaking `0.1.x` `PathMacro` exhaustiveness.

### Validation

- Expanded real-file validation with an FL Studio `20.9.2.2963` (`Fl20`) project (`3,480` events, `127` mixer inserts, `31` populated effect slots, `2` automations, `0x2000` slot links, `305` `32B` playlist clips) confirming lossless round-trip, multi-domain edits (`eid 22` mixer track, `0x2000` slot mix/bypass, notes, playlist, automation), and localized + newly created `Fl20` rendering via `FL64.exe 26.1.7`.

## [0.1.0] - 2026-12-31

### Added

- **Container & Binary Reader (`container`, `reader`, `events`, `error`)**:
  - `#![forbid(unsafe_code)]` clean-room FLP container (`FLhd` / `FLdt`) and event stream parser.
  - Configurable `ParseLimits` (`max_file_bytes`, `max_data_chunk_bytes`, `max_event_payload_bytes`, `max_events`, `max_records_per_event`) validated prior to allocation, checked arithmetic, and bounded LEB128 varints.
  - Ordered raw event stream preserving exact event offsets, original non-minimal varints, extra container header bytes, trailing chunk bytes, and uncataloged events.
  - Context-sensitive `0xAC` (`eid 172`) framing supporting both historical UTF-16LE track names (`<= FL 25.2`) and `3`-byte payloads (`FL 25.2.3+`).
- **Historical Version Detection & Profiles (`versions`, `diagnostics`)**:
  - Support across FL Studio `10` through `2026.2`, distinguishing empirically validated builds from synthetically tested eras (`10.0–10.8`, `26.2`).
  - Explicit `DiagnosticCode::PostKnownVersion` warnings for future versions above `MAX_KNOWN_VERSION` (`26.2`).
  - Public `compatibility_matrix()` describing per-era structures (`Ansi`/`Utf16Le`, `32B`/`60B`/`80B`/`88B` playlist items, `47B`–`70B` track metadata, dynamic vs fixed mixer routing, `0..=24` mixer slots in `26.2`).
- **Semantic Model (`project`, `channels`, `patterns`, `playlist`, `mixer`, `automation`, `plugins`, `samples`)**:
  - Project tempo (`eid 156` milli-BPM and legacy `eid 66`), time signature, PPQ, project info/metadata, markers, and scale highlighting.
  - Channel rack properties (type, name, color, sample reference + FL path macros, mixer routing, polyphony, envelope, echo, tracking, filter/FX levels).
  - Patterns, `24`-byte note records (position, duration, key, velocity, pan, mod X/Y, slide/flags, fine pitch, release), and pattern controller events.
  - Playlist arrangements, track metadata (`PlaylistTrack`), pattern/audio/automation clips (`PlaylistItem`), cuts, offsets, fades, pitch, stretch, and group links.
  - Mixer inserts, sends, slot indices (`0..=24` in FL 2026.2), Master flags, and `eid 225` initial control mappings (volume, pan, stereo separation, slot mix).
  - Automation clips, interpolation curves, tension, LFO parameters, automation links (`eid 225`/`216`), and remote controller links.
  - Native plugin names and `Fruity Wrapper` TLV metadata (`wrapped_name`, `wrapped_path`, `plugin_uid`) with zero-copy `Arc<[u8]>` preservation of proprietary plugin states.
- **Lossless Writing, Typed Editing & Project Creation (`writer`, `WriteOptions`)**:
  - Lossless byte-for-byte round-trip (`Project::to_bytes`, `write_to`, `write_file`) with single-allocation `serialize_stream` pre-sizing (`~24 ms` / `~3.3 GiB/s` on an `80 MiB` FLP).
  - Non-destructive semantic patching for tempo, metadata, markers, channels, pattern notes/controllers, playlist arrangements/items, mixer inserts/sends/slots, automations, and links while leaving untouched events and opaque plugin blobs intact.
  - Programmatic project builder (`Project::new`, `Project::new_for_series`, `Project::new_for_version`) supporting `Fl10` through `Fl2026`, plus `Project::set_song_mode` and automatic Song mode (`loop_active = true`) when placing playlist clips on newly created projects.
  - Safe overwrite protection (`allow_overwrite: false` by default via `create_new(true)`), unique atomic sibling temp staging (`sync_all` + `rename`) when `allow_overwrite: true`, `WriteOptions` bounds checks, and explicit `OpenFlpError::UnsupportedWrite` errors for unsafe opaque mutations (`PluginData`/`FruityWrapperInfo`, `remote_links`, `init_controls`, `unknown_events`, cross-era `FormatProfile` mutation).
- **Tooling, Examples, CI & Benchmarks**:
  - Optional `serde` feature for JSON export (`dump_json`), CLI inspector (`inspect_flp`), write/edit demo (`write_demo`), read-only corpus validator (`validate_corpus`), and throughput benchmarks (`parse_benchmark`).
  - Standalone Python reverse-engineering and differential test suite under `python/` (`pytest`, dev-only; zero runtime dependency).
  - Cross-platform GitHub Actions CI (`ubuntu-latest`, `windows-latest`, `macos-latest`) including dedicated MSRV `1.80.0` verification.
