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
| `12.9 – 20.9` | `Fl20` | Validated (Real Files) | Validated (Real Files) | **Validated (Real `20.9.2`)** | **FL64 CLI Verified** (`Fl20` -> WAV) | **FL64 CLI Verified** (de-VSTed `20.9.2` copy rendered) | UTF-16LE; 32B playlist items; 61–66B tracks; 500 tracks; 127×12B mixer; `0x2000` base |
| `20.99 – 21.2` | `Fl21` | Validated (Real Files) | Validated (Real Files) | Synthetic Tested | Synthetic Tested | Not tested (install unavailable) | UTF-16LE; 60B playlist items; 66B tracks; 127×12B mixer |
| `24.0 – 24.2` | `Fl2024` | Validated (Real Files) | Validated (Real Files) | Validated (Real Files) | Synthetic Tested | **FL64 CLI Verified** (edited `24.2.99` template) | `24.2` introduces 80B playlist items, 70B tracks, dynamic mixer routing |
| `25.1 – 25.2` | `Fl2025` | Validated (Real Files) | Validated (Real Files) | **Validated (892 Real / Primary Edited)** | Synthetic Tested | **FL64 CLI Verified** (edited `25.2.3` in FL 2026) | 80B items; dynamic mixer; `25.2.3+` uses 3B `0xAC`; GUI checks needed on VST-heavy files |
| `26.0 – 26.1` | `Fl2026` | Validated (Real Files) | Validated (Real Files) | **Validated (502 Real / Primary Edited)** | **FL64 CLI Verified** (`Project::new()` -> WAV `exit=0`) | **FL64 CLI Verified** (`26.1.1`, `26.1.7` edited & created) | 88B items; 70B tracks; Master requires `param_flags=0x0C` & `output=Some(0)` |
| `26.2` | `Fl2026` | Synthetic Tested | Synthetic Tested | Synthetic Tested | Synthetic Tested | Not tested (install is `26.1.7`) | Dynamic 25 mixer slots (`0..=24`); `26.2` real `.flp` pending |
| `> 26.2` | `PostKnown` | Best-effort + Warning | Via raw stream | Restricted | Manual version only | Unknown | Emits `DiagnosticCode::PostKnownVersion` |

---

## Real-Corpus Empirical Observations

- **User project corpus verification**: **1,394 / 1,394 real `.flp` files** (`12,856.43 MiB`, `4,587,023` events across `25.1.6.4997`, `25.2.3.5171`, `26.1.1.5547`, `26.1.7.5654`) plus an independent **FL Studio `20.9.2.2963` (`Fl20`)** project (`3,480` events, `127` mixer inserts, `31` populated effect slots, `305` `32B` playlist clips, `2` automations) parsed with `0` errors, `0` partial record remainders, and **100%** byte-for-byte lossless round-trip.
- **Controlled semantic edits verification**: All **44 / 44** primary non-backup projects plus **63 / 63** diverse backup projects (covering **27** distinct `(version, markers, automation_links, sends, >10 slots, wrapper)` feature profiles) passed controlled simultaneous edits (BPM, channel volume/pan/name, pattern note pitch/velocity, playlist clip position/length, mixer insert volume/pan/stereo separation, and automation point values) with exact re-parse parity, preserved uncataloged events/opaque plugins, and second-pass round-trip idempotency. All **107 / 107** tested projects also passed isolated single-field BPM mutation with every non-tempo raw event preserved identically in order and bytes.
- **Real FL Studio `FL64.exe` (`26.1.7.5654`) verification**:
  - `Project::new()` (`00_created_demo.flp` -> `589,082 B` WAV), `Project::new_for_series(VersionSeries::Fl20)` (`597,084 B` WAV), edited `Empty.flp` (`312,316 B` WAV), a de-VSTed localized copy of the `20.9.2` project (`39,917,772 B` WAV), and **3** edited FL 25/26 user projects without interactive VST/missing-sample dialogs rendered cleanly via `/R /Ewav` with `exit = 0`.
  - Differential WAV verification on generated Song-mode projects (`info.loop_active = true`) confirmed FL Studio's engine honors OpenFLP-written:
    - **Tempo**: `120 BPM` (`3.479s`) vs `240 BPM` (`2.727s`)
    - **Channel volume**: `1.0` (`rms=0.22662`) vs `0.25` (`rms=0.01867`)
    - **Mixer Insert 1 fader volume**: `1.0` (`rms=0.22662`, `peak=0.7141`) vs `0.15` (`rms=0.00987`, `peak=0.0309`)
    - **Playlist clip start position (`PPQ=96`, `120 BPM`)**: `pos=0` (`onset=0.000s`, `dur=3.479s`) vs `pos=384` (`onset=2.000s`, `dur=5.479s`)
    - **Pattern note pitch**: MIDI key `60` (`dur=3.479s`, `zc_0.5s=52`) vs MIDI key `72` (`dur=2.495s`, `zc_0.5s=102`)
  - Projects containing interactive third-party VST prompts or missing assets stall headless `/R /Ewav` identically on both unmodified originals and edited copies and require interactive GUI opening.

