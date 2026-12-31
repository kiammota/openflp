# Version Compatibility Matrix

`openflp` separates compatibility by **operation** (Parsing, Lossless Round-Trip, Typed Editing, Project Creation, and FL Studio Acceptance) and **validation tier**:

- **Validated (Real Files)**: Verified against real `.flp` projects (including 37 FL Studio 10 stock/demo `.flp` files spanning `4.0.1`–`10.0.9` plus a private corpus of 1,395 real projects spanning `20.9.2`, `25.1.6.4997`, `25.2.3.5171`, `26.1.1.5547`, and `26.1.7.5654`).
- **FL 10 / FL64 Verified**: Accepted, re-saved, and rendered cleanly to `.wav` audio by real `FL Studio 10` (`FL.exe` / `FLEngine.dll 10.0.0.9`) or `FL Studio 2026` (`FL64.exe 26.1.7.5654 /R /Ewav`).
- **Synthetic Tested**: Verified via synthetic test fixtures and differential Python inspection (awaiting real `.flp` or FL Studio confirmation).
- **Partially Interpreted**: Stream and major entities parse/round-trip cleanly; some version-specific fields remain raw/opaque.
- **Unknown**: Not yet observed; versions above `26.2` emit `DiagnosticCode::PostKnownVersion`.

---

## Matrix

| Version Range | Series | Parsing | Lossless Round-Trip | Typed Editing | Project Creation | FL Studio Acceptance (`FL.exe` / `FL64.exe`) | Key Structural Notes |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `10.0 – 10.0.9` | `Fl10` | **Validated (Real Files)** | **Validated (Real Files)** | **Validated (Real Files)** | **FL 10 Verified** (`Fl10` -> WAV & re-save) | **FL 10 Verified** (`FL.exe 10.0.0.9` GUI + Save + WAV) | ANSI strings; `eid 66` integer tempo; 32B items (99 tracks); 22B tracks; 105×5B mixer; 8 FX slots (`201`+`212`, no `eid 98`) |
| `11.0 – 11.1` | `Fl11` | **Validated (Real Files)** | **Validated (Real Files)** | **Validated (Real `11.1.0`)** | Synthetic Tested | **FL64 Verified** (edited `11.1.0` opened/saved in `26.2.3`) | ANSI strings; 32B items (199 tracks); 47B tracks; 105×5B mixer (`201`+`212`, no `98`) |
| `11.5 – 12.5` | `Fl12` | **Validated (Real Files)** | **Validated (Real Files)** | **Validated (Real `12.1.0`)** | Synthetic Tested | **FL64 Verified** (edited `12.1.0` opened/saved in `26.2.3`) | UTF-16LE strings; 32B items (199 tracks + upper group); 49B tracks; 105×8B mixer (`201`+`212` in `12.1`) |
| `12.9 – 20.9` | `Fl20` | Validated (Real Files) | Validated (Real Files) | **Validated (Real `20.9.2`)** | **FL64 CLI Verified** (`Fl20` -> WAV) | **FL64 CLI Verified** (de-VSTed `20.9.2` copy rendered) | UTF-16LE; 32B playlist items; 61–66B tracks; 500 tracks; 127×12B mixer; `0x2000` base |
| `20.99 – 21.2` | `Fl21` | **Validated (Real `21.2.1`)** | **Validated (Real `21.2.1`)** | **Validated (Real `21.2.1`)** | Synthetic Tested | Not tested (no native FL 21 install) | UTF-16LE; 60B playlist items; 66B tracks; 127×12B mixer; `PlaylistView` + LFO verified |
| `24.0 – 24.2` | `Fl2024` | Validated (Real Files) | Validated (Real Files) | Validated (Real Files) | Synthetic Tested | **FL64 CLI Verified** (edited `24.2.99` template) | `24.2` introduces 80B playlist items, 70B tracks, dynamic mixer routing |
| `25.1 – 25.2` | `Fl2025` | Validated (Real Files) | Validated (Real Files) | **Validated (892 Real / Primary Edited)** | Synthetic Tested | **FL64 CLI Verified** (edited `25.2.3` in FL 2026) | 80B items; dynamic mixer; `25.2.3+` uses 3B `0xAC`; GUI checks needed on VST-heavy files |
| `26.0 – 26.1` | `Fl2026` | Validated (Real Files) | Validated (Real Files) | **Validated (502 Real / Primary Edited)** | **FL64 CLI Verified** (`Project::new()` -> WAV `exit=0`) | **FL64 CLI Verified** (`26.1.1`, `26.1.7` edited & created) | 88B items; 70B tracks; Master requires `param_flags=0x0C` & `output=Some(0)` |
| `2026.2` | `Fl2026` | **Validated (Real `26.2.3`)** | **Validated (Real `26.2.3`)** | **Validated (Real `26.2.3`)** | **FL64 Verified** (`12` slots -> WAV `exit=0`) | **FL64 Verified** (`26.2.3.5893` GUI save & `/R /Ewav`) | Dynamic mixer FX slots (`eid 53` + post-slot `eid 98`); 12-slot project preserved cleanly |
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

