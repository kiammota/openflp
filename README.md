<div align="center">

# 🐛🥕 openFLP

[![CI](https://github.com/kiammota/openflp/actions/workflows/ci.yml/badge.svg)](https://github.com/kiammota/openflp/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/openflp.svg)](https://crates.io/crates/openflp)
[![docs.rs](https://docs.rs/openflp/badge.svg)](https://docs.rs/openflp)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

</div>

openFLP is a Rust library for reading, editing and writing FL Studio project files (`.flp`). It does not require FL Studio or an external parser.

The library exposes a typed project model while retaining the original event data. Unmodified files round-trip byte for byte; edits preserve unknown events, padding and opaque plugin state.

## Installation

```sh
cargo add openflp
```

Rust 1.80 or newer is required. The default build has no runtime dependencies. Enable the `serde` feature if serialization support is needed.

## Usage

```rust
use openflp::Project;

fn main() -> openflp::Result<()> {
    let mut project = Project::open("song.flp")?;
    println!("{} BPM", project.tempo());
    project.set_tempo_bpm(136.0)?;
    project.write_file("song_edited.flp")?;
    Ok(())
}
```

To create a project:

```rust
use openflp::patterns::Note;
use openflp::Project;

fn main() -> openflp::Result<()> {
    let mut project = Project::new();
    let channel = project.add_sampler_channel("Kick", Some("Kick.wav".into()));
    let pattern = project.add_pattern("Beat");
    project.add_note(pattern, Note::new(channel, 60, 0, 48))?;
    project.add_playlist_pattern_clip(0, pattern, 0, 192, 1)?;
    project.write_file("created.flp")?;
    Ok(())
}
```

See [examples](examples/) for inspection, JSON output, mixer routing and automation.

## Compatibility

The test corpus contains 1,490 real FLPs from FL Studio 4 through 26.2. All passed parsing and byte-for-byte round-trip checks. Selected projects were also edited and verified in FL Studio 10 and 2026.

Editing support varies by version and field. Unknown events and plugin state are preserved as raw data. Trial-obfuscated values produce a diagnostic warning and are not decoded. Newer, unverified versions may have restricted write support.

See the [compatibility matrix](docs/COMPATIBILITY.md) and [plugin limits](docs/PLUGINS_AND_LIMITS.md) for details.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo +1.80.0 test --all-features
cargo doc --no-deps --all-features
python -m pytest python
```

Benchmarks run with `cargo bench`. The [format specification](docs/FORMAT_SPEC.md) documents the binary layout and version-specific fields.

## License

[MIT](LICENSE)
