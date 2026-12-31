# OpenFLP

[![MIT License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Independent, MIT-licensed Rust library for reading and structurally interpreting FL Studio (`.flp`) project files from FL Studio 10 through FL Studio 2026.2.

`openflp` has **zero required runtime dependencies**, uses `#![forbid(unsafe_code)]`, and runs completely standalone without any external DAW or Python runtime.

---

## Features

- **Safe, layered binary parser**
  1. `container`: `FLhd` and `FLdt` chunk framing with configurable `ParseLimits` (`max_file_bytes`, `max_data_chunk_bytes`, `max_event_payload_bytes`, `max_events`, `max_records_per_event`).
  2. `reader`: bounds-checked primitives, overflow-safe LEB128 varints, and Windows-1252 / UTF-16LE string decoding.
  3. `events`: lossless ordered raw event stream (`RawEvent`) and zero-copy streaming iterator (`EventIter`), preserving file offsets and uncataloged event payloads.
  4. `versions`: automatic FL Studio version detection (`FlVersion`), version-aware `FormatProfile`, post-known version diagnostics (`> 26.2`), and a built-in compatibility matrix.
  5. **Semantic model**: `Project`, `Channel`, `Pattern` (`Note`, `PatternControllerEvent`), `Arrangement` (`PlaylistTrack`, `PlaylistItem`), `Mixer` (`MixerInsert`, `MixerSlot`), `AutomationClip` (`AutomationPoint`, `RemoteControllerLink`, `InitControlEntry`), `PluginState` (native & `Fruity Wrapper` metadata with shared `Arc<[u8]>` opaque blobs), and `SampleReference`.
  6. `diagnostics`: structured non-fatal warnings for unknown event IDs, unparseable/missing/post-known versions, trailing bytes, lossy strings, and unaligned records.
- **Optional `serde` feature** (`openflp = { version = "0.1", features = ["serde"] }`) for JSON/data serialization.

---

## Quick Start

Add `openflp` to your `Cargo.toml`:

```toml
[dependencies]
openflp = "0.1"
```

Read a project and inspect its tempo, channels, patterns, playlist, and mixer:

```rust,no_run
use openflp::Project;

fn main() -> openflp::Result<()> {
    let project = Project::open("song.flp")?;

    println!(
        "FL {:?} | Tempo: {:.3} BPM | PPQ: {}",
        project.version.as_ref().map(|v| v.raw.as_str()),
        project.tempo(),
        project.ppq()
    );

    for channel in project.channels() {
        println!(
            "Channel {}: {:?} ({:?})",
            channel.index,
            channel.name(),
            channel.channel_type
        );
    }

    for pattern in project.patterns() {
        println!(
            "Pattern {} ({}): {} notes",
            pattern.index,
            pattern.name,
            pattern.notes.len()
        );
    }

    for diag in project.diagnostics() {
        println!("Diagnostic: {diag}");
    }

    Ok(())
}
```

### Examples

```bash
# Inspect a project summary
cargo run --example inspect_flp -- path/to/project.flp

# Emit structured JSON (requires serde feature)
cargo run --example dump_json --features serde -- path/to/project.flp

# Validate a directory of .flp files (read-only)
cargo run --release --example validate_corpus -- path/to/projects
```

---

## Minimum Supported Rust Version (MSRV)

`openflp` targets **Rust 1.80** (`rust-version = "1.80"` in `Cargo.toml`), selected for modern `std` ergonomics while staying conservative for downstream crates.

---

## Documentation

- [Binary Format Specification](docs/FORMAT_SPEC.md) — container layout, event ID ranges, string encodings, `0xAC` (event `172`) behavior, and confirmed vs. hypothesized fields.
- [Version Compatibility Matrix](docs/COMPATIBILITY.md) — per-version validation status from FL Studio 10 through 2026.2.
- [Plugin States & Interpretation Limits](docs/PLUGINS_AND_LIMITS.md) — native plugins, `Fruity Wrapper` TLV metadata, opaque preservation, and safety limits.
- [Contributing Guide](CONTRIBUTING.md) — how to contribute synthetic fixtures, run Rust + Python tests, and report format incompatibilities.

---

## Development Tools (Python)

The `python/` directory contains an independent, MIT-licensed reverse-engineering and differential validation suite (`openflp-inspect` + `pytest`). **Python is never required at runtime by the Rust library.**

```bash
pytest python
```

---

## License

Licensed under the [MIT License](LICENSE). Clean-room implementation based on independent binary observation and publicly documented format structure; no GPL code is used or included.
