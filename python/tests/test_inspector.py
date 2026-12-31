"""Pytest validation suite for OpenFLP Python reverse-engineering tools and Rust differential parity."""

from __future__ import annotations

from pathlib import Path
import struct

import pytest

from openflp_tools.batch import analyze_folder, compare_with_rust
from openflp_tools.diff import diff_byte_offsets, diff_events
from openflp_tools.parser import group_events, inspect_bytes


def build_synthetic_flp(version: str = "26.1.7.5654", tempo_millis: int = 128000, ppq: int = 96) -> bytes:
    events = bytearray()
    # 199: ProjectVersion (ASCII null-terminated)
    ver_bytes = version.encode("ascii") + b"\x00"
    events.extend([199, len(ver_bytes)])
    events.extend(ver_bytes)

    # 172 (0xAC): 3 bytes in 25.2+, 4 bytes earlier
    ver_parts = tuple(int(x) for x in version.split(".")[:2])
    if ver_parts >= (25, 2):
        events.extend([172, 0x01, 0x01, 0x00])
    else:
        events.extend([172, 0x01, 0x01, 0x00, 0x00])

    # 156: TempoMillis
    events.append(156)
    events.extend(struct.pack("<I", tempo_millis))

    # 64: NewChannel 0 + 203 ObjectName "Kick" (UTF-16LE) + 219 ChannelLevels
    events.append(64)
    events.extend(struct.pack("<H", 0))
    name_u16 = "Kick\x00".encode("utf-16le")
    events.extend([203, len(name_u16)])
    events.extend(name_u16)
    levels = struct.pack("<iiiiii", 6400, 9600, 0, 256, 0, 0)
    events.extend([219, len(levels)])
    events.extend(levels)

    # 65: NewPattern 1 + 224 Note (24 bytes)
    events.append(65)
    events.extend(struct.pack("<H", 1))
    note = struct.pack("<IHHIiHBBBBBB", 0, 0x4000, 0, 48, 60, 120, 64, 0, 64, 100, 128, 128)
    events.extend([224, len(note)])
    events.extend(note)

    # 64: NewChannel 1 (AutomationClip) + 234 (21B header + 2 points + 112B tail)
    events.append(64)
    events.extend(struct.pack("<H", 1))
    events.extend([21, 5])
    auto_hdr = bytearray(21)
    auto_hdr[17:21] = struct.pack("<I", 2)
    pt0 = struct.pack("<ddfBBBB", 0.0, 0.25, 0.0, 0, 0, 0, 0)
    pt1 = struct.pack("<ddfBBBB", 4.0, 0.75, 0.5, 2, 0, 0, 2)
    auto_payload = bytes(auto_hdr) + pt0 + pt1 + (b"\x00" * 112)
    events.extend([234, len(auto_payload) & 0x7F | 0x80, len(auto_payload) >> 7])
    events.extend(auto_payload)

    # 236 + 225 mixer stereo separation (-32 => -0.5)
    events.extend([236, 12])
    events.extend(b"\x00" * 12)
    mp = struct.pack("<IIi", 0, 0x7000 << 16 | 0x1FC2, -32)
    events.extend([225, len(mp)])
    events.extend(mp)

    header = b"FLhd" + struct.pack("<IHHH", 6, 0, 2, ppq)
    data_chunk = b"FLdt" + struct.pack("<I", len(events)) + bytes(events)
    return header + data_chunk


def test_inspect_modern_and_legacy_synthetic_flps() -> None:
    modern = inspect_bytes(build_synthetic_flp("26.1.7.5654", 132000, 192))
    summary = modern.summary_dict()
    assert summary["ppq"] == 192
    assert summary["tempo_bpm"] == pytest.approx(132.0)
    assert summary["channels"][0]["name"] == "Kick"
    assert summary["patterns"][0]["note_count"] == 1
    assert summary["automations"][0]["point_count"] == 2
    assert summary["mixer_stereo_sep"][0] == pytest.approx(-0.5)

    legacy = inspect_bytes(build_synthetic_flp("20.8.3.2304", 140000, 96))
    assert legacy.summary_dict()["tempo_bpm"] == pytest.approx(140.0)


def test_group_and_diff_events() -> None:
    a = build_synthetic_flp("26.1.7.5654", 120000)
    b = build_synthetic_flp("26.1.7.5654", 125000)

    insp_a = inspect_bytes(a)
    insp_b = inspect_bytes(b)

    groups = group_events(insp_a.events)
    assert any(g["event_id"] == 156 and g["count"] == 1 for g in groups)

    byte_diffs = diff_byte_offsets(a, b)
    assert len(byte_diffs) == 1

    ev_diffs = diff_events(insp_a.events, insp_b.events)
    assert len(ev_diffs) == 1
    assert ev_diffs[0].event_id == 156


def test_rejects_truncated_and_corrupted_inputs() -> None:
    valid = build_synthetic_flp()
    with pytest.raises(ValueError):
        inspect_bytes(b"BAD!" + valid[4:])
    with pytest.raises(ValueError):
        inspect_bytes(valid[:-3])


def test_batch_folder_and_rust_differential(tmp_path: Path) -> None:
    f1 = tmp_path / "song_a.flp"
    f1.write_bytes(build_synthetic_flp("26.1.7.5654", 128000, 96))

    report = analyze_folder(tmp_path)
    assert report["total_files"] == 1
    assert report["parsed_ok"] == 1
    assert report["versions"] == {"26.1.7.5654": 1}

    repo_root = Path(__file__).resolve().parents[2]
    cmp_res = compare_with_rust(f1, repo_root)
    assert cmp_res["match"], cmp_res["mismatches"]


def test_python_parses_rust_created_flp_with_differential_parity(tmp_path: Path) -> None:
    import subprocess

    out_flp = tmp_path / "rust_created.flp"
    repo_root = Path(__file__).resolve().parents[2]
    proc = subprocess.run(
        ["cargo", "run", "--quiet", "--example", "write_demo", "--", str(out_flp)],
        cwd=repo_root,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        check=True,
    )
    assert out_flp.exists(), proc.stderr
    insp = inspect_bytes(out_flp.read_bytes())
    summary = insp.summary_dict()
    assert summary["tempo_bpm"] == pytest.approx(132.0)
    assert summary["channels"][0]["name"] == "Kick"
    assert summary["patterns"][0]["note_count"] == 4
    assert summary["automations"][0]["point_count"] == 2

    cmp_res = compare_with_rust(out_flp, repo_root)
    assert cmp_res["match"], cmp_res["mismatches"]

