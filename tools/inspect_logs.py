"""Inspect local lab journals. Python is only needed for this optional developer tool."""
import argparse
import json
import os
from pathlib import Path


def inspect(path):
    events = []
    errors = []
    for i, line in enumerate(path.read_bytes().splitlines(), 1):
        try:
            item = json.loads(line)
            if not isinstance(item, dict) or not isinstance(item.get("event"), str):
                raise ValueError("malformed event")
            if item.get("seq") != i:
                errors.append(f"sequence discontinuity at line {i}")
            if item.get("session") != path.stem:
                errors.append(f"session mismatch at line {i}")
            if not isinstance(item.get("elapsed_ms"), int):
                raise ValueError("bad clock")
            if events and item["elapsed_ms"] < events[-1]["elapsed_ms"]:
                errors.append(f"clock went backwards at line {i}")
            events.append(item)
        except (ValueError, UnicodeError):
            errors.append(f"damaged or incomplete line {i}")
    names = [e["event"] for e in events]
    if names[:1] != ["start"]:
        errors.append("no start")
    if names[-1:] != ["exit"]:
        errors.append("open session or unclean exit")
    if any(e["event"].endswith(("_error", "_timeout", "_failed"))
           and not (e["event"] == "asset_failed" and e.get("value") == 0)
           for e in events):
        errors.append("recorded playback failure")
    return events, errors


def check_test(events, expected_gap, pause):
    issues = []
    starts = [e for e in events if e["event"] in ("first_head", "first_callback", "first_pull")]
    if [e["value"] for e in starts] != ([1] if pause else [1, 2]):
        issues.append("missing or unexpected output")
    ends = [e for e in events if e["event"] == "drained"]
    if len(ends) != (1 if pause else 2):
        issues.append("incorrect completion count")
    if not any(e["event"] == "gap_deadline" for e in events):
        issues.append("no scheduled gap")
    if expected_gap is not None and ends:
        if pause:
            if not any(e["event"] == "pause" and ends[0]["elapsed_ms"] < e["elapsed_ms"] < ends[0]["elapsed_ms"] + expected_gap for e in events):
                issues.append("missing in-gap pause")
            if events[-1]["elapsed_ms"] < ends[0]["elapsed_ms"] + expected_gap:
                issues.append("stopped before original deadline")
        elif len(starts) == 2:
            error = starts[1]["elapsed_ms"] - ends[0]["elapsed_ms"] - expected_gap
            if abs(error) > 1000:
                issues.append(f"second track missed target by {error} ms")
    if any(e["event"] == "underruns" and e["value"] > 0 for e in events):
        issues.append("audio underrun")
    return issues


def sound_summary(events):
    from collections import Counter, defaultdict
    from statistics import median
    names = ("rain", "sheltered rain", "water", "thunder", "cave", "campfire",
             "lava", "lava pop", "sheep", "pig", "chicken", "cow", "rabbit", "bat", "impact", "sand", "dry grass")
    counts = Counter()
    levels = defaultdict(list)
    for event in events:
        value = event.get("value")
        if not isinstance(value, int):
            continue
        if event["event"] in ("ambient_local", "ambient_synth"):
            counts[value] += 1
        elif event["event"] == "shot_level":
            kind, loss = divmod(value, 10000)
            levels[kind].append(-loss / 10)
    for kind, name in enumerate(names, 12):
        if counts[kind]:
            samples = levels[kind]
            level = f", median peak 50ms RMS {median(samples):.1f} dBFS (n={len(samples)})" if samples else ""
            yield f"  {name}: {counts[kind]} starts{level}"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("paths", type=Path, nargs="*")
    parser.add_argument("--gap", type=int, help="check one two-phrase test, milliseconds")
    parser.add_argument("--pause", action="store_true")
    parser.add_argument("--sounds", action="store_true", help="count rendered events and summarize pre-mix levels")
    parser.add_argument("--timeline", action="store_true")
    parser.add_argument("--strict-assets", action="store_true", help="require original recordings, including ambience")
    args = parser.parse_args()
    paths = args.paths or [Path(os.environ["LOCALAPPDATA"]) / "IGMP/dev/diagnostics"]
    files = [f for p in paths for f in (sorted(p.glob("*.jsonl")) if p.is_dir() else [p])]
    if not files:
        parser.error("no journal files")
    failed = False
    for path in files:
        events, errors = inspect(path)
        if args.gap is not None:
            errors += check_test(events, args.gap, args.pause)
        fallback = sum(e["event"] == "ambient_synth" for e in events)
        if fallback:
            issue = f"ambient fallback x{fallback}"
            if args.strict_assets:
                errors.append(issue)
            else:
                print(path.name, "warning:", issue)
        if args.strict_assets and any(e["event"] == "music_import" or
                (e["event"] == "source" and e.get("value") == 0) for e in events):
            errors.append("non-catalog music")
        failed |= bool(errors)
        print(path.name, len(events), "events", ", ".join(errors) or "OK")
        if args.sounds:
            for row in sound_summary(events):
                print(row)
        if args.timeline:
            for e in events:
                tag_events = {"music_asset", "ambient_asset", "ambient_open_failed",
                              "ambient_header_failed", "ambient_format_failed", "ambient_decode_failed",
                              "ambient_length_failed", "ambient_empty"}
                value = e.get("value")
                if e["event"] in tag_events and isinstance(value, int):
                    value = f"{value:012x}"
                print(f'  {e["elapsed_ms"]:9d}  {e["event"]:22s} {value}')
    raise SystemExit(int(failed))


if __name__ == "__main__":
    main()
