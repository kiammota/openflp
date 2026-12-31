"""CLI entrypoint for OpenFLP reverse-engineering & validation tools."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import sys

from .batch import analyze_folder, compare_with_rust
from .diff import diff_files
from .parser import group_events, inspect_file


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="openflp-inspect")
    sub = parser.add_subparsers(dest="cmd", required=True)

    p_insp = sub.add_parser("inspect", help="Inspect header and events of an .flp file")
    p_insp.add_argument("file", type=Path)
    p_insp.add_argument("--limit", type=int, default=100)

    p_grp = sub.add_parser("group", help="Group events by ID, size, and context")
    p_grp.add_argument("file", type=Path)

    p_json = sub.add_parser("json", help="Emit structured JSON summary")
    p_json.add_argument("file", type=Path)

    p_diff = sub.add_parser("diff", help="Diff two .flp files")
    p_diff.add_argument("file_a", type=Path)
    p_diff.add_argument("file_b", type=Path)

    p_batch = sub.add_parser("batch", help="Analyze all .flp files under a folder")
    p_batch.add_argument("folder", type=Path)
    p_batch.add_argument("--include-backups", action="store_true")

    p_cmp = sub.add_parser("compare-rust", help="Compare Python inspector vs Rust openflp JSON")
    p_cmp.add_argument("file", type=Path)
    p_cmp.add_argument("--repo", type=Path, default=Path("."))

    args = parser.parse_args(argv)

    if args.cmd == "inspect":
        insp = inspect_file(args.file)
        print(json.dumps(
            {
                "header": insp.header.__dict__,
                "version": insp.version_raw,
                "string_encoding": insp.string_encoding,
                "event_count": len(insp.events),
                "events": [e.to_dict(include_hex=True) for e in insp.events[: args.limit]],
            },
            indent=2,
        ))
    elif args.cmd == "group":
        insp = inspect_file(args.file)
        print(json.dumps(group_events(insp.events), indent=2))
    elif args.cmd == "json":
        insp = inspect_file(args.file)
        print(json.dumps(insp.summary_dict(), indent=2))
    elif args.cmd == "diff":
        print(json.dumps(diff_files(args.file_a, args.file_b), indent=2))
    elif args.cmd == "batch":
        print(json.dumps(analyze_folder(args.folder, include_backups=args.include_backups), indent=2))
    elif args.cmd == "compare-rust":
        res = compare_with_rust(args.file, args.repo)
        print(json.dumps({"file": res["file"], "match": res["match"], "mismatches": res["mismatches"]}, indent=2))
        return 0 if res["match"] else 1

    return 0


if __name__ == "__main__":
    sys.exit(main())
