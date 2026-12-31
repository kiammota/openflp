"""Independent pure-Python FLP binary parser and structural inspector (MIT)."""

from __future__ import annotations

from collections import defaultdict
from dataclasses import dataclass, field
from pathlib import Path
import struct
from typing import Any


@dataclass(frozen=True)
class FlpHeader:
    chunk_size: int
    format: int
    channel_count: int
    ppq: int


@dataclass(frozen=True)
class FlpEvent:
    index: int
    offset: int
    event_id: int
    payload: bytes
    context: str

    @property
    def size(self) -> int:
        return len(self.payload)

    def as_int(self) -> int | None:
        if len(self.payload) in (1, 2, 4):
            return int.from_bytes(self.payload, "little")
        return None

    def to_dict(self, include_hex: bool = False) -> dict[str, Any]:
        out: dict[str, Any] = {
            "index": self.index,
            "offset": self.offset,
            "id": self.event_id,
            "size": len(self.payload),
            "context": self.context,
        }
        val = self.as_int()
        if val is not None:
            out["int"] = val
        if include_hex:
            out["hex"] = self.payload[:64].hex()
        return out


@dataclass
class FlpInspection:
    header: FlpHeader
    data_offset: int
    data_size: int
    trailing_bytes: int
    version_raw: str | None
    version_tuple: tuple[int, ...] | None
    string_encoding: str
    events: list[FlpEvent] = field(default_factory=list)

    def summary_dict(self) -> dict[str, Any]:
        tempo_bpm = 140.0
        ts_num = 4
        ts_den = 4
        channels: list[dict[str, Any]] = []
        patterns: list[dict[str, Any]] = []
        mixer_inserts = 0
        mixer_volumes: dict[int, float] = {}
        mixer_stereo_sep: dict[int, float] = {}
        automations: list[dict[str, Any]] = []
        playlist_item_count = 0

        cur_ch: dict[str, Any] | None = None
        cur_pat: dict[str, Any] | None = None
        in_mixer = False
        t2 = self.version_tuple[:2] if self.version_tuple else (26, 1)
        mixer_base = 0x2000 if t2 < (24, 2) else 0x7000

        for ev in self.events:
            eid = ev.event_id
            if eid == 156:
                tempo_bpm = (ev.as_int() or 0) / 1000.0
            elif eid == 66:
                tempo_bpm = float(ev.as_int() or 140)
            elif eid == 17 and not in_mixer and cur_ch is None and cur_pat is None:
                ts_num = ev.as_int() or 4
            elif eid == 18 and not in_mixer and cur_ch is None and cur_pat is None:
                ts_den = ev.as_int() or 4
            elif eid == 64:
                cur_ch = {
                    "index": ev.as_int(),
                    "name": "",
                    "plugin": "",
                    "mixer_track": None,
                    "volume": None,
                    "pan": None,
                }
                channels.append(cur_ch)
                cur_pat = None
            elif eid == 65:
                cur_pat = {"index": ev.as_int(), "name": "", "note_count": 0}
                patterns.append(cur_pat)
                cur_ch = None
            elif eid == 236:
                in_mixer = True
                mixer_inserts += 1
                cur_ch = None
                cur_pat = None
            elif eid in (203, 192) and cur_ch is not None and not in_mixer:
                if eid == 203 or not cur_ch["name"]:
                    cur_ch["name"] = decode_text(ev.payload, self.string_encoding)
            elif eid == 201 and cur_ch is not None and not in_mixer:
                cur_ch["plugin"] = decode_text(ev.payload, self.string_encoding)
            elif eid == 104 and cur_ch is not None and not in_mixer:
                cur_ch["mixer_track"] = ev.as_int()
            elif eid == 22 and mixer_base == 0x2000 and cur_ch is not None and not in_mixer:
                if cur_ch["mixer_track"] is None:
                    signed = ev.payload[0] - 256 if ev.payload and ev.payload[0] >= 128 else (ev.payload[0] if ev.payload else -1)
                    if signed >= 0:
                        cur_ch["mixer_track"] = signed
            elif eid == 219 and cur_ch is not None and not in_mixer and len(ev.payload) >= 12:
                pan_i, vol_i, _pitch_i = struct.unpack_from("<iii", ev.payload, 0)
                cur_ch["pan"] = (pan_i - 6400) / 6400.0
                cur_ch["volume"] = vol_i / 12800.0
            elif eid == 234 and len(ev.payload) >= 21:
                decl = int.from_bytes(ev.payload[17:21], "little")
                avail = (len(ev.payload) - 21) // 24
                automations.append({
                    "channel_index": cur_ch["index"] if cur_ch is not None else 0,
                    "point_count": min(decl, avail),
                })
            elif eid == 193 and cur_pat is not None:
                cur_pat["name"] = decode_text(ev.payload, self.string_encoding)
            elif eid == 224 and cur_pat is not None:
                cur_pat["note_count"] += len(ev.payload) // 24
            elif eid == 233:
                t3 = self.version_tuple[:3] if self.version_tuple else (26, 1, 0)
                rec = 88 if t3 >= (26, 0, 0) else (80 if t3 >= (24, 2, 0) else (60 if t3 >= (20, 99, 0) else 32))
                playlist_item_count += len(ev.payload) // rec
            elif eid == 225:
                for off in range(0, len(ev.payload) - 11, 12):
                    _head, target, val = struct.unpack_from("<IIi", ev.payload, off)
                    place = target >> 16
                    param = target & 0xFFFF
                    if place >= mixer_base and not (mixer_base != 0x2000 and place == 0x4000):
                        ins_idx = (place - mixer_base) >> 6
                        if param == 0x1FC0:
                            mixer_volumes[ins_idx] = val / 12800.0
                        elif param == 0x1FC2:
                            mixer_stereo_sep[ins_idx] = max(-1.0, min(1.0, val / 64.0))

        return {
            "ppq": self.header.ppq,
            "channel_count_header": self.header.channel_count,
            "version": self.version_raw,
            "string_encoding": self.string_encoding,
            "tempo_bpm": tempo_bpm,
            "time_signature": [ts_num, ts_den],
            "channels": channels,
            "patterns": patterns,
            "automations": automations,
            "playlist_item_count": playlist_item_count,
            "mixer_insert_count": mixer_inserts,
            "mixer_volumes": mixer_volumes,
            "mixer_stereo_sep": mixer_stereo_sep,
            "raw_event_count": len(self.events),
        }


