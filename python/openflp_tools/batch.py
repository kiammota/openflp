"""Batch folder analysis and Rust-vs-Python differential validation."""

from __future__ import annotations

from collections import Counter
import json
from pathlib import Path
import subprocess
from typing import Any

from .parser import inspect_file


def analyze_folder(root: str | Path, include_backups: bool = False) -> dict[str, Any]:
    root_path = Path(root)
    files = sorted(root_path.rglob("*.flp"))
    if not include_backups:
        files = [p for p in files if "Backup" not in p.parts]

    versions: Counter[str] = Counter()
    failures: list[dict[str, str]] = []
    event_counts: Counter[int] = Counter()
    parsed = 0

    for path in files:
        try:
            insp = inspect_file(path)
            parsed += 1
            versions[insp.version_raw or "unknown"] += 1
            for ev in insp.events:
                event_counts[ev.event_id] += 1
        except Exception as exc:
            failures.append({"file": str(path), "error": str(exc)})

    return {
        "root": str(root_path),
        "total_files": len(files),
        "parsed_ok": parsed,
        "failures": failures,
        "versions": dict(sorted(versions.items())),
        "distinct_event_ids": sorted(event_counts.keys()),
    }


def compare_with_rust(flp_path: str | Path, repo_root: str | Path) -> dict[str, Any]:
    """Runs `cargo run --example dump_json --features serde` and compares against Python summary."""
    insp = inspect_file(flp_path)
    py_summary = insp.summary_dict()

    proc = subprocess.run(
        [
            "cargo",
            "run",
            "--quiet",
            "--example",
            "dump_json",
            "--features",
            "serde",
            "--",
            str(flp_path),
        ],
        cwd=str(repo_root),
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        check=True,
    )
    rust_summary = json.loads(proc.stdout)

    mismatches: list[str] = []
    if py_summary["ppq"] != rust_summary["header"]["ppq"]:
        mismatches.append(f"ppq mismatch: py={py_summary['ppq']} rust={rust_summary['header']['ppq']}")
    if abs(py_summary["tempo_bpm"] - rust_summary["info"]["tempo_bpm"]) > 1e-3:
        mismatches.append(
            f"tempo mismatch: py={py_summary['tempo_bpm']} rust={rust_summary['info']['tempo_bpm']}"
        )
    if len(py_summary["channels"]) != len(rust_summary["channels"]):
        mismatches.append(
            f"channel count mismatch: py={len(py_summary['channels'])} rust={len(rust_summary['channels'])}"
        )
    if len(py_summary["patterns"]) != len(rust_summary["patterns"]):
        mismatches.append(
            f"pattern count mismatch: py={len(py_summary['patterns'])} rust={len(rust_summary['patterns'])}"
        )
    rust_pl_items = sum(a["item_count"] for a in rust_summary["arrangements"])
    if py_summary["playlist_item_count"] != rust_pl_items:
        mismatches.append(
            f"playlist item count mismatch: py={py_summary['playlist_item_count']} rust={rust_pl_items}"
        )
    for py_ch, ru_ch in zip(py_summary["channels"], rust_summary["channels"]):
        if py_ch["volume"] is not None and ru_ch["volume"] is not None:
            if abs(py_ch["volume"] - ru_ch["volume"]) > 1e-3:
                mismatches.append(f"channel {py_ch['index']} volume mismatch")
        if py_ch["mixer_track"] is not None and ru_ch["mixer_track"] is not None:
            if py_ch["mixer_track"] != ru_ch["mixer_track"]:
                mismatches.append(f"channel {py_ch['index']} mixer_track mismatch")
    for py_pat, ru_pat in zip(py_summary["patterns"], rust_summary["patterns"]):
        if py_pat["note_count"] != ru_pat["note_count"]:
            mismatches.append(
                f"pattern {py_pat['index']} note_count mismatch: py={py_pat['note_count']} rust={ru_pat['note_count']}"
            )
    if len(py_summary["automations"]) != len(rust_summary["automations"]):
        mismatches.append(
            f"automation count mismatch: py={len(py_summary['automations'])} rust={len(rust_summary['automations'])}"
        )
    for idx, (py_au, ru_au) in enumerate(zip(py_summary["automations"], rust_summary["automations"])):
        if py_au["point_count"] != ru_au["point_count"]:
            mismatches.append(
                f"automation {idx} point_count mismatch: py={py_au['point_count']} rust={ru_au['point_count']}"
            )
    for ins_idx, sep in py_summary["mixer_stereo_sep"].items():
        inserts = rust_summary["mixer"]["inserts"]
        if ins_idx < len(inserts) and inserts[ins_idx]["stereo_separation"] is not None:
            if abs(sep - inserts[ins_idx]["stereo_separation"]) > 1e-3:
                mismatches.append(f"mixer {ins_idx} stereo_separation mismatch")
    if py_summary["raw_event_count"] != rust_summary["raw_event_count"]:
        mismatches.append(
            f"raw_event_count mismatch: py={py_summary['raw_event_count']} rust={rust_summary['raw_event_count']}"
        )

    return {
        "file": str(flp_path),
        "match": len(mismatches) == 0,
        "mismatches": mismatches,
        "python": py_summary,
        "rust": rust_summary,
    }
