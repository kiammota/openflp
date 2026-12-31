# Version Compatibility Matrix

`openflp` separates compatibility by **operation** (Parsing, Lossless Round-Trip, Typed Editing, Project Creation, and FL Studio Acceptance) and **validation tier**:

- **Validated (Real Files)**: Verified against real `.flp` projects (including factory demos and a private corpus of 1,394 real projects spanning builds `25.1.6.4997`, `25.2.3.5171`, `26.1.1.5547`, and `26.1.7.5654`).
- **FL64 CLI Verified**: Accepted and rendered cleanly to `.wav` audio (`exit = 0`) by `FL Studio 2026` (`FL64.exe 26.1.7.5654 /R /Ewav`).
- **Synthetic Tested**: Verified via synthetic test fixtures and differential Python inspection (awaiting real `.flp` or FL Studio confirmation).
- **Partially Interpreted**: Stream and major entities parse/round-trip cleanly; some version-specific fields remain raw/opaque.
- **Unknown**: Not yet observed; versions above `26.2` emit `DiagnosticCode::PostKnownVersion`.

---

## Matrix

| Version Range | Series | Parsing | Lossless Round-Trip | Typed Editing | Project Creation | FL Studio Acceptance (`FL64.exe`) | Key Structural Notes |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `10.0 – 10.9` | `Fl10` | Partial (`10.9.0`) | Validated (Real Files) | Synthetic Tested | Synthetic Tested | Not tested (install unavailable) | ANSI strings; 32B playlist items; 47B tracks; 105×5B mixer |
| `11.0 – 11.1` | `Fl11` | Validated (Real Files) | Validated (Real Files) | Synthetic Tested | Synthetic Tested | Not tested (install unavailable) | ANSI strings; 32B playlist items; 47B tracks; 105×5B mixer |
| `11.5 – 12.5` | `Fl12` | Validated (Real Files) | Validated (Real Files) | Synthetic Tested | Synthetic Tested | Not tested (install unavailable) | UTF-16LE strings; 32B playlist items; 49B tracks; 105×8B mixer |
| `12.9 – 20.9` | `Fl20` | Validated (Real Files) | Validated (Real Files) | Synthetic Tested | Synthetic Tested | Not tested (install unavailable) | UTF-16LE; 32B playlist items; 61–66B tracks; 500 tracks; 127×12B mixer |
| `20.99 – 21.2` | `Fl21` | Validated (Real Files) | Validated (Real Files) | Synthetic Tested | Synthetic Tested | Not tested (install unavailable) | UTF-16LE; 60B playlist items; 66B tracks; 127×12B mixer |
| `24.0 – 24.2` | `Fl2024` | Validated (Real Files) | Validated (Real Files) | Validated (Real Files) | Synthetic Tested | **FL64 CLI Verified** (edited `24.2.99` template) | `24.2` introduces 80B playlist items, 70B tracks, dynamic mixer routing |
| `25.1 – 25.2` | `Fl2025` | Validated (Real Files) | Validated (Real Files) | **Validated (892 Real / Primary Edited)** | Synthetic Tested | **FL64 CLI Verified** (edited `25.2.3` in FL 2026) | 80B items; dynamic mixer; `25.2.3+` uses 3B `0xAC`; GUI checks needed on VST-heavy files |
| `26.0 – 26.1` | `Fl2026` | Validated (Real Files) | Validated (Real Files) | **Validated (502 Real / Primary Edited)** | **FL64 CLI Verified** (`Project::new()` -> WAV `exit=0`) | **FL64 CLI Verified** (`26.1.1`, `26.1.7` edited & created) | 88B items; 70B tracks; Master requires `param_flags=0x0C` & `output=Some(0)` |
| `26.2` | `Fl2026` | Synthetic Tested | Synthetic Tested | Synthetic Tested | Synthetic Tested | Not tested (install is `26.1.7`) | Dynamic 25 mixer slots (`0..=24`); `26.2` real `.flp` pending |
| `> 26.2` | `PostKnown` | Best-effort + Warning | Via raw stream | Restricted | Manual version only | Unknown | Emits `DiagnosticCode::PostKnownVersion` |

---

## Real-Corpus Empirical Observations

- **User project corpus verification**: **1,394 / 1,394 real `.flp` files** (`12,856.43 MiB`, `4,587,023` events across `25.1.6.4997`, `25.2.3.5171`, `26.1.1.5547`, `26.1.7.5654`) parsed with `0` errors, `0` partial record remainders, and **1,394 / 1,394** byte-for-byte lossless round-trip.
- **Controlled semantic edits verification**: All **44 / 44** primary non-backup projects plus **63 / 63** diverse backup projects (covering **27** distinct `(version, markers, automation_links, sends, >10 slots, wrapper)` feature profiles) passed controlled simultaneous edits (BPM, channel volume/pan/name, pattern note pitch/velocity, playlist clip position/length, mixer insert volume/pan/stereo separation, and automation point values) with exact re-parse parity, preserved uncataloged events/opaque plugins, and second-pass round-trip idempotency. All **107 / 107** tested projects also passed isolated single-field BPM mutation with every non-tempo raw event preserved identically in order and bytes.
- **Real FL Studio `FL64.exe` (`26.1.7.5654`) verification**:
  - `Project::new()` (`00_created_demo.flp` -> `589,082 B` WAV), edited `Empty.flp` (`312,316 B` WAV), and **3** edited FL 25/26 user projects without interactive VST/missing-sample dialogs rendered cleanly via `/R /Ewav` with `exit = 0`.
  - Differential WAV verification on generated projects confirmed FL Studio's engine honors OpenFLP-written tempo (`120 BPM` `3.479s` vs `240 BPM` `2.727s`) and channel volume (`1.0` `rms=0.22662` vs `0.25` `rms=0.01867`).
  - Projects containing interactive third-party VST prompts or missing assets stall headless `/R /Ewav` identically on both unmodified originals and edited copies and require interactive GUI opening.

---

## Known Gaps & Manual Verification

1. **FL Studio `10.0 – 10.8` and interactive GUI round-trip on FL 10–21**: Verified via file parsing and round-trip; live FL Studio 10–21 builds are not installed locally.
2. **FL Studio `26.2`**: Local FL Studio is `26.1.7.5654`; files generated with explicit `26.2.0` headers trigger FL Studio's newer-version prompt on `26.1.7` (`Project::new()` therefore defaults to `26.1.7`).
3. **Interactive GUI inspection**: Automated `/R /Ewav` proves project loading, graph setup, and full audio rendering without fatal load errors, while visual DAW inspection (piano roll display, mixer UI knobs, automation curves, re-saving in GUI) requires opening generated copies interactively in FL Studio (`write_demo` or `validate_corpus --export-edits <tmp_dir>`).