1. **Real FL Studio `10.0.0.9` (`FL.exe`) interactive validation**:
   - All **37 / 37** factory/stock `.flp` files (`4.0.1`–`10.0.9`, including `NewStuff.flp` saved by `10.0.9` and `Basic with limiter.flp` saved by `10.0.0`) passed parsing, byte-for-byte round-trip, controlled semantic edits, and isolated tempo edits (`1,042` channels, `988` populated mixer FX slots decoded cleanly via `201`+`212`).
   - Temporary copies of `NewStuff.flp` (original copy, lossless round-trip, BPM `142`, multi-edit BPM/channel/note/mixer/routing/automation), edited `Basic with limiter.flp` (`145` BPM, channel name/vol/pan, added pattern/note/clip, mixer vol/pan/routing), and `Project::new_for_series(VersionSeries::Fl10)` (`125` BPM, stock WAV sample, pattern/notes, Track 1 clip, mixer insert + `Fruity Limiter`, automation clip + link) opened in `FL Studio 10` (`FL.exe` / `FLEngine.dll 10.0.0.9`) — with zero warning dialogs on `10.0.0` edited & created `Fl10` files, and only the expected demo-plugin dialog (`Harmless`, `Gross Beat`) on `NewStuff.flp`.
   - Re-saving those projects inside `FL Studio 10` (`File -> Save`) and re-parsing them with `openflp` confirmed all edited and created values (tempo, channel, sample path macro, notes, Track 1 placement, mixer insert vol/pan/routing, `Fruity Limiter` slot, and automation clip/link) persisted intact; both `05_created_fl10` (`125` BPM -> `2.640s` stereo WAV) and edited `Basic with limiter` (`145` BPM -> `1.660s` stereo WAV) rendered cleanly to non-silent PCM WAV inside `FL Studio 10`.
2. **FL Studio `11–21` live installs & interactive GUI visual check**: Parsing and round-trip are validated on real files (`FL 11.1.0`, `FL 12.1.0`, `FL 20.9.2`, `FL 21.2.1`), while live FL Studio `11–21` executables are not installed locally (`11.1.0` and `12.1.0` edited copies were verified inside `FL64.exe 26.2.3.5893`). Pixel-level visual confirmation of DAW UI knobs/piano roll in FL Studio still requires interactive human inspection.
3. **FL Studio `26.2.3` dynamic >10 mixer slots**: Validated with real `FL64.exe 26.2.3.5893` GUI save, re-parse, and `/R /Ewav` rendering on 12-slot created projects (`eid 53` + post-slot `eid 98`). Projects saved in unregistered/trial mode with empty `eid 200` and XOR-scrambled fixed events (`eid 37 != 1`, seen in `4 / 56` files in `Downloads`) emit an explicit `Warning` diagnostic and preserve raw bytes losslessly without altering numeric obfuscation.
