<div align="center">

# 🐛🥕 openFLP

**FL Studio project files, in Rust.**

Read, inspect, edit, and create `.flp` projects with a standalone Rust API.

[![CI](https://github.com/kiammota/openflp/actions/workflows/ci.yml/badge.svg)](https://github.com/kiammota/openflp/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/openflp.svg)](https://crates.io/crates/openflp)
[![Docs.rs](https://docs.rs/openflp/badge.svg)](https://docs.rs/openflp)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust 1.80+](https://img.shields.io/badge/Rust-1.80%2B-orange.svg)](#requirements)

[Quick start](#quick-start) · [How FLP works](#how-flp-works) · [API reference](#api-reference) · [Benchmarks](#benchmarks) · [Compatibility](#compatibility) · [Documentation](#documentation)

</div>

---

## Overview

OpenFLP exposes FL Studio (`.flp`) projects from FL Studio 10 through 2026.2 as typed Rust data, covering project settings, channels, patterns, notes, playlist clips, mixer routing, automation, sample references, and plugin state.

Unchanged projects round-trip byte for byte. Supported edits preserve unrelated events and opaque plugin data. No FL Studio or Python installation is required at runtime.

## Quick start

```bash
cargo add openflp
```

```rust,no_run
use openflp::patterns::Note;
use openflp::Project;

fn main() -> openflp::Result<()> {
    // Load, inspect, edit, and write to a new path (refuses overwrite by default)
    let mut existing = Project::open("song.flp")?;
    println!("{} BPM | {} channels | {} patterns", existing.tempo(), existing.channels().len(), existing.patterns().len());
    existing.set_tempo_bpm(136.0)?;
    existing.write_file("edited.flp")?;

    // Build a minimal FL Studio 2026 project programmatically
    let mut fresh = Project::new();
    let ch = fresh.add_sampler_channel("Kick", Some("Kick.wav".into()));
    let pat = fresh.add_pattern("Beat");
    fresh.add_note(pat, Note::new(ch, 60, 0, 48))?;
    fresh.add_playlist_pattern_clip(0, pat, 0, 192, 1)?;
    fresh.write_file("new.flp")?;
    Ok(())
}
```

For a fuller creation walkthrough including automation links and mixer settings, see [write_demo](examples/write_demo.rs).

## How FLP works

FL Studio stores projects as little-endian sequential event streams rather than nested trees:

1. **Container (`FLhd` + `FLdt`)**: `FLhd` records the project format word, declared channel count, and PPQ timebase (ticks per quarter note). `FLdt` holds a flat Type-Length-Value (TLV) event stream.
2. **Events and version-dependent layouts**: Each event starts with a 1-byte ID determining payload framing (`1`, `2`, or `4` fixed bytes for IDs `0..=191`, or an LEB128 varint length for `192..=255`). Notable era shifts include `172` (`0xAC`), which changed from `4` bytes to **`3` bytes** in FL `25.2.3+`; text shifting from ANSI / Windows-1252 (`10.0–11.1`) to UTF-16LE (`11.5+`); Playlist clip items growing from `32` to `60`, `80`, and `88` bytes; and Mixer routing moving from fixed `105`/`127`-byte rows to trimmed dynamic arrays (`24.2+`).
3. **Entity relationships**: Channels (`eid 64`) connect to Mixer inserts (`0` = Master) via `mixer_track`, while Pattern notes (`24`-byte records under `eid 65`) target channels via `channel_index`. Playlist items (`eid 233`) reference either channels (`raw_item_id < 0x5000`) or 1-based patterns (`raw_item_id - 0x5000`) and invert 1-based track indices (`default_tracks - track`). Mixer inserts route to other inserts through `eid 235` routing arrays and `eid 225` send gains.
4. **Automation links**: Automation clips (`eid 234`), controller links (`eid 227`), remote MIDI links (`eid 226`), and initial parameter entries (`eid 216`/`225`) address controls via a packed 32-bit `(place << 16) | param_id`. Depending on `place`, targets map to channels (`< 0x4000`), global project controls (`0x4000`), or mixer inserts/slots (`>= mixer_place_base`, shifting from `0x2000` before FL `24.2` to `0x7000` afterward).
5. **Plugin states and sample references**: Instruments and mixer slots pair an internal plugin name (`eid 201`) with a binary payload (`eid 213`). Third-party VST2/VST3/CLAP plugins wrap metadata and state in `"Fruity Wrapper"` TLV sub-chunks (UID, name, binary path), while native Image-Line plugins use proprietary blobs. Samples store filesystem paths or portable FL macros (`%FLStudioFactoryData%`, etc.) in `eid 196`.
6. **How OpenFLP handles data**: Binary framing, `0xAC`, string encodings, playlist record sizes (`32/60/80/88B`), mixer routing, and core automation structures are **confirmed** on real files; FL `10.0–10.8` edge cases and FL `2026.2` (`25` mixer slots) remain **inferred / synthetic** pending real samples, and proprietary native plugin DSP internals remain opaque (`Arc<[u8]>`). OpenFLP retains the complete raw event stream, non-minimal varints, extra header/trailing bytes, and shared `Arc<[u8]>` plugin blobs so unchanged files emit byte-identical output and edited files patch only modified sections in place.

See [docs/FORMAT_SPEC.md](docs/FORMAT_SPEC.md) for exact offsets, event ID tables, and cross-entity addressing rules.

## API reference

Full item documentation lives in Rustdoc ([docs.rs/openflp](https://docs.rs/openflp)), organized by responsibility:

| Responsibility | Primary entrypoints & types | Key behavior |
| --- | --- | --- |
| Project loading & inspection | `Project::{open, open_with_options, from_bytes, parse_with_options}`, `ProjectInfo`, `Project::{tempo, ppq, raw_events}` | Validates `ParseLimits` prior to allocation; retains uncataloged events and diagnostics |
| Project creation & editing | `Project::{new, new_for_series, new_for_version, set_tempo_bpm, set_ppq, set_song_mode, add_sampler_channel, add_pattern, add_note, add_playlist_pattern_clip, add_playlist_channel_clip, add_automation_clip, link_automation}` | `add_playlist_*` enables Song mode on new projects; updates header/profile consistency automatically |
| Channels & samplers | `Channel`, `ChannelType`, `ChannelParams`, `ChannelEnvelope`, `ChannelEcho`, `ChannelPolyphony`, `ChannelTracking`, `ChannelAdjust`, `RgbColor` | `set_volume`/`set_pan` sync raw integers; unparsed struct tail slices remain preserved |
| Patterns & notes | `Pattern`, `Note`, `PatternControllerEvent`, `NOTE_RECORD_BYTES` | `24`-byte note records with slide (`0x0008`), portamento, mute, velocity, pan, fine pitch, Mod X/Y |
| Playlist & markers | `Arrangement`, `PlaylistItem`, `PlaylistClipKind`, `PlaylistTrack`, `PlaylistTrackLink`, `PlaylistPerfSettings`, `PlaylistView`, `TimeMarker`, `TimeMarkerAction` | Enforces version bounds (`UnsupportedWrite` for fades/gain on `V32` or stretch on `< 24.2`) |
| Mixer inserts & routing | `Mixer`, `MixerInsert`, `MixerSlot`, `MixerSend`, `MixerParamRecord` | Master at `0`; flags (`is_enabled`, `is_fx_enabled`, `dock_mode`); dynamic `0..=24` slots in `26.2` |
| Automation & links | `AutomationClip`, `AutomationPoint`, `AutomationCurveMode`, `AutomationLfo`, `AutomationTarget`, `AutomationLink`, `LinkKind`, `RemoteControllerLink`, `InitControlEntry` | Encodes/decodes packed `(place << 16) \| param_id` for `0x2000` and `0x7000` eras |
| Plugins & samples | `PluginState`, `PluginKind`, `FruityWrapperInfo`, `SampleReference`, `PathMacro` | Zero-copy `Arc<[u8]>` plugin state; decodes `Fruity Wrapper` TLV tags `52`/`54`/`55` |
| Serialization & writing | `Project::{to_bytes, to_bytes_with_options, write_to, write_file, write_file_with_options}`, `WriteOptions` | Non-destructive diff patcher; `allow_overwrite: false` default (`create_new`); sibling atomic replace when `true` |
| Profiles, diagnostics & limits | `FlVersion`, `VersionSeries`, `FormatProfile`, `compatibility_matrix`, `ParseOptions`, `ParseLimits`, `Diagnostic`, `DiagnosticCode`, `Severity`, `OpenFlpError` | Emits `PostKnownVersion` above `26.2`; explicit `UnsupportedWrite` / `LimitExceeded` errors |

## Benchmarks

Reported `cargo bench` throughput in MiB/s. Creation is reported in milliseconds.

| Project | Read | Lossless write | Edited write | Round-trip | Create |
| --- | ---: | ---: | ---: | ---: | ---: |
| Small · 64 notes | 784.7 | 814.1 | 516.2 | 308.0 | 4.260 ms |
| Medium · 2k notes | 590.7 | 435.2 | 420.1 | 283.9 | 7.164 ms |
| Large · 20k notes | 799.0 | 855.7 | 722.5 | 514.6 | 10.910 ms |

Results depend on hardware and workload. Run locally with `cargo bench`.

### Real-file validation

| Check | Result |
| --- | --- |
| Multi-corpus parsing | **1,490 / 1,490** (`1,394` user corpus + `56` Downloads + `37` FL 10 stock + `2` `openflptests` + `NewStuff.flp`) |
| Byte-identical round-trip | **1,490 / 1,490** |
| Controlled edits | `44 / 44` primary user projects + `4 / 4` Downloads primary + `37 / 37` FL 10 stock + `2 / 2` `openflptests` |
| FL Studio CLI & GUI checks | Verified across **FL Studio 10 (`10.0.0.9`)** (`FL.exe` GUI/save/WAV) and **FL Studio 2026 (`26.2.3.5893`)** (`/R /Ewav` & GUI open/save) |
| User corpus throughput | `12,856.43 MiB` · `4,587,023` events (`~391 MiB/s` release validation) |

Selected created and edited projects also rendered to PCM WAV in both FL Studio `10.0.0.9` and FL Studio `26.2.3.5893`. Visual inspection of every DAW UI knob remains separate from lossless round-trip and WAV rendering.

## Compatibility

| FL Studio | Read / lossless | Edit / create |
| --- | --- | --- |
| 10 | Real files: `10.0.0`–`10.0.9` (+ `4.0.1`–`9.8.0`) | FL 10 (`10.0.0.9`) GUI/save/WAV verified |
| 11–12 | Real files: `11.1.0`, `12.1.0` | Controlled edits opened/saved in `26.2.3` |
| 20 | Real files (through `20.9.2`) | Controlled edits & `Fl20` creation WAV-rendered |
| 21 | Real files (`21.2.1.3859`) | Controlled edits & LFO/PlaylistView verified |
| 2024 | Real files | Template editing WAV-rendered |
| 2025 | Real files (`25.1.6`, `25.2.3`) | Controlled edits WAV-rendered (`4/56` trial-XOR files warn cleanly) |
| 2026 / 2026.1 | Real files (`26.1.1`, `26.1.7`) | Controlled edits, creation & WAV renders verified |
| 2026.2 | Real `26.2.3.5893` open/save/12-slot files | `26.2.3.5893` 12-slot creation WAV-rendered (`exit=0`) |
| Later versions | Best effort with diagnostics | Restricted |

See the [full compatibility matrix](docs/COMPATIBILITY.md) for evidence, FL Studio / FL64 differential checks, PyFLP comparison results, and limitations.

## Safety

- `#![forbid(unsafe_code)]` and configurable parsing and writing limits (`ParseLimits`, `WriteOptions`).
- Unknown events, extra bytes, and opaque plugin state are preserved on lossless round-trip; unsupported direct mutations fail explicitly with `OpenFlpError::UnsupportedWrite`.
- Overwriting requires explicit opt-in (`allow_overwrite: true`). Platform-specific guarantees and plugin limits are described in [Plugins and limits](docs/PLUGINS_AND_LIMITS.md).

## Requirements

- Rust 1.80 or newer.
- No required runtime dependencies.
- Optional `serde` feature for serialization of the Rust model:

```toml
[dependencies]
openflp = { version = "1.0.4", features = ["serde"] }
```

## Examples and development

```bash
cargo run --example inspect_flp -- path/to/project.flp
cargo run --example dump_json --features serde -- path/to/project.flp
cargo run --example write_demo -- out_created.flp
cargo run --release --example validate_corpus -- --roundtrip path/to/projects
```

```bash
cargo test --all-features
cargo clippy --all-targets --all-features -- -D warnings
cargo doc --no-deps --all-features
python -m pytest python
```

Python tools under `python/` are optional and used for development and differential testing.

## Documentation

- [API reference](https://docs.rs/openflp)
- [Format specification](docs/FORMAT_SPEC.md)
- [Compatibility matrix](docs/COMPATIBILITY.md)
- [Plugins and limits](docs/PLUGINS_AND_LIMITS.md)
- [Contributing](CONTRIBUTING.md)
- [Changelog](CHANGELOG.md)

## Contributing

Small, authorized fixtures with known settings and reproducible discrepancies are welcome. Keep private projects and proprietary plugin data out of public fixtures. Follow the investigation and testing guidelines in [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE). OpenFLP is an independent project and is not affiliated with Image-Line.
