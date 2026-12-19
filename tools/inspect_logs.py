"""Inspect local lab journals. Python is only needed for this optional developer tool."""
import argparse
import json
import os
from pathlib import Path


METRICS = {"health", "suspended", "stopped"}
AUDIO_FAULTS = ("missing_frames", "device_underruns", "rejected", "clipped")
OPEN = "open session or unclean exit"


def default_logs(system, env):
    if system == "nt":
        root = Path(env["LOCALAPPDATA"])
    else:
        root = Path(env.get("XDG_DATA_HOME", ""))
        if not root.is_absolute():
            root = Path(env["HOME"]) / ".local/share"
    current = root / "IGMP/player-v1/diagnostics"
    legacy = root / "IGMP/dev/diagnostics"
    return legacy if not current.exists() and legacy.is_dir() else current


def playback_counters(events):
    """A resumed deck may continue the same counters after a failed handoff."""
    last = None
    for row in events:
        if row["event"] == "output_confirmed":
            if last:
                yield last
            last = None
        elif row["event"] in METRICS and isinstance(row.get("value"), dict):
            last = row["value"]
    if last:
        yield last


def playback_summary(events):
    control = None
    for row in events:
        event = row["event"]
        if event in ("output_confirmed", "next", "resume", "pause", "interrupt"):
            control = f"{event} at {row['elapsed_ms']} ms"
        elif event in ("stopped", "suspended"):
            control = None
        elif event == "output_shortfall":
            context = f" after {control}" if control else ""
            sample = row.get("value")
            detail = ""
            if isinstance(sample, dict):
                for key in ("missing_frames", "consumed", "max_callback_frames"):
                    if type(sample.get(key)) is int:
                        detail += f" {key}={sample[key]}"
            yield f"  first shortfall at {row['elapsed_ms']} ms{context}{detail}"
    for sample in playback_counters(events):
        fields = ("active_ms", "consumed", "device_opens", "device_resumes",
                  "device_warnings", *AUDIO_FAULTS, "max_callback_frames")
        counters = " ".join(f"{k}={sample[k]}" for k in fields if k in sample)
        yield f"  {sample.get('pack', '?')} r{sample.get('revision', '?')} {counters}"


def slow_intervals(events):
    """Compare continuous health samples, including time spent in musical rests."""
    previous = worst = None
    count = 0
    for row in events:
        event = row["event"]
        if event in ("pause", "interrupt", "resume", "stopped", "suspended",
                     "failure", "output_confirmed"):
            previous = None
        if event != "health":
            continue
        data = row.get("value")
        if not isinstance(data, dict) or type(data.get("active_ms")) is not int:
            previous = None
            continue
        current = (row["elapsed_ms"], data["active_ms"], data.get("pack"), data.get("revision"))
        if previous and current[2:] == previous[2:]:
            wall, active = current[0] - previous[0], current[1] - previous[1]
            # Exclude short intervals. A delayed driver can make small forward
            # steps forever without ever reporting a single buffer underrun.
            if wall >= 30_000 and active * 5 < wall * 4:
                count += 1
                if worst is None or active * worst[0] < worst[1] * wall:
                    worst = (wall, active)
        previous = current
    return (count, *worst) if worst else None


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
        errors.append(OPEN)
    if any((e["event"] == "failure" or e["event"].endswith(("_error", "_timeout", "_failed")))
           and not (e["event"] == "asset_failed" and e.get("value") == 0)
           for e in events):
        errors.append("recorded playback failure")
    faults = set()
    for row in events:
        if row["event"] not in METRICS and row["event"] != "output_shortfall":
            continue
        if not isinstance(row.get("value"), dict):
            continue
        for field in AUDIO_FAULTS:
            counter = row["value"].get(field, 0)
            if type(counter) is not int or counter < 0:
                errors.append(f"invalid {field} at event {row.get('seq')}")
            elif counter > 0:
                faults.add(field)
    errors.extend(sorted(faults))
    if delay := slow_intervals(events):
        count, wall, active = delay
        errors.append(f"slow playback x{count}, worst {active}/{wall} ms")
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
    parser.add_argument("--live", action="store_true", help="allow the last journal to be open")
    parser.add_argument("--strict-assets", action="store_true", help="require original recordings, including ambience")
    args = parser.parse_args()
    paths = args.paths or [default_logs(os.name, os.environ)]
    files = [f for p in paths for f in (sorted(p.glob("*.jsonl")) if p.is_dir() else [p])]
    if not files:
        parser.error("no journal files")
    failed = False
    for path in files:
        if not path.is_file():
            parser.error(f"journal not found: {path}")
        events, errors = inspect(path)
        fallbacks = [e.get("value") for e in events if e["event"] == "library_fallback"]
        if fallbacks:
            last = fallbacks[-1]
            kind = last.get("kind") if isinstance(last, dict) else None
            if kind not in ("Network", "Integrity", "Missing", "Incompatible", "Changed",
                            "Device", "Storage", "Program"):
                kind = "Unknown"
            print(f"{path.name} using saved catalog after refresh x{len(fallbacks)} (last: {kind})")
        live = args.live and path == files[-1] and OPEN in errors
        if live:
            errors.remove(OPEN)
        shared = any(e["event"] in ("output_confirmed", "prepared_resources") for e in events)
        if shared and args.strict_assets:
            errors.append("cannot establish recording provenance from shared journals")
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
        status = "OPEN" if live else "OK"
        print(path.name, len(events), "events", ", ".join(errors) or status)
        for line in playback_summary(events):
            print(line)
        if args.sounds and shared:
            starts = sum(len(e["value"]) for e in events
                         if e["event"] == "voices" and isinstance(e.get("value"), list))
            print(f"  {starts} voice starts")
        elif args.sounds:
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
