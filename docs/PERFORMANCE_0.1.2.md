# Performance results for 0.1.2

Windows x86-64, release builds, same machine. Baseline is commit 5ed6b76. The synthetic benchmark was run three times per build, alternating builds after compilation. Values below are medians in MiB/s. Raw includes materialization of owned events. Full read includes container parsing, event materialization and semantic interpretation.

| Input | Raw before | Raw after | Change | Full read before | Full read after | Change |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 64 notes | 2776.3 | 4651.5 | +67.5% | 481.0 | 1114.4 | +131.7% |
| 2,000 notes | 15503.4 | 25951.8 | +67.4% | 636.8 | 969.9 | +52.3% |
| 20,000 notes | 3953.6 | 4331.8 | +9.6% | 891.4 | 1211.9 | +36.0% |

Run `cargo bench --bench parse_benchmark` to reproduce the current measurements. The benchmark also reports streaming iteration, writing and round trips. Iteration can skip large payloads without decoding their records, so its throughput is not full parsing throughput.

The local corpus validation covered 1,395 files, 12,856.61 MiB and 4,590,503 events. The run took 32.585 seconds including round trips and selected edits. It verified 45 primary projects, 39 selected backups and 84 isolated tempo edits. This is end-to-end validation timing, not a pure parse benchmark.

The main changes target event allocation, repeated payloads, fixed-size record reads and mixer lookups. No explicit SIMD intrinsics or architecture-specific dependencies were introduced. The portable scans may be auto-vectorized by the compiler; generated instructions and scalar-versus-SIMD speed were not independently verified. No comparable peak-memory or allocation counts were measured. Separate semantic-only timings and Linux, macOS and ARM64 performance measurements remain outstanding.