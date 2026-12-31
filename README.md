<div align="center">

# OpenFLP

**FL Studio project files, in Rust.**

Read and inspect `.flp` projects through a typed, standalone Rust API.

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust 1.80+](https://img.shields.io/badge/Rust-1.80%2B-orange.svg)](#requirements)
[![Unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-brightgreen.svg)](#safety)

[Quick start](#quick-start) · [Compatibility](#compatibility) · [Architecture](#architecture) · [Documentation](#documentation) · [Contributing](#contributing)

</div>

---

## Overview

OpenFLP is an independent library for reading and interpreting FL Studio project files. It exposes project settings, channels, patterns, arrangements, mixer routing, automation, and plugin state through a Rust API.

The reader preserves unknown events and opaque plugin data for inspection. OpenFLP does not require FL Studio, Haze, or Python to run.

**Current scope** · Read and inspect FLP files. See the compatibility matrix for version-specific coverage. Editing and writing are not part of the documented API yet.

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

| FL Studio | Validation reported |
| --- | --- |
| 10 | Real file verified for 10.9.0; earlier releases remain unverified |
| 11–12 | Real files from both eras |
| 20–21 | Real files from both eras |
| 2024 | Real files |
| 2025 | Real files |
| 2026 / 2026.1 | Real files through 26.1.7 |
| 2026.2 | Synthetic fixtures; real-file validation pending |
| Later versions | Best-effort parsing with a diagnostic |

The private validation corpus contains **1,870 FLP files** totaling approximately **13 GiB**. All parsed successfully in the reported run. Successful parsing does not establish complete semantic fidelity.

See the [compatibility matrix](docs/COMPATIBILITY.md) for precise version ranges, tested features and known gaps.

## Safety

- The crate forbids `unsafe` code.
- Parsing checks sizes, offsets and configurable resource limits.
- Unknown events and opaque plugin state remain available for inspection.
- Version and decoding diagnostics expose limitations to callers.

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

The parser separates binary framing from semantic interpretation.

```text
FLP bytes
   |
   v
Container and binary reader
   |
   v
Ordered event stream
   |
   v
Version-aware interpretation
   |
   v
Typed project model and diagnostics
```

The event layer retains data that the semantic layer does not yet understand. This allows applications to inspect unfamiliar fields without requiring a new parser for every release.

See [the format specification](docs/FORMAT_SPEC.md) for binary layouts and [plugin handling](docs/PLUGINS_AND_LIMITS.md) for opaque state and resource limits.

## Performance

The reported release-mode corpus run processed approximately 13,351 MiB in 32.7 seconds, with a peak working set of 167.4 MB. Results depend on hardware, file composition and build settings.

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

# Validate a directory without modifying its files
cargo run --release --example validate_corpus -- path/to/projects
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
