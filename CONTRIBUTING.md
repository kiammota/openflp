# Contributing to OpenFLP

Thank you for helping improve `openflp`!

This project follows a strict clean-room, evidence-driven workflow so it can remain cleanly MIT-licensed, safe on untrusted inputs, and structurally faithful across FL Studio 10 through 2026.2+.

---

## 1. Licensing & Clean-Room Policy

`openflp` is dual-free of GPL code and distributed under the **MIT License** ([LICENSE](LICENSE)):

- **Do not** copy, port, or derive code from GPL-licensed parsers or DAWs (e.g., PyFLP, FLParser, or GPL host applications).
- **All structural knowledge** must be backed by independent binary observation (such as differential saves analyzed via `openflp-inspect diff`), synthetic test fixtures, or permissively documented specs.
- Document every new field in [docs/FORMAT_SPEC.md](docs/FORMAT_SPEC.md) with an explicit confidence level (**Confirmed** vs **Partially Interpreted** vs **Hypothesis**) rather than guessing semantics for unknown bytes.

---

## 2. Repository Layout for Contributors

| Area | Path | Purpose |
| --- | --- | --- |
| Binary framing & limits | `src/container.rs`, `src/reader.rs` | `FLhd`/`FLdt` parsing, bounds-checked readers, LEB128 varints, strings |
| Event stream | `src/events.rs` | Raw event ID catalog (`KnownEvent`), `0xAC` (`eid 172`) size rule, streaming iterator |
| Version profiles | `src/versions.rs` | `FlVersion`, `FormatProfile`, `MAX_KNOWN_VERSION`, compatibility matrix |
| Domain models | `src/channels.rs`, `src/patterns.rs`, `src/playlist.rs`, `src/mixer.rs`, `src/automation.rs`, `src/plugins.rs`, `src/samples.rs`, `src/project.rs` | Semantic structs and non-destructive `Arc<[u8]>` / raw payload retention |
| Serialization & builder | `src/writer.rs` | Lossless byte-for-byte emitter, semantic patcher, `Project::new()`, `WriteOptions` |
| Integration & fuzz tests | `tests/integration_versions.rs`, `tests/semantic_fidelity.rs`, `tests/write_roundtrip_and_edit.rs`, `tests/robustness_and_fuzz.rs` | Historical coverage, musical parity, round-trip/edit/creation, truncation fuzzing |
| Documentation & specs | `docs/FORMAT_SPEC.md`, `docs/COMPATIBILITY.md`, `docs/PLUGINS_AND_LIMITS.md`, `CHANGELOG.md` | Binary layout tables, operation matrix, atomic write/limit semantics, release history |
| Python inspection suite | `python/openflp_tools/` | Reverse-engineering helpers (`inspect`, `group`, `diff`, `batch`, `compare-rust`) |

---

## 3. Coding Standards

- **Zero `unsafe`**: Enforced crate-wide via `[lints.rust] unsafe_code = "forbid"` in [Cargo.toml](Cargo.toml) and `#![forbid(unsafe_code)]` in [src/lib.rs](src/lib.rs).
- **MSRV 1.80**: Do not use Rust std/language features stabilized after Rust `1.80`.
- **Zero required runtime dependencies**: Keep core runtime dependency-free (`serde` must stay optional).
- **Validate before allocating**: Respect `ParseLimits`, use checked arithmetic (`checked_add`, `checked_mul`), and never panic on truncated or corrupted inputs.
- **No fabricated defaults**: Unknown event payloads go to `Project::unknown_events` with `DiagnosticContext`, and unknown struct slices stay intact as raw byte fields.
- **Preserve comments & docs**: Every new public item requires concise `rustdoc` (`#![warn(missing_docs)]`).

---

## 4. Local Development & CI Checks

Before opening a pull request, run the exact CI suite locally (Linux, macOS, Windows):

```bash
# Rust checks
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo doc --no-deps --all-features
cargo package --allow-dirty

# Benchmarks (smoke / regression check)
cargo bench

# Python reverse-engineering & parity suite (no runtime dependency for Rust crate)
pytest python
```

---

## 5. Reverse-Engineering Workflow (`openflp-inspect`)

Use the Python inspection CLI to isolate unknown binary fields cleanly before touching Rust code:

```bash
# 1. Inspect header + first events
python -m openflp_tools.cli inspect song.flp --limit 100

# 2. Group events by ID, size, and active section
python -m openflp_tools.cli group song.flp

# 3. Diff two minimal FLPs that differ by only ONE parameter change in FL Studio
python -m openflp_tools.cli diff before.flp after.flp

# 4. Cross-check Python summary against Rust `dump_json`
python -m openflp_tools.cli compare-rust song.flp --repo .

# 5. Scan a local project folder read-only for uncataloged event IDs/sizes
python -m openflp_tools.cli batch path/to/projects
```

> [!IMPORTANT]
> Only treat `.flp` projects on disk as **read-only** references. Never commit private, copyrighted, or third-party `.flp` files into Git or external services.

---

## 6. Contributing Fixtures & Reporting Incompatibilities

1. **Minimize your reproducer**: Build a tiny self-authored project (e.g., empty template + 1 channel, 1 pattern, or 1 mixer slot toggling the target feature) or synthesize it in Rust under `tests/`.
2. **Capture version context**: Include the exact `eid 199` version string (`project.raw_version_string`), byte offset, event ID (`eid`), and any diagnostics emitted (`project.diagnostics()`).
3. **Verify `PartialRecordRemainder`**: If `validate_corpus` reports `PartialRecordRemainder`, attach the payload size, `eid`, version string, and before/after diff so the record layout can be updated accurately.
4. **Future FL Studio releases (`> 26.2`)**: An empty project plus a 1-channel/1-pattern/1-mixer-slot project saved by the new release is ideal for verifying `0xAC` length, `PlaylistItems` size, `PlaylistTrackInfo` bytes, and mixer routing/slot layout.

---

## 7. Commit Style

Use concise, atomic [Conventional Commits](https://www.conventionalcommits.org/):

- `feat(channels): ...`
- `fix(automation): ...`
- `docs(spec): ...`
- `test(fidelity): ...`
