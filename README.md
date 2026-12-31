# OpenFLP

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust MSRV](https://img.shields.io/badge/rust-1.80%2B-orange.svg)](#minimum-supported-rust-version-msrv)
[![Unsafe Forbidden](https://img.shields.io/badge/unsafe-forbidden-brightgreen.svg)](#safety--architecture)

Independent, MIT-licensed Rust library for reading and structurally interpreting FL Studio (`.flp`) project files from **FL Studio 10 through FL Studio 2026.2**.

`openflp` has **zero required runtime dependencies**, enforces `#![forbid(unsafe_code)]`, preserves unknown events and opaque plugin blobs intact, and runs standalone without external DAWs or Python.

---

## Code Index

Traditional systems-style source tree and module index:

```text
openflp/
├── Cargo.toml                  # Crate manifest, features (`serde`), examples, benchmarks
├── CONTRIBUTING.md             # Clean-room rules, reverse-engineering workflow, PR checklist
├── LICENSE                     # MIT License
├── README.md
├── benches/
│   └── parse_benchmark.rs      # Raw stream & full semantic throughput benchmarks
├── docs/
│   ├── COMPATIBILITY.md        # FL 10..2026.2 validation matrix & known gaps
│   ├── FORMAT_SPEC.md          # Empirically verified binary container, events & struct layouts
│   └── PLUGINS_AND_LIMITS.md   # Native vs Fruity Wrapper handling & resource bounds
├── examples/
│   ├── dump_json.rs            # Structured JSON exporter (`--features serde`)
│   ├── inspect_flp.rs          # Human-readable project summary inspector
│   └── validate_corpus.rs      # Read-only batch corpus validator & diagnostics reporter
├── python/                     # Development/validation tools only (never required at runtime)
│   ├── openflp_tools/          # Pure-Python binary parser, event diff, batch & Rust parity
│   └── tests/                  # pytest verification suite
├── src/
│   ├── lib.rs                  # Public API facade & crate-wide invariants
│   ├── container.rs            # FLhd / FLdt chunk reader & ParseLimits
│   ├── reader.rs               # Bounds-checked primitives, LEB128 varints, ANSI/UTF-16LE text
│   ├── events.rs               # Lossless raw event stream (`RawEvent`, `EventIter`, `KnownEvent`)
│   ├── versions.rs             # `FlVersion`, `FormatProfile`, compatibility matrix
│   ├── project.rs              # `Project`, `ProjectInfo`, `WorkTime`, semantic interpreter
│   ├── channels.rs             # `Channel`, `ChannelParams`, `ChannelEnvelope`, levels/echo/poly
│   ├── patterns.rs             # `Pattern`, 24-byte `Note` records, pattern controllers
│   ├── playlist.rs             # `Arrangement`, `PlaylistTrack` links/perf, `PlaylistItem` (32..88B)
│   ├── mixer.rs                # `Mixer`, `MixerInsert`, `MixerSlot`, `eid 225` param records
│   ├── automation.rs           # `AutomationClip`, `AutomationLfo`, `AutomationLink`, `InitControlEntry`
│   ├── plugins.rs              # `PluginState`, `FruityWrapperInfo` TLV decoder, `Arc<[u8]>` blobs
│   ├── samples.rs              # `SampleReference`, FL macro path helpers
│   ├── diagnostics.rs          # Non-fatal `Diagnostic` notices, severity & context
│   └── error.rs                # `OpenFlpError` with byte offsets and context
└── tests/
    ├── integration_versions.rs # Multi-era FL 10..2026.2 + PostKnown fixtures
    ├── robustness_and_fuzz.rs  # Prefix truncation, size limits & mutation fuzzing
    └── semantic_fidelity.rs    # End-to-end concrete musical parameter assertions
```

| Layer | Module | Primary Types & Symbols | Responsibility |
| --- | --- | --- | --- |
| 1. Container | `src/container.rs` | `FlpContainer`, `FlHeader`, `ParseLimits` | `FLhd`/`FLdt` framing and pre-allocation bounds |
| 2. Wire Reader | `src/reader.rs` | `BinaryReader`, `StringEncoding` | Checked primitives, varints (<= 5B), CP1252 / UTF-16LE decoding |
| 3. Event Stream | `src/events.rs` | `RawEvent`, `EventIter`, `EventPayload`, `KnownEvent` | Zero-copy streaming & owned event decoding (`0xAC` 3B/4B aware) |
| 4. Versioning | `src/versions.rs` | `FlVersion`, `FormatProfile`, `VersionSeries` | Era detection, layout selection, `MAX_KNOWN_VERSION` guard |
| 5. Semantics | `src/project.rs` .. `src/samples.rs` | `Project`, `Channel`, `Pattern`, `Arrangement`, `Mixer`, `AutomationClip`, `PluginState` | Typed DAW model + preserved raw bytes/structs |
| 6. Diagnostics | `src/diagnostics.rs`, `src/error.rs` | `Diagnostic`, `DiagnosticCode`, `OpenFlpError` | Explicit warnings for unknown IDs, remainder bytes & future versions |

---

## Safety & Architecture

- **No `unsafe` code**: `[lints.rust] unsafe_code = "forbid"` in `Cargo.toml` and `#![forbid(unsafe_code)]` in `src/lib.rs`.
- **Pre-allocation bounds (`ParseLimits`)**: `max_file_bytes` (512 MiB), `max_data_chunk_bytes` (512 MiB), `max_event_payload_bytes` (256 MiB), `max_events` (2M), and `max_records_per_event` (2M) are checked before allocating buffers or iterating records.
- **Lossless preservation**:
  - Unrecognized event IDs are stored in `project.unknown_events` with byte offset and active semantic section (`DiagnosticContext`), alongside the full ordered `project.raw_events`.
  - Binary plugin states (`eid 213`) and extended structs (`ChannelParams` `215`, `ChannelEnvelope` `218`, `PlaylistTrack` `238`, `MixerInsert` `236`, `AutomationClip` `234`) share `Arc<[u8]>` buffers without duplicating memory.
- **Honest interpretation**: Fields without verified binary semantics are never guessed or filled with arbitrary defaults; opaque bytes remain directly accessible on each struct.

---

## Quick Start

Add `openflp` to `Cargo.toml`:

```toml
[dependencies]
openflp = "0.1"
```

With optional `serde` serialization support:

```toml
[dependencies]
openflp = { version = "0.1", features = ["serde"] }
```

### Reading Project Structure

```rust,no_run
use openflp::{DiagnosticCode, Project};

fn main() -> openflp::Result<()> {
    let project = Project::open("song.flp")?;

    println!(
        "Version: {:?} ({:?}) | Tempo: {:.3} BPM | PPQ: {}",
        project.raw_version_string,
        project.version_series(),
        project.tempo(),
        project.ppq()
    );

    for channel in project.channels() {
        println!(
            "Ch {:02}: {:20} | {:?} | mixer={:?} | vol={:?}",
            channel.index,
            channel.name(),
            channel.channel_type,
            channel.mixer_track,
            channel.volume,
        );
    }

    for pattern in project.patterns() {
        println!("Pat {:02}: {:?} ({} notes)", pattern.index, pattern.name, pattern.notes.len());
    }

    for insert in project.mixer().inserts.iter().filter(|i| !i.slots.is_empty()) {
        println!("Mixer {}: {} slot(s)", insert.index, insert.slots.len());
    }

    for diag in project.diagnostics() {
        if diag.code == DiagnosticCode::PostKnownVersion {
            eprintln!("Warning: {}", diag.message);
        }
    }

    Ok(())
}
```

### Custom Resource Limits & Version Override

```rust,no_run
use openflp::{FlVersion, ParseLimits, ParseOptions, Project};

fn parse_untrusted(bytes: &[u8]) -> openflp::Result<Project> {
    let options = ParseOptions {
        limits: ParseLimits {
            max_file_bytes: 32 * 1024 * 1024,
            max_events: 500_000,
            ..ParseLimits::default()
        },
        version_override: FlVersion::parse("26.1.7.5654"),
    };
    Project::parse_with_options(bytes, &options)
}
```

### Repository CLI Examples

```bash
# Inspect project summary
cargo run --example inspect_flp -- path/to/project.flp

# Dump structured JSON (requires serde feature)
cargo run --example dump_json --features serde -- path/to/project.flp

# Validate a directory of .flp files read-only
cargo run --release --example validate_corpus -- path/to/projects

# Run throughput benchmarks
cargo bench
```

---

## Compatibility & Validation Status

| FL Studio Series | Status | Key Structural Coverage |
| --- | --- | --- |
| `10.0 – 10.9` | `10.9.0` Real File Verified (`10.0–10.8` gap documented) | ANSI text, 32B playlist items, 47B tracks, 105×5B mixer, `0x2000` params |
| `11.0 – 11.1` | Validated (60 Real Files) | ANSI text, 32B items, 47B tracks, 105×5B mixer, `eid 215`/`218`/`234` |
| `11.5 – 12.5` | Validated (27 Real Files) | UTF-16LE text, 32B items, 49B tracks, 105×8B mixer |
| `12.9 – 20.9` | Validated (34 Real Files) | 32B items, 61–66B tracks, 500 tracks, 127×12B mixer |
| `20.99 – 21.2` | Validated (35 Real Files) | 60B playlist items with fades/gain, 66B tracks, 127×12B mixer |
| `2024 (24.0 – 24.2)` | Validated (31 Real Files) | 80B items (`stretch_ratio`), 70B tracks, dynamic mixer routing, `0x7000` params |
| `2025 (25.1 – 25.2)` | Validated (916 Real Files) | 80B items, dynamic mixer inserts, `25.2.3+` 3-byte event `0xAC` |
| `2026 (26.0 – 26.1)` | Validated (766 Real Files) | 88B items, 70B tracks, dynamic mixer, 3-byte event `0xAC` |
| `2026.2` | Synthetic Tested (awaiting real `26.2` fixture) | Dynamic 25 mixer slots (`0..=24`) and absolute slot routing |
| `> 26.2` | Best-effort + Explicit Diagnostic | Emits `DiagnosticCode::PostKnownVersion` |

- **Real Corpus Result**: **1,870 / 1,870 `.flp` files** (`13,351.05 MiB`, `5,908,309` events) parsed with **0 failures** and **0 `PartialRecordRemainder` diagnostics** in `32.695s` (`408.3 MiB/s`), `167.41 MB` peak working set (`validate_corpus --release`).
- **Benchmarks (`cargo bench`)**:
  - `small` (`3,342 B`, 64 notes): raw `1812.3 MiB/s`, full semantic `738.1 MiB/s` (`2.159 ms` / 500 iters)
  - `medium` (`94,808 B`, 2k notes): raw `6202.6 MiB/s`, full semantic `398.8 MiB/s` (`22.675 ms` / 100 iters)
  - `large` (`755,064 B`, 20k notes): raw `3170.4 MiB/s`, full semantic `649.7 MiB/s` (`27.708 ms` / 25 iters)

---

## Development Tools (Python)

The `python/` workspace provides an independent MIT-licensed inspector, byte/event differ, batch analyzer, and differential parity checker against the Rust library. **Python is strictly for development/testing and is never needed by Rust consumers.**

```bash
pytest python
python -m openflp_tools.cli compare-rust path/to/project.flp --repo .
```

---

## Minimum Supported Rust Version (MSRV)

`openflp` targets **Rust 1.80** (`rust-version = "1.80"` in `Cargo.toml`).

---

## Documentation

- [docs/FORMAT_SPEC.md](docs/FORMAT_SPEC.md) — Container chunks, event ranges, `0xAC` (`eid 172`), string encoding rules, and confirmed structs.
- [docs/COMPATIBILITY.md](docs/COMPATIBILITY.md) — Per-release compatibility matrix and known historical/build gaps.
- [docs/PLUGINS_AND_LIMITS.md](docs/PLUGINS_AND_LIMITS.md) — Native/wrapper plugin model, zero-copy opaque state, and memory limits.
- [CONTRIBUTING.md](CONTRIBUTING.md) — Clean-room methodology, fixture guidelines, and CI checks.

---

## License

Licensed under the [MIT License](LICENSE). Clean-room implementation based on independent binary observation and publicly documented format structure; no GPL code is used or included.