def parse_version_tuple(raw: str) -> tuple[int, ...] | None:
    parts: list[int] = []
    for p in raw.strip().rstrip("\x00").split("."):
        if not p.isdigit():
            return tuple(parts) if parts else None
        parts.append(int(p))
    return tuple(parts) if parts else None


def decode_text(payload: bytes, encoding: str) -> str:
    if encoding == "utf-16le":
        even = len(payload) & ~1
        text = payload[:even].decode("utf-16le", errors="replace")
        return text.split("\x00", 1)[0]
    raw = payload.split(b"\x00", 1)[0]
    return raw.decode("cp1252", errors="replace")


def _read_varint(buf: bytes, pos: int, end: int) -> tuple[int, int]:
    val = 0
    shift = 0
    for i in range(5):
        if pos >= end:
            raise ValueError(f"Unexpected EOF reading varint at offset {pos:#x}")
        b = buf[pos]
        pos += 1
        if i == 4 and (b & 0xF0):
            raise ValueError(f"Varint overflow at offset {pos - 1:#x}")
        val |= (b & 0x7F) << shift
        if not (b & 0x80):
            return val, pos
        shift += 7
    raise ValueError(f"Varint exceeded 5 bytes at offset {pos:#x}")


def inspect_bytes(data: bytes) -> FlpInspection:
    if len(data) < 14 or data[:4] != b"FLhd":
        raise ValueError("Invalid FLhd magic or truncated header")
    hd_size = struct.unpack_from("<I", data, 4)[0]
    if hd_size < 6 or 8 + hd_size > len(data):
        raise ValueError(f"Invalid FLhd chunk size: {hd_size}")
    fmt, nch, ppq = struct.unpack_from("<HHH", data, 8)
    header = FlpHeader(chunk_size=hd_size, format=fmt, channel_count=nch, ppq=ppq)

    dt_off = 8 + hd_size
    if dt_off + 8 > len(data) or data[dt_off : dt_off + 4] != b"FLdt":
        raise ValueError(f"Invalid or missing FLdt chunk at offset {dt_off:#x}")
    dt_size = struct.unpack_from("<I", data, dt_off + 4)[0]
    data_offset = dt_off + 8
    end = data_offset + dt_size
    if end > len(data):
        raise ValueError(f"Truncated FLdt chunk: declared {dt_size}, available {len(data) - data_offset}")

    pos = data_offset
    version_raw: str | None = None
    version_tuple: tuple[int, ...] | None = None
    ac_size = 4
    string_encoding = "utf-16le"
    events: list[FlpEvent] = []

    context = "project"
    next_insert = 0
    current_insert: int | None = None

    while pos < end:
        ev_off = pos
        eid = data[pos]
        pos += 1
        if eid < 64:
            if pos + 1 > end:
                raise ValueError(f"Truncated 1B event {eid} at {ev_off:#x}")
            payload = data[pos : pos + 1]
            pos += 1
        elif eid < 128:
            if pos + 2 > end:
                raise ValueError(f"Truncated 2B event {eid} at {ev_off:#x}")
            payload = data[pos : pos + 2]
            pos += 2
        elif eid == 0xAC:
            if pos + ac_size > end:
                raise ValueError(f"Truncated event 0xAC at {ev_off:#x}")
            payload = data[pos : pos + ac_size]
            pos += ac_size
        elif eid < 192:
            if pos + 4 > end:
                raise ValueError(f"Truncated 4B event {eid} at {ev_off:#x}")
            payload = data[pos : pos + 4]
            pos += 4
        else:
            length, pos = _read_varint(data, pos, end)
            if pos + length > end:
                raise ValueError(f"Truncated varint event {eid} (len={length}) at {ev_off:#x}")
            payload = data[pos : pos + length]
            pos += length

            if eid == 199 and version_raw is None:
                version_raw = payload.split(b"\x00", 1)[0].decode("ascii", errors="replace")
                version_tuple = parse_version_tuple(version_raw)
                if version_tuple is not None:
                    t3 = (
                        version_tuple[0],
                        version_tuple[1] if len(version_tuple) > 1 else 0,
                        version_tuple[2] if len(version_tuple) > 2 else 0,
                    )
                    ac_size = 3 if t3 >= (25, 2, 0) else 4
                    string_encoding = "utf-16le" if t3 >= (11, 5, 0) else "ansi"

        if eid == 64:
            context = f"channel[{int.from_bytes(payload, 'little')}]"
        elif eid == 65:
            context = f"pattern[{int.from_bytes(payload, 'little')}]"
        elif eid == 99:
            context = f"arrangement[{int.from_bytes(payload, 'little')}]"
        elif eid == 236:
            current_insert = next_insert
            next_insert += 1
            context = f"mixer[{current_insert}]"
        elif eid == 98 and current_insert is not None:
            context = f"mixer[{current_insert}].slot[{int.from_bytes(payload, 'little')}]"
        elif eid == 235 and current_insert is not None:
            context = f"mixer[{current_insert}]"

        events.append(
            FlpEvent(
                index=len(events),
                offset=ev_off,
                event_id=eid,
                payload=payload,
                context=context,
            )
        )

    return FlpInspection(
        header=header,
        data_offset=data_offset,
        data_size=dt_size,
        trailing_bytes=len(data) - end,
        version_raw=version_raw,
        version_tuple=version_tuple,
        string_encoding=string_encoding,
        events=events,
    )


def inspect_file(path: str | Path) -> FlpInspection:
    return inspect_bytes(Path(path).read_bytes())


def group_events(events: list[FlpEvent]) -> list[dict[str, Any]]:
    """Groups events by (event_id, payload_size, context_kind)."""
    buckets: dict[tuple[int, int, str], list[FlpEvent]] = defaultdict(list)
    for ev in events:
        ctx_kind = ev.context.split("[", 1)[0]
        if ".slot" in ev.context:
            ctx_kind = "mixer.slot"
        buckets[(ev.event_id, ev.size, ctx_kind)].append(ev)

    rows = []
    for (eid, size, ctx_kind), items in sorted(buckets.items()):
        rows.append(
            {
                "event_id": eid,
                "hex_id": f"0x{eid:02x}",
                "size": size,
                "context_kind": ctx_kind,
                "count": len(items),
                "first_offset": items[0].offset,
                "sample_hex": items[0].payload[:24].hex(),
            }
        )
    return rows