---

## Differential Benchmark vs. PyFLP (`2.2.1` & `pyflp-community 2.4.1`)

Clean-room black-box comparison executed under isolated virtual environments (`pyflp 2.2.1` on Python `3.11.9` and `pyflp-community 2.4.1` on Python `3.14.3`, both GPL-3.0) against `openflp 0.1.0` (release build, MIT) on identical files (`9` synthetic historical versions `Fl10`–`Fl2026.2`, FL 2026 `Empty.flp`, and the `44` primary user projects):

| Metric | `openflp 0.1.0` | `pyflp-community 2.4.1` (GPL-3.0) | `pyflp 2.2.1` (original, GPL-3.0) |
| --- | --- | --- | --- |
| Historical synthetic eras (`10.0.9`–`26.2.0.0`, 9 files) | `9/9` parse, **`9/9` byte-exact round-trip** | `9/9` parse, `7/9` exact round-trip (`FL 10`/`11` `-105 B`) | `0/9` (`TypeError` on `EventEnum` under Python `3.11`/`3.14`) |
| `Empty.flp` (`46.4 KB`, `24.2.99.4720`) read / write | **`0.140 ms` / `0.121 ms`** (`exact_rt=True`) | `139.46 ms` / `114.69 ms` (`exact_rt=True`) | Fails (`EventEnum`) |
| Primary corpus (`44` real FL `25.1`–`26.1` files) | **`44/44` parse & `44/44` exact round-trip in `0.586s`** | `44/44` parse & `44/44` exact round-trip in `10.21s` | Fails (`EventEnum`) |
| `80.17 MiB` real project read / write / `PeakWorkingSetSize` | **`26.52 ms` / `24.15 ms`** (`245.4 MiB` peak incl. I/O) | `251.86 ms` / `265.19 ms` (`200.7 MiB` read, `292.2 MiB` save) | Fails (`EventEnum`) |
| FL `26.1.7` `/R /Ewav` after `Empty.flp` tempo edit | `exit=0` (`312,316 B` WAV) | `exit=0` (`312,288 B` WAV) | N/A |
| Empty/trailing pattern block surfacing (`26.1.x` tests) | Exposes all blocks (`2`/`2` and `12`/`12`) | Filters/omits trailing unpopulated patterns (`1`/`2` and `7`/`12`) | N/A |
| Native FL plugin parameter decoding | Preserves `eid 213` verbatim (`Arc<[u8]>`) | Provides typed decoders for several native FL plugins | Partial typed decoders (when running on older Python/deps) |

Summary: `openflp` outperforms `pyflp-community` in latency (`~10x–996x` read, `~11x–948x` write), save peak memory on `80 MiB` files (`245.4 MiB` vs `292.2 MiB`), lossless preservation on FL `10`/`11`, and complete pattern-block visibility, while `pyflp-community` currently decodes internal parameters of some native FL Studio plugins that `openflp 0.1.0` intentionally preserves as opaque binary blobs.

---

## Known Gaps & Manual Verification

1. **FL Studio `10.0 – 10.8` and interactive GUI round-trip on FL 10–21**: Verified via file parsing and round-trip; live FL Studio 10–21 builds are not installed locally.
2. **FL Studio `26.2`**: Local FL Studio is `26.1.7.5654`; files generated with explicit `26.2.0` headers trigger FL Studio's newer-version prompt on `26.1.7` (`Project::new()` therefore defaults to `26.1.7`).
3. **Interactive GUI inspection**: Automated `/R /Ewav` proves project loading, graph setup, and full audio rendering without fatal load errors, while visual DAW inspection (piano roll display, mixer UI knobs, automation curves, re-saving in GUI) requires opening generated copies interactively in FL Studio (`write_demo` or `validate_corpus --export-edits <tmp_dir>`).
