# openflp

**Independent, lossless FL Studio (`.flp`) container parser, semantic model, and non-destructive binary writer in safe Rust.**

[![CI](https://github.com/kiammota/openflp/actions/workflows/ci.yml/badge.svg)](https://github.com/kiammota/openflp/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/openflp.svg)](https://crates.io/crates/openflp)
[![docs.rs](https://docs.rs/openflp/badge.svg)](https://docs.rs/openflp)
[![MSRV 1.80+](https://img.shields.io/badge/rustc-1.80%2B-informational.svg)](#requirements)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

`openflp` reads, interprets, edits, and creates FL Studio project files (`FL Studio 10` through `2026.2`) without runtime dependencies, external parsers, or a local FL Studio installation.

Unchanged files round-trip byte for byte. Typed edits patch only modified structures while preserving uncataloged events, non-minimal varints, padding, and opaque plugin blobs intact.

---

## Design Guarantees

- **Zero unsafe code**: `#![forbid(unsafe_code)]` crate-wide with checked arithmetic and pre-allocation [`ParseLimits`](https://docs.rs/openflp/latest/openflp/struct.ParseLimits.html).
- **Lossless preservation**: Retains exact raw events, container trailing bytes, unknown IDs, and shared `Arc<[u8]>` plugin payloads without cloning.
- **Explicit semantics**: Unsupported version mutations fail cleanly with `OpenFlpError::UnsupportedWrite`; newer releases emit `DiagnosticCode::PostKnownVersion`; trial-obfuscated streams emit an explicit warning without corrupting raw bytes.
- **Atomic write safety**: Overwrites are rejected by default (`allow_overwrite: false`); opt-in replacement stages and flushes a sibling temporary file before renaming.

---

## Quick Start

```bash
cargo add openflp
```

```rust,no_run
use openflp::patterns::Note;
use openflp::Project;

fn main() -> openflp::Result<()> {
    let mut project = Project::open("song.flp")?;
    println!("{} BPM | {} channels | {} patterns", project.tempo(), project.channels().len(), project.patterns().len());
    project.set_tempo_bpm(136.0)?;
    project.write_file("song_edited.flp")?;

    let mut fresh = Project::new();
    let ch = fresh.add_sampler_channel("Kick", Some("Kick.wav".into()));
    let pat = fresh.add_pattern("Beat");
    fresh.add_note(pat, Note::new(ch, 60, 0, 48))?;
    fresh.add_playlist_pattern_clip(0, pat, 0, 192, 1)?;
    fresh.write_file("created.flp")?;
    Ok(())
}
```

See [examples/write_demo.rs](examples/write_demo.rs) for mixer routing, effect slots, and automation links.

---

## Source Tree

```text
openflp/
├── src/
│   ├── lib.rs            Public crate root, module docs, and re-exports
│   ├── container.rs      FLhd / FLdt container framing and ParseLimits
│   ├── reader.rs         Bounded little-endian, varint, and ANSI/UTF-16LE readers
│   ├── events.rs         TLV event stream parser, EventIter, and KnownEvent catalog
│   ├── versions.rs       Era profiles (FL 10..2026.2) and compatibility matrix
│   ├── diagnostics.rs    Structured parse warnings and DiagnosticCode
│   ├── error.rs          Public error types (UnexpectedEof, LimitExceeded, UnsupportedWrite)
│   ├── project.rs        SemanticInterpreter, Project model, and mutation API
│   ├── writer.rs         Lossless serializer, non-destructive diff patcher, WriteOptions
│   ├── channels.rs       Channel Rack entries, ChannelParams (eid 215), envelopes, colors
│   ├── patterns.rs       Patterns, 24B Piano Roll Note records, controller events
│   ├── playlist.rs       Arrangements, PlaylistItems (32/60/80/88B), tracks, markers, view
│   ├── mixer.rs          Mixer inserts, sends, dynamic routing, effect slots, params
│   ├── automation.rs     AutomationClip, curve modes, sub-envelope LFO, targets, links
│   ├── plugins.rs        Native plugin metadata and Fruity Wrapper TLV sub-chunks
│   └── samples.rs        Sample paths and FL Studio portable path macro resolution
├── docs/
│   ├── FORMAT_SPEC.md        Binary framing, event tables, and verified field offsets
│   ├── COMPATIBILITY.md      Per-version validation matrix and PyFLP benchmarks
│   ├── PLUGINS_AND_LIMITS.md Opaque plugin boundaries, limits, and write guarantees
│   └── PERFORMANCE_0.1.2.md  Parser throughput and allocation measurements
├── examples/             inspect_flp, dump_json, write_demo, validate_corpus
├── tests/                Integration, semantic fidelity, fuzzing, and round-trip suites
├── benches/              Criterion read, write, round-trip, and creation benchmarks
└── python/               MIT reverse-engineering CLI, diff tools, and pytest suite
```

---

## Binary Architecture

FL Studio stores projects as flat little-endian Type-Length-Value streams inside two RIFF-like chunks rather than nested trees:

1. **Container (`FLhd` + `FLdt`)**: `FLhd` carries the project format word, declared channel count, and PPQ timebase; `FLdt` holds sequential raw events.
2. **Event framing**: Event IDs `0..=63` carry `1`-byte payloads, `64..=127` carry `2` bytes, `128..=191` carry `4` bytes (except `eid 172`, which shifted to **`3` bytes** in `FL 25.2.3+`), and `192..=255` use LEB128 varint lengths.
3. **Era shifts**: Text switched from ANSI / Windows-1252 (`10.0–11.1`) to UTF-16LE (`11.5+`); Playlist items grew across `32B`, `60B`, `80B`, and `88B` layouts; Mixer inserts transitioned from `105`/`127` fixed rows to dynamic arrays (`24.2+`) and dynamic FX slot counts (`eid 53` in `26.2+`).
4. **Cross-entity addressing**: Channels (`eid 64`) route to Mixer inserts (`0` = Master); Pattern notes (`eid 65` + `eid 224`) target `channel_index`; Playlist clips (`eid 233`) reference channels (`< 0x5000`) or 1-based patterns (`- 0x5000`) with inverted track indices (`default_tracks - track`). Automation targets (`eid 216`/`225`/`227`) pack `(place << 16) | param_id`, with mixer base shifting from `0x2000` (`< 24.2`) to `0x7000` (`24.2+`).
5. **Plugin payloads & samples**: Native plugins and `"Fruity Wrapper"` VST2/VST3/CLAP blobs (`eid 201` + `eid 213`) share immutable `Arc<[u8]>` slices directly with the raw event stream. Samples retain filesystem paths and FL macros (`%FLStudioFactoryData%`, `%ILSharedData%`) via `eid 196`.

Detailed byte offsets and event tables are documented in [docs/FORMAT_SPEC.md](docs/FORMAT_SPEC.md).

---

## API Overview

| Domain | Core Types & Entrypoints | Reference |
| --- | --- | --- |
| Project lifecycle | `Project::{open, from_bytes, parse_with_options, new, new_for_series, new_for_version}` | [docs.rs](https://docs.rs/openflp/latest/openflp/struct.Project.html) |
| Serialization | `Project::{to_bytes, write_to, write_file, write_file_with_options}`, `WriteOptions` | [docs.rs](https://docs.rs/openflp/latest/openflp/writer/struct.WriteOptions.html) |
| Channels & samples | `Channel`, `ChannelParams`, `SampleReference`, `PathMacro`, `RgbColor` | [docs.rs](https://docs.rs/openflp/latest/openflp/channels/struct.Channel.html) |
| Patterns & Piano Roll | `Pattern`, `Note`, `PatternControllerEvent`, `NOTE_RECORD_BYTES` | [docs.rs](https://docs.rs/openflp/latest/openflp/patterns/struct.Note.html) |
| Playlist & markers | `Arrangement`, `PlaylistItem`, `PlaylistTrack`, `PlaylistView`, `TimeMarker` | [docs.rs](https://docs.rs/openflp/latest/openflp/playlist/struct.Arrangement.html) |
| Mixer & routing | `Mixer`, `MixerInsert`, `MixerSlot`, `MixerSend`, `MixerParamRecord` | [docs.rs](https://docs.rs/openflp/latest/openflp/mixer/struct.Mixer.html) |
| Automation & links | `AutomationClip`, `AutomationPoint`, `AutomationLfo`, `AutomationTarget`, `AutomationLink` | [docs.rs](https://docs.rs/openflp/latest/openflp/automation/struct.AutomationClip.html) |
| Plugins | `PluginState`, `PluginKind`, `FruityWrapperInfo` | [docs.rs](https://docs.rs/openflp/latest/openflp/plugins/struct.PluginState.html) |
| Profiles & diagnostics | `FlVersion`, `VersionSeries`, `FormatProfile`, `compatibility_matrix`, `Diagnostic`, `OpenFlpError` | [docs.rs](https://docs.rs/openflp/latest/openflp/versions/fn.compatibility_matrix.html) |

---

## Performance & Validation

### Benchmarks (`cargo bench`)

Throughput in MiB/s; project creation in milliseconds.

| Workload | Read | Lossless Write | Edited Write | Round-Trip | Create |
| --- | ---: | ---: | ---: | ---: | ---: |
| Small (64 notes) | 784.7 MiB/s | 814.1 MiB/s | 516.2 MiB/s | 308.0 MiB/s | 4.260 ms |
| Medium (2k notes) | 590.7 MiB/s | 435.2 MiB/s | 420.1 MiB/s | 283.9 MiB/s | 7.164 ms |
| Large (20k notes) | 799.0 MiB/s | 855.7 MiB/s | 722.5 MiB/s | 514.6 MiB/s | 10.910 ms |

### Real-Corpus & DAW Verification

- **1,490 / 1,490** real `.flp` files parsed (`0` failures) and round-tripped **byte-for-byte** across `4.0.1`–`26.1.7.5654` (`1,394` user corpus at `~370 MiB/s` · `12,856.43 MiB`, `56` Downloads incl. `21.2.1` & `25.2.3`, `37` FL Studio 10 stock projects, `2` `openflptests`, and `NewStuff.flp`).
- **FL Studio `10.0.0.9` (`FL.exe`)** and **FL Studio `26.2.3.5893` (`FL64.exe`)**: verified opening, editing, re-saving, `12`-slot project creation (`eid 53` + post-slot `eid 98`), and headless `/R /Ewav` PCM rendering.

### Compatibility Summary

| Era | Read / Lossless | Edit / Create | FL Runtime Verified |
| --- | --- | --- | --- |
| `4.0 – 10.0.9` | Validated (real files) | Verified (`eid 66`, 22B/16B tracks) | `FL 10.0.0.9` GUI, save & WAV |
| `11.0 – 12.5` | Validated (`11.1.0`, `12.1.0`) | Controlled edits verified | `FL 26.2.3` open & save |
| `12.9 – 20.9` | Validated (`20.9.2`) | `Fl20` creation & `0x2000` links | `FL64` WAV render |
| `21.0 – 21.2` | Validated (`21.2.1`) | Controlled edits verified | No local FL 21 install |
| `24.0 – 26.1` | Validated (`24.2`–`26.1.7`) | Controlled edits & creation | `FL64` CLI & GUI WAV renders |
| `26.2` | Validated (`26.2.3.5893`) | Dynamic >10 FX slots (`eid 53`) | `FL 26.2.3` GUI, save & WAV |
| `> 26.2` | Best-effort + `PostKnownVersion` | Restricted | Unknown |

Full evidence, PyFLP comparison metrics, and remaining unknown/obfuscated edge cases are tracked in [docs/COMPATIBILITY.md](docs/COMPATIBILITY.md) and [docs/PLUGINS_AND_LIMITS.md](docs/PLUGINS_AND_LIMITS.md).

---

## Requirements & Build

- **MSRV**: Rust `1.80.0` or newer (`cargo +1.80.0 test --all-features` tested in CI).
- **Runtime dependencies**: none (optional `serde` feature enables serialization).

```toml
[dependencies]
openflp = { version = "1.0.4", features = ["serde"] }
```

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo doc --no-deps --all-features
python -m pytest python
```

CLI tools under `examples/` (`inspect_flp`, `dump_json`, `write_demo`, `validate_corpus`) and `python/` are for inspection, benchmarking, and differential verification.

---

## Documentation & License

- [API Reference (docs.rs)](https://docs.rs/openflp)
- [Format Specification](docs/FORMAT_SPEC.md)
- [Compatibility Matrix](docs/COMPATIBILITY.md)
- [Plugins & Safety Limits](docs/PLUGINS_AND_LIMITS.md)
- [Contributing](CONTRIBUTING.md) · [Changelog](CHANGELOG.md) · [MIT License](LICENSE)
