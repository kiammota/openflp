"""Compare two FLP files at raw byte and event-stream levels."""

from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path
from typing import Any

from .parser import FlpEvent, inspect_bytes


@dataclass(frozen=True)
class EventDiffEntry:
    kind: str  # "changed" | "added" | "removed"
    index_a: int | None
    index_b: int | None
    event_id: int
    offset_a: int | None
    offset_b: int | None
    size_a: int | None
    size_b: int | None
    context: str

    def to_dict(self) -> dict[str, Any]:
        return {
            "kind": self.kind,
            "index_a": self.index_a,
            "index_b": self.index_b,
            "event_id": self.event_id,
            "offset_a": self.offset_a,
            "offset_b": self.offset_b,
            "size_a": self.size_a,
            "size_b": self.size_b,
            "context": self.context,
        }


def diff_byte_offsets(bytes_a: bytes, bytes_b: bytes, max_ranges: int = 64) -> list[dict[str, int]]:
    """Finds contiguous byte ranges where two buffers differ."""
    limit = min(len(bytes_a), len(bytes_b))
    ranges: list[dict[str, int]] = []
    in_diff = False
    start = 0

    for i in range(limit):
        if bytes_a[i] != bytes_b[i]:
            if not in_diff:
                in_diff = True
                start = i
        elif in_diff:
            ranges.append({"start": start, "end": i, "length": i - start})
            in_diff = False
            if len(ranges) >= max_ranges:
                return ranges

    if in_diff and len(ranges) < max_ranges:
        ranges.append({"start": start, "end": limit, "length": limit - start})

    if len(bytes_a) != len(bytes_b) and len(ranges) < max_ranges:
        ranges.append({"start": limit, "end": max(len(bytes_a), len(bytes_b)), "length": abs(len(bytes_a) - len(bytes_b))})
    return ranges


def diff_events(events_a: list[FlpEvent], events_b: list[FlpEvent]) -> list[EventDiffEntry]:
    """Compares two event streams index-by-index up to the common length plus tail."""
    diffs: list[EventDiffEntry] = []
    common = min(len(events_a), len(events_b))

    for i in range(common):
        ea = events_a[i]
        eb = events_b[i]
        if ea.event_id != eb.event_id or ea.payload != eb.payload:
            diffs.append(
                EventDiffEntry(
                    kind="changed",
                    index_a=ea.index,
                    index_b=eb.index,
                    event_id=eb.event_id,
                    offset_a=ea.offset,
                    offset_b=eb.offset,
                    size_a=ea.size,
                    size_b=eb.size,
                    context=eb.context,
                )
            )

    for ea in events_a[common:]:
        diffs.append(
            EventDiffEntry(
                kind="removed",
                index_a=ea.index,
                index_b=None,
                event_id=ea.event_id,
                offset_a=ea.offset,
                offset_b=None,
                size_a=ea.size,
                size_b=None,
                context=ea.context,
            )
        )

    for eb in events_b[common:]:
        diffs.append(
            EventDiffEntry(
                kind="added",
                index_a=None,
                index_b=eb.index,
                event_id=eb.event_id,
                offset_a=None,
                offset_b=eb.offset,
                size_a=None,
                size_b=eb.size,
                context=eb.context,
            )
        )

    return diffs


def diff_files(path_a: str | Path, path_b: str | Path) -> dict[str, Any]:
    raw_a = Path(path_a).read_bytes()
    raw_b = Path(path_b).read_bytes()
    insp_a = inspect_bytes(raw_a)
    insp_b = inspect_bytes(raw_b)
    ev_diffs = diff_events(insp_a.events, insp_b.events)
    return {
        "file_a": str(path_a),
        "file_b": str(path_b),
        "version_a": insp_a.version_raw,
        "version_b": insp_b.version_raw,
        "event_count_a": len(insp_a.events),
        "event_count_b": len(insp_b.events),
        "byte_diff_ranges": diff_byte_offsets(raw_a, raw_b),
        "event_diff_count": len(ev_diffs),
        "event_diffs": [d.to_dict() for d in ev_diffs[:100]],
    }
