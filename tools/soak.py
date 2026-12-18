"""Join a Windows player journal and sampler CSV by UTC time, without replaying audio."""
import argparse
import csv
import json
from collections import Counter, defaultdict
from datetime import datetime
from pathlib import Path
from statistics import mean, median


def partition(rows, events):
    # CPU covers a whole sampling interval. Do not assign a transition interval
    # to either stable phase. A gap can still contain environment sounds.
    cursor = 0
    mode = "idle"
    active = False
    groups = defaultdict(list)
    previous = None
    for row in rows:
        end = datetime.fromisoformat(row["time"]).timestamp() * 1000
        changed = previous is None
        if previous is not None and end <= previous:
            raise ValueError("non-monotonic sample clock")
        while cursor < len(events) and events[cursor]["utc_ms"] <= end:
            event = events[cursor]
            cursor += 1
            name = event["event"]
            if name in ("first_callback", "first_pull"):
                mode = "music" if event.get("value") else "starting"
                active = True
            elif name in ("request", "skip"):
                mode = "starting"
            elif name == "drained":
                active = False
                mode = "gap"
            elif name == "pause":
                mode = "paused"
            elif name == "play":
                mode = "music" if active else "gap"
            elif name == "exit":
                mode = "closed"
            else:
                continue
            changed = True
        groups["transition" if changed else mode].append(row)
        previous = end
    return groups


def metrics(rows):
    result = {"n": len(rows)}
    for key in ("core_pct", "ws_mb", "private_mb", "resident_private_mb", "handles"):
        values = [float(r[key]) for r in rows if r.get(key)]
        if not values:
            continue
        result[key] = [round(x, 3) for x in (mean(values), median(values), max(values))]
    return result


def report(csv_path, log_path):
    with csv_path.open(encoding="utf-8-sig") as f:
        rows = list(csv.DictReader(f))
    with log_path.open(encoding="utf-8-sig") as f:
        events = [json.loads(line) for line in f if line.strip()]
    if not rows or not events:
        raise ValueError("empty input")
    times = [datetime.fromisoformat(r["time"]).timestamp() for r in rows]
    if events[0]["utc_ms"] > times[-1]*1000 or (
        events[-1]["event"] == "exit" and events[-1]["utc_ms"] < times[0]*1000
    ):
        raise ValueError("no overlap")
    if any(e["seq"] != i or e["session"] != events[0]["session"]
           for i, e in enumerate(events, 1)):
        raise ValueError("journal gap or mixed sessions")
    counts = Counter(e["event"] for e in events)
    late = [e["value"] for e in events if e["event"] == "late_ms"]
    bins = defaultdict(list)
    for t, row in zip(times, rows):
        bins[int((t-times[0])//3600)].append(row)
    return {
        "build": events[0]["build"],
        "duration_s": round(times[-1]-times[0]),
        "max_interval_s": round(max((b-a for a,b in zip(times,times[1:])),default=0),2),
        "unresponsive": sum(r["responsive"].lower() != "true" for r in rows),
        "events": dict(counts),
        "late_ms": late,
        "errors": [e["event"] for e in events if e["event"].endswith(
            ("_failed", "_timeout", "_error")) or e["event"] in ("ambient_synth","ambient_empty")],
        "columns": ["mean","median","max"],
        "overall": metrics(rows),
        "by_phase": {k: metrics(v) for k,v in partition(rows,events).items()},
        "by_hour": [metrics(v) for v in bins.values()],
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("csv", type=Path)
    parser.add_argument("journal", type=Path)
    args = parser.parse_args()
    print(json.dumps(report(args.csv, args.journal), indent=2))
