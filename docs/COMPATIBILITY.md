# Version Compatibility Matrix

`openflp` separates compatibility by **operation** (Read, Lossless Round-Trip, Typed Editing, Project Creation) and **validation tier**:

- **Validated (Real Files)**: Verified against real `.flp` files from that release.
- **Synthetic Tested**: Verified via synthetic test fixtures and differential Python inspection (not yet opened and re-saved inside the interactive FL Studio GUI for every release).
- **Partially Interpreted**: Stream and major entities parse/round-trip cleanly; some version-specific fields remain raw/opaque.
- **Unknown**: Not yet observed; versions above `26.2` emit `DiagnosticCode::PostKnownVersion`.

---

## Matrix

| Version Range | Series | Read | Lossless Round-Trip | Typed Editing | Project Creation | Real Files | Key Structural Notes |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `10.0 – 10.9` | `Fl10` | Partial (`10.9.0` Verified) | Validated (Real Files) | Synthetic Tested | Synthetic Tested | 1 (`10.9.0`) | ANSI strings; 32B playlist items; 47B tracks; 105×5B mixer |
| `11.0 – 11.1` | `Fl11` | Validated (Real Files) | Validated (Real Files) | Synthetic Tested | Synthetic Tested | 60 (`11.0.3`–`11.1.1`) | ANSI strings; 32B playlist items; 47B tracks; 105×5B mixer |
| `11.5 – 12.5` | `Fl12` | Validated (Real Files) | Validated (Real Files) | Synthetic Tested | Synthetic Tested | 27 (`11.5.14`–`12.5.0.59`) | UTF-16LE strings; 32B playlist items; 49B tracks; 105×8B mixer |
| `12.9 – 20.9` | `Fl20` | Validated (Real Files) | Validated (Real Files) | Synthetic Tested | Synthetic Tested | 34 (`12.9.3`–`20.9.0`) | UTF-16LE; 32B playlist items; 61–66B tracks; 500 tracks; 127×12B mixer |
| `20.99 – 21.2` | `Fl21` | Validated (Real Files) | Validated (Real Files) | Synthetic Tested | Synthetic Tested | 35 (`20.99`–`21.2.99`) | UTF-16LE; 60B playlist items; 66B tracks; 127×12B mixer |
| `24.0 – 24.2` | `Fl2024` | Validated (Real Files) | Validated (Real Files) | Synthetic Tested | Synthetic Tested | 31 (`24.0.99`–`24.2.99`) | `24.2` introduces 80B playlist items, 70B tracks, dynamic mixer routing |
| `25.1 – 25.2` | `Fl2025` | Validated (Real Files) | Validated (Real Files) | Synthetic Tested | Synthetic Tested | 916 (`25.1.0`–`25.2.99`) | 80B playlist items; dynamic mixer inserts; `25.2.3+` uses 3B event `0xAC` |
| `26.0 – 26.1` | `Fl2026` | Validated (Real Files) | Validated (Real Files) | Synthetic Tested | Synthetic Tested | 766 (`26.1.0`–`26.1.7`) | 88B playlist items; 70B tracks; dynamic mixer; 3B event `0xAC` |
| `26.2` | `Fl2026` | Synthetic Tested | Synthetic Tested | Synthetic Tested | Synthetic Tested | 0 (gap documented) | Dynamic 25 mixer slots (`0..=24`); awaiting real `26.2` `.flp` sample |
| `> 26.2` | `PostKnown` | Best-effort + Warning | Validated via raw stream | Restricted | Not auto-generated | 0 | Emits `DiagnosticCode::PostKnownVersion` |

---

## Known Gaps & Manual FL Studio Verification

1. **FL Studio `10.0 – 10.8`**: Only `10.9.0` was available locally; earlier 10.x builds share `Fl10` heuristics.
2. **FL Studio `26.2`**: FL Studio 2026.2 introduced 25 dynamic mixer effect slots (`0..=24`) and absolute wrapper routing. `openflp` supports 25 slots for read, editing, and creation under synthetic tests, awaiting real-file confirmation from a project saved directly in FL Studio `26.2`.
3. **Interactive FL Studio GUI Check**: Launching `FL64.exe` (`FL Studio 2026`) with `/R /Ewav` from automated CLI sessions opens the interactive DAW UI/dialog and does not complete headlessly. To validate generated/edited `.flp` files inside FL Studio:
   1. Run `cargo run --example write_demo -- "%TEMP%\openflp_fl_check\created_demo.flp"`
   2. Run `cargo run --example write_demo -- --edit "C:\Program Files\Image-Line\FL Studio 2026\Data\System\Empty.flp" "%TEMP%\openflp_fl_check\edited_empty.flp"`
   3. Open both files in FL Studio 2026 (without modifying originals), confirm tempo (`132`/`136 BPM`), sampler channel, 4-beat pattern, playlist clips, and automation clip link, then re-save to a temporary copy to inspect FL's re-serialized output.
