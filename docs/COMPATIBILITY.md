# Version Compatibility Matrix

`openflp` tracks compatibility explicitly by FL Studio era and validation tier:

- **Validated (Real Files)**: Verified against real `.flp` files from that release (zero parse failures, zero partial record remainders).
- **Synthetic Tested**: Verified via synthetic binary fixtures built from documented behavior.
- **Partially Interpreted**: Stream and major entities parse cleanly; some version-specific fields remain raw/opaque.
- **Unknown**: Not yet observed; versions above `26.2` emit `DiagnosticCode::PostKnownVersion`.

---

## Matrix

| Version Range | Series | Container & Events | Semantic Model | Observed Real Files | Key Structural Notes |
| --- | --- | --- | --- | --- | --- |
| `10.0 – 10.9` | `Fl10` | Validated (Real Files) | Partially Interpreted | 1 (`10.9.0`) | ANSI strings; 32B playlist items; 47B tracks; 105×5B mixer |
| `11.0 – 11.1` | `Fl11` | Validated (Real Files) | Validated (Real Files) | 60 (`11.0.3`–`11.1.1`) | ANSI strings; 32B playlist items; 47B tracks; 105×5B mixer |
| `11.5 – 12.5` | `Fl12` | Validated (Real Files) | Validated (Real Files) | 27 (`11.5.14`–`12.5.0.59`) | UTF-16LE strings; 32B playlist items; 49B tracks; 105×8B mixer |
| `12.9 – 20.9` | `Fl20` | Validated (Real Files) | Validated (Real Files) | 34 (`12.9.3`–`20.9.0`) | UTF-16LE; 32B playlist items; 61–66B tracks; 500 tracks; 127×12B mixer |
| `20.99 – 21.2` | `Fl21` | Validated (Real Files) | Validated (Real Files) | 35 (`20.99`–`21.2.99`) | UTF-16LE; 60B playlist items; 66B tracks; 127×12B mixer |
| `24.0 – 24.2` | `Fl2024` | Validated (Real Files) | Validated (Real Files) | 31 (`24.0.99`–`24.2.99`) | `24.2` introduces 80B playlist items, 70B tracks, dynamic mixer routing |
| `25.1 – 25.2` | `Fl2025` | Validated (Real Files) | Validated (Real Files) | 916 (`25.1.0`–`25.2.99`) | 80B playlist items; dynamic mixer inserts; `25.2.3+` uses 3B event `0xAC` |
| `26.0 – 26.1` | `Fl2026` | Validated (Real Files) | Validated (Real Files) | 766 (`26.1.0`–`26.1.7`) | 88B playlist items; 70B tracks; dynamic mixer; 3B event `0xAC` |
| `26.2` | `Fl2026` | Synthetic Tested | Partially Interpreted | 0 (gap documented) | Dynamic 25 mixer slots (`0..=24`); no local `26.2` `.flp` file available yet |
| `> 26.2` | `PostKnown` | Best-effort | Best-effort + Warning | 0 | Emits `DiagnosticCode::PostKnownVersion` |

Total real `.flp` files validated locally (read-only): **1,870 files** (`13,351.05 MiB`, `5,908,309` events, `0` failures, `0` partial record remainders).

---

## Known Gaps

1. **FL Studio `10.0 – 10.8`**: Only `10.9.0` was available locally; earlier 10.x builds are treated identically by `Fl10` heuristics unless a discrepancy is reported.
2. **FL Studio `26.2`**: FL Studio 2026.2 introduced 25 dynamic mixer effect slots (`0..=24`) and absolute wrapper routing. `openflp` handles arbitrary slot indices dynamically and is covered by a synthetic 25-slot test, but awaits validation on a real `.flp` saved by FL Studio `26.2`.
