# Contributing to OpenFLP

Thank you for helping improve `openflp`!

## Licensing & Clean-Room Policy

`openflp` is licensed under the **MIT License**.
- **Do not** copy or adapt code from GPL-licensed parsers (such as PyFLP or FLParser).
- Format insights must come from independent binary observation, clean-room reverse engineering, or permissively licensed/public documentation.

---

## Development Setup

### Rust
```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
cargo doc --no-deps --all-features
```

### Python Inspection & Differential Tools (Optional)
```bash
pytest python
```

To inspect an `.flp` file or compare two files at the binary/event level:
```bash
python -m openflp_tools.cli inspect path/to/file.flp
python -m openflp_tools.cli group path/to/file.flp
python -m openflp_tools.cli diff file_a.flp file_b.flp
```

---

## Contributing Fixtures & Reporting Incompatibilities

1. **Never commit copyrighted or private third-party `.flp` files** without explicit authorization.
2. Create **minimal synthetic fixtures** (or self-authored empty projects with only the single feature under test: e.g., 1 channel, 1 note, or 1 mixer slot).
3. Include the exact FL Studio version string (`event 199`), observed `openflp` output or error offset, and—if possible—a minimal diff between two tiny FLPs changing only one property.
4. For FL Studio versions newer than `26.2`, please attach an empty project saved by that release along with a 1-channel/1-pattern minimal fixture so we can verify `0xAC`, playlist record length, and mixer slot layout.
