# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.0.11] - 2027-01-07

### Fixed

- Decode and write channel echo ping-pong and fat flags using their correct bits.

## [1.0.10] - 2027-01-07

### Fixed

- Preserve reserved playlist clip bytes when editing records.

## [1.0.9] - 2027-01-07

### Fixed

- Resolve parameter records for the trailing Current mixer insert at place 501.

## [1.0.8] - 2027-01-07

### Fixed

- Keep mixer I/O settings with the insert preceding the next header.

## [1.0.7] - 2027-01-07

### Fixed

- Restrict mixer header detection to the mixer section, avoiding interference with channel events and empty trailing inserts.

## [1.0.6] - 2027-01-07

### Fixed

- Read and write the LFO at the correct offset when a real FL Studio automation clip has no envelope points.

## [1.0.5] - 2027-01-07

### Fixed

- Associate mixer headers with the correct insert in FL Studio files while retaining support for the previous writer layout.

## [1.0.4] - 2026-12-31

### Added

- **FL Studio trial obfuscation diagnostic (`project`)**: Emits an explicit non-fatal `Warning` diagnostic when an `.flp` combines empty `eid 200` (`LicenseKey`) with scrambled `eid 37 != 1`, warning callers while preserving raw bytes losslessly on round-trip.
- **`PlaylistView` helpers (`playlist`)**: Added `PlaylistView::scroll_x_exact()` and `PlaylistView::track_height()` alongside fixed 28-byte viewport decoding.

### Fixed

- **FL Studio 10, 11/12, 21 & 26.x real-corpus regression fixes (`events`, `versions`, `playlist`, `automation`, `project`, `writer`)**:
  - Fixed mixer effect slot decoding & serialization order (`eid 98`): real FL Studio `12.5–26.2.3` emits slot body events (`201`, `212`, `213`, `203`, `128`, `155`) **before** the slot's closing `eid 98(slot_idx)` rather than after. Previously Slot 0 of populated inserts was dropped into `pending_plugin_name` and subsequent slots shifted off-by-one; both real post-slot `98` and legacy synthetic pre-slot `98` are now handled accurately, and `writer.rs` emits real FL post-slot order (along with `eid 53` `MixerInsertSlotCount` for `FL 26.2+`).
  - Extended `FlVersion::uses_legacy_mixer_slots` to `< 12.5` (matching real `11.1.0` and `12.1.0` files that omit `eid 98`) and cataloged `eid 91` (`PatternStep`, confirmed FL 10/11 Step Sequencer dot `(channel_u8 << 8) | step_u8`).
  - Fixed `PlaylistItems` (`eid 233`) track decoding when upper 16 bits of `[12..16]` carry clip group IDs (`Adam Szabo` `12.1.0` & `26.2.3`) and fixed `PlaylistView` (`eid 242`) 28-byte viewport offsets (`scroll_x` `f64 @ 4..12`, `zoom_x` `f64 @ 12..20`, `scroll_y` `i32 @ 20..24`).
  - Fixed `parse_automation_lfo` (`eid 234`) and `AutomationClip::new` to parse the real FL 9–26 sub-envelope tail layout (`sub_env_count` at `tail[44..48]` followed by `sub_env_count * 24` inline points and the 36B/40B LFO block), restoring `AutomationLfo` decoding on real FL 9–26 projects (`reagge.flp`, `SeamlessR`, `Adam Szabo`, `mariposas ou borboletas.flp`, and `Fl2025/2026` clips).
  - Updated FL Studio `4.0.1`–`10.0.9` legacy profile dimensions, `16B`/`22B` playlist tracks, legacy `201`+`212`+`213` mixer slots, and `eid 66` legacy tempo writing validated directly in `FL Studio 10.0.0.9`.

### Validation

- Validated **1,490 / 1,490** real `.flp` files across `openflptests` (`2`), `FL Studio 10\Data\Projects` (`37`), `NewStuff.flp` (`1`), `Downloads` (`56`, including `21.2.1.3859` & `25.2.3`), and `projetos fl studio` (`1,394`, including `lynx\reagge\reagge.flp`): **100% parsing and byte-for-byte lossless round-trip**.
- Verified controlled & isolated edits and WAV renders in real **FL Studio 10 (`10.0.0.9`)** (`created_fl10.flp`, `edited_newstuff.flp`) and **FL Studio 2026 (`26.2.3.5893`)** (`created_fl26_12slots.flp` `exit=0` -> `1.85s` WAV, `edited_reagge.flp` `exit=0` -> `171.58s` WAV).

## [0.1.2] - 2026-12-31

### Changed

- Accelerated event framing, varints, string decoding and fixed-size semantic records. Reuse identical small payloads and avoid repeated plugin-state parsing.
- Improved mixer lookup and routing with bounded preallocation and portable safe Rust.
- Added streaming throughput measurements and regression coverage for large mixer event counts and string boundaries.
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
