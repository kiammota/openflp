<div align="center">

# OpenFLP

**FL Studio project files, in Rust.**

Read, inspect, edit, and create `.flp` projects with a standalone Rust API.

[![CI](https://github.com/kiammota/openflp/actions/workflows/ci.yml/badge.svg)](https://github.com/kiammota/openflp/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/openflp.svg)](https://crates.io/crates/openflp)
[![Docs.rs](https://docs.rs/openflp/badge.svg)](https://docs.rs/openflp)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust 1.80+](https://img.shields.io/badge/Rust-1.80%2B-orange.svg)](#requirements)

[Quick start](#quick-start) · [Benchmarks](#benchmarks) · [Compatibility](#compatibility) · [Documentation](#documentation)

</div>

---

## Overview

OpenFLP exposes FL Studio projects as typed Rust data, including channels, notes, playlist clips, mixer routing, automation, and plugin state.

Unchanged projects round-trip byte for byte. Supported edits preserve unrelated events and opaque plugin data. No FL Studio or Python installation is required.

## Quick start

```bash
cargo add openflp
```

### Read a project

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

    Ok(())
}
```

### Edit or create

```rust,no_run
use openflp::Project;

fn main() -> openflp::Result<()> {
    let mut project = Project::open("song.flp")?;
    project.set_tempo_bpm(136.0)?;
    project.write_file("edited.flp")?;

    let mut fresh = Project::new();
    fresh.set_tempo_bpm(132.0)?;
    fresh.write_file("new.flp")?;
    Ok(())
}
```

`write_file` refuses to overwrite existing files by default. For a fuller creation example, see [write_demo](examples/write_demo.rs).

## Capabilities

| Area | Data |
| --- | --- |
| Project | Tempo, time signature, metadata, markers |
| Channels | Samplers, instruments, levels, mixer assignments |
| Patterns | Notes, timing, velocity, controllers |
| Playlist | Arrangements, tracks, clips, offsets |
| Mixer | Inserts, slots, sends, routing |
| Automation | Points, LFO settings, links |
| Plugins | Wrapper metadata and preserved binary state |
| Samples | File references and FL Studio path macros |

Coverage varies by version and field. Unsupported edits return an error; proprietary plugin internals remain opaque.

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
| User corpus parsing | 1,394 / 1,394 |
| Byte-identical round-trip | 1,394 / 1,394 |
| Controlled edits | 44 / 44 primary projects, 63 / 63 backups |
| Isolated BPM edits | 107 / 107 |
| Corpus size | 12,856.43 MiB · 4,587,023 events |

Selected created and edited projects also rendered in FL Studio 26.1.7. Visual verification of individual controls remains separate from successful rendering.

## Compatibility

| FL Studio | Read / lossless | Edit / create |
| --- | --- | --- |
| 10 | Real file: 10.9.0 | Synthetic coverage |
| 11–21 | Real files from these eras | Synthetic coverage |
| 2024 | Real files | Template editing tested |
| 2025 | Real files | Controlled edits tested |
| 2026 / 2026.1 | Real files through 26.1.7 | Controlled edits and creation tested |
| 2026.2 | Synthetic fixtures | Synthetic coverage |
| Later versions | Best effort with diagnostics | Restricted |

FL Studio 2026.2 layouts still need real-file validation. See the [full compatibility matrix](docs/COMPATIBILITY.md) for evidence and limitations.

## Safety

- `#![forbid(unsafe_code)]` and configurable parsing and writing limits.
- Unknown events, extra bytes and opaque plugin state are preserved on lossless round-trip.
- Overwriting requires explicit opt-in. Platform-specific guarantees are described in [Plugins and limits](docs/PLUGINS_AND_LIMITS.md).

## Requirements

- Rust 1.80 or newer.
- No required runtime dependencies.
- Optional `serde` feature for serialization of the Rust model.

```toml
[dependencies]
openflp = { version = "0.1", features = ["serde"] }
```

## Architecture

Binary framing, ordered events, version-aware interpretation and semantic patching are separate layers.

| Module | Role |
| --- | --- |
| `container`, `reader`, `events` | Binary framing and raw events |
| `versions`, `project` | Version profiles and project model |
| `channels`, `patterns`, `playlist` | Arrangement data |
| `mixer`, `automation` | Routing and control data |
| `plugins`, `samples` | Plugin state and sample references |
| `writer`, `diagnostics` | Serialization and diagnostics |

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
python -m pytest python
```

Python tools are optional and used for development and differential testing.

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
