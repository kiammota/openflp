<div align="center">

# OpenFLP

**FL Studio project files, in Rust.**

Read, inspect, edit, and create `.flp` projects through a typed, standalone Rust API.

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust 1.80+](https://img.shields.io/badge/Rust-1.80%2B-orange.svg)](#requirements)
[![Unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-brightgreen.svg)](#safety)

[Quick start](#quick-start) · [Compatibility](#compatibility) · [Architecture](#architecture) · [Documentation](#documentation) · [Contributing](#contributing)

</div>

---

## Overview

OpenFLP is an independent library for reading, interpreting, editing, and creating FL Studio project files. It exposes project settings, channels, patterns, arrangements, mixer routing, automation, and plugin state through a Rust API.

The reader preserves unknown events, non-minimal varints, extra header bytes, trailing bytes, and opaque plugin data intact so unmodified projects serialize back **byte-for-byte identically**. OpenFLP does not require FL Studio, Haze, or Python to run.

**Current scope** · Read, lossless round-trip (1,870/1,870 real files), non-destructive semantic editing, and programmatic project creation across FL Studio 10 through 2026.2. See the [compatibility matrix](docs/COMPATIBILITY.md) for per-operation validation tiers.

## Quick start

Add the crate to your `Cargo.toml` when using the published package.

```toml
[dependencies]
openflp = "0.1"
```

For a local checkout, use a path dependency instead.

```toml
[dependencies]
openflp = { path = "../openflp" }
```

Open a project and inspect its contents.

```rust,no_run
use openflp::Project;

fn main() -> openflp::Result<()> {
    let project = Project::open("song.flp")?;

    println!("Tempo: {:.3} BPM | PPQ: {}", project.tempo(), project.ppq());

    for channel in project.channels() {
        println!("Ch {}: {} | {:?}", channel.index, channel.name(), channel.channel_type);
    }

    for pattern in project.patterns() {
        println!("Pattern {}: {} notes", pattern.index, pattern.notes.len());
    }

    for diagnostic in project.diagnostics() {
        eprintln!("Warning: {}", diagnostic.message);
    }

    Ok(())
}
```

Create a new project or edit an existing one without overwriting files by default.

```rust,no_run
use openflp::patterns::Note;
use openflp::{Project, WriteOptions};

fn write_examples() -> openflp::Result<()> {
    // 1. Build a brand-new FL Studio 2026 project
    let mut fresh = Project::new();
    fresh.set_tempo_bpm(132.0)?;
    fresh.info.title = "OpenFLP Demo".to_string();
    let ch = fresh.add_sampler_channel("Kick", Some("Kick.wav".into()));
    let pat = fresh.add_pattern("Beat");
    fresh.add_note(pat, Note::new(ch, 60, 0, 48))?;
    fresh.add_playlist_pattern_clip(0, pat, 0, 192, 1)?;
    fresh.write_file("created.flp")?;

    // 2. Patch a single field while preserving unknown events and plugin blobs
    let mut existing = Project::open("created.flp")?;
    existing.set_tempo_bpm(136.0)?;
    existing.write_file_with_options(
        "edited.flp",
        &WriteOptions {
            allow_overwrite: true,
            ..WriteOptions::default()
        },
    )?;
    Ok(())
}
```

For JSON output, enable the optional `serde` feature.

```toml
[dependencies]
openflp = { version = "0.1", features = ["serde"] }
```

## Capabilities

| Area | Available data |
| --- | --- |
| Project | Tempo, time signature, PPQ, metadata and markers |
| Channels | Instrument and sampler settings, levels and mixer assignments |
| Patterns | Notes, timing, velocity and note flags |
| Playlist | Arrangements, tracks, clips, offsets and references |
| Mixer | Inserts, effect slots, routing and control values |
| Automation | Clips, points, LFO settings and controller links |
| Plugins | Wrapper metadata and preserved binary state |
| Samples | Sample references and FL Studio path macros |
| Diagnostics | Unknown events, unsupported versions and malformed data warnings |

Some fields depend on the FL Studio version. Native plugin state may remain opaque even when the surrounding project parses successfully.

## Compatibility

| FL Studio | Parsing & Lossless Round-Trip | Editing & Creation | FL Studio Acceptance |
| --- | --- | --- | --- |
| 10 | `10.9.0` real file (1/1 lossless); `10.0–10.8` pending | Synthetic fixtures | Not installed locally |
| 11–21 | Real files (`11`–`21` lossless verified) | Synthetic fixtures | Not installed locally |
| 2024 | Real files verified (lossless) | Real template edited | `FL64` CLI render (`exit=0`) |
| 2025 | Real files verified (`892/892` user corpus lossless) | Controlled edits verified | `FL64` CLI render (`exit=0`) |
| 2026 / 2026.1 | Real files verified (`502/502` user corpus + demos lossless) | Controlled edits & creation verified | `FL64 26.1.7` CLI render (`exit=0`) |
| 2026.2 | Synthetic fixtures (`25` mixer slots) | Synthetic fixtures | Local FL install is `26.1.7` |
| Later versions | Best-effort parsing with diagnostic | Explicit error on unsupported edits | Unknown |

Across two read-only validation corpora (**1,870** factory/demo/user files totaling `13.35 GiB`, plus a focused **1,394-file** user project corpus totaling `12.85 GiB` across builds `25.1.6.4997`–`26.1.7.5654`), **100%** parsed cleanly, round-tripped **byte-for-byte identically**, and passed controlled multi-domain edits (`44/44` primary projects). Created projects and edited copies without third-party VST modal prompts also rendered cleanly through installed `FL64.exe` (`26.1.7.5654 /R /Ewav`, `exit = 0`); interactive GUI opening/resave checks remain documented in [docs/COMPATIBILITY.md](docs/COMPATIBILITY.md).

See the [compatibility matrix](docs/COMPATIBILITY.md) for precise version ranges, tested features and known gaps.

## Safety

- The crate forbids `unsafe` code.
- Parsing and serialization check sizes, offsets and configurable resource limits (`ParseLimits` and `WriteOptions`).
- Writing refuses to overwrite existing files by default (`allow_overwrite: false`) and uses atomic replace when enabled.
- Unsupported cross-version edits and partial edits to opaque plugin blobs fail explicitly with `OpenFlpError::UnsupportedWrite`.
- Unknown events and opaque plugin state remain preserved verbatim.

For untrusted files, configure limits appropriate to your application.

```rust,no_run
use openflp::{ParseLimits, ParseOptions, Project};

fn parse_with_limits(bytes: &[u8]) -> openflp::Result<Project> {
    let options = ParseOptions {
        limits: ParseLimits {
            max_file_bytes: 32 * 1024 * 1024,
            max_events: 500_000,
            ..ParseLimits::default()
        },
        ..ParseOptions::default()
    };
    Project::parse_with_options(bytes, &options)
}
```

## Architecture

OpenFLP separates binary framing from semantic interpretation and non-destructive serialization.

```text
FLP bytes <---> Container and binary reader/writer
                     |
                     v
               Ordered raw event stream (unknown events + blobs preserved)
                     |
                     v
               Version-aware interpreter, semantic patcher & builder
                     |
                     v
               Typed project model and diagnostics
```

Unmodified models emit the exact original container and event bytes; modified sections are patched in place while preserving untouched events and opaque plugin states.

See [the format specification](docs/FORMAT_SPEC.md) for binary layouts and [plugin handling](docs/PLUGINS_AND_LIMITS.md) for opaque state and read/write limits.

## Performance

- **Corpus validation + lossless round-trip** (`validate_corpus --release --roundtrip`): `1,870 / 1,870` files (`13,351.05 MiB`, `5,908,309` events) in `42.632s` (`313.2 MiB/s`).
- **Throughput (`cargo bench`)**:
  - `small` (`3,342 B`, 64 notes): `raw=2738.1 MiB/s`, `read=766.0 MiB/s`, `lossless_w=670.6 MiB/s`, `edit_w=478.2 MiB/s`, `rt=304.2 MiB/s`, `create_w=46.481 ms` (250 iters)
  - `medium` (`94,808 B`, 2k notes): `raw=12274.8 MiB/s`, `read=545.7 MiB/s`, `lossless_w=461.5 MiB/s`, `edit_w=419.3 MiB/s`, `rt=236.1 MiB/s`, `create_w=14.165 ms` (50 iters)
  - `large` (`755,064 B`, 20k notes): `raw=15470.2 MiB/s`, `read=791.8 MiB/s`, `lossless_w=551.9 MiB/s`, `edit_w=533.0 MiB/s`, `rt=358.5 MiB/s`, `create_w=19.463 ms` (15 iters)

Run the benchmarks locally for your own measurements.

```bash
cargo bench
```

## Examples and development

```bash
# Inspect a project
cargo run --example inspect_flp -- path/to/project.flp

# Export the parsed model as JSON
cargo run --example dump_json --features serde -- path/to/project.flp

# Create a demo project or edit a copy safely
cargo run --example write_demo -- out_created.flp
cargo run --example write_demo -- --edit path/to/orig.flp out_edited.flp

# Validate a directory + byte-identical round-trip without modifying originals
cargo run --release --example validate_corpus -- --roundtrip path/to/projects
```

Run the Rust checks with

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo doc --no-deps --all-features
cargo package
```

The Python tools support independent inspection, event comparison and development tests. They are optional for library consumers.

```bash
pytest python
python -m openflp_tools.cli compare-rust path/to/project.flp --repo .
```

The Python command assumes the development package is installed or its source directory is on `PYTHONPATH`.

## Requirements

- Rust **1.80** or newer.
- No required runtime dependencies.
- Optional `serde` support for serialization of the Rust model.

## Documentation

| Resource | Contents |
| --- | --- |
| [Format specification](docs/FORMAT_SPEC.md) | Container framing, events and confirmed layouts |
| [Compatibility matrix](docs/COMPATIBILITY.md) | Version coverage and validation gaps |
| [Plugins and limits](docs/PLUGINS_AND_LIMITS.md) | Plugin state handling and resource bounds |
| [Contributing](CONTRIBUTING.md) | Investigation workflow, tests and fixture guidelines |

## Contributing

Contributions are welcome, especially small, authorized fixtures with known settings and reproducible discrepancies.

Keep personal projects and proprietary plugin data out of public test fixtures. Document the evidence for newly interpreted fields and add regression tests. Follow the clean-room guidelines in [CONTRIBUTING.md](CONTRIBUTING.md).

## License

OpenFLP is distributed under the [MIT License](LICENSE).

OpenFLP is an independent project and is not affiliated with Image-Line.
