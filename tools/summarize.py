"""Report measured deltas from the prototype's private lab directory, not estimates."""
import csv
import json
from pathlib import Path
from datetime import datetime


def read(file):
    with Path(file).open(encoding="utf-8-sig") as fp:
        return list(csv.DictReader(fp))


def span(rows):
    return (datetime.fromisoformat(rows[-1]["utc"]) - datetime.fromisoformat(rows[0]["utc"])).total_seconds()


def metrics(rows, cpu, size, unit, ticks):
    seconds = span(rows)
    delta = (float(rows[-1][cpu])-float(rows[0][cpu])) / ticks
    values = [float(x[size])/unit for x in rows]
    return dict(samples=len(rows), seconds=round(seconds, 2), cpu_seconds=delta,
                percent_one_core=round(100*delta/seconds, 5), min_mib=round(min(values), 3),
                max_mib=round(max(values), 3))


def windows(rows):
    return metrics(rows, "CPU", "WorkingSet64", 1024**2, 1)


def session_peaks(file):
    rows = read(file)
    if not rows:
        return {}
    first = int(rows[0]["utc_ms"])
    groups = []
    for r in rows:
        t = int(r["utc_ms"])-first
        level = float(r["peak"])
        if level <= 0.00001:
            continue
        if not groups or t - groups[-1]["last_ms"] > 500:
            groups.append({"first_ms": t, "last_ms": t, "peak": level})
        groups[-1].update(last_ms=t, peak=max(groups[-1]["peak"],level))
    return dict(samples=len(rows), signal_groups=groups)


def report():
    measurements = {}
    lab = Path("lab")
    if (lab/"windows.csv").exists():
        data = read(lab/"windows.csv")
        for name, pid in zip(["continue","pause"],(lab/"pids").read_text().strip().split(",")):
            rows=[r for r in data if r["Id"]==pid]
            # Drop startup, audio-device teardown and restart.
            rows=[r for r in rows if 25 <= (datetime.fromisoformat(r["utc"])-datetime.fromisoformat(rows[0]["utc"])).total_seconds() <= 1180]
            measurements["windows_wait_"+name]=windows(rows)
    for case in ["quick","pause"]:
        if (lab/case/"process.csv").exists():
            measurements["windows_"+case]=windows(read(lab/case/"process.csv"))
            measurements["windows_"+case+"_meter"]=session_peaks(lab/case/"meter.csv")
    if (lab/"long-meter.csv").exists():
        measurements["windows_long_meter"]=session_peaks(lab/"long-meter.csv")
    if (lab/"android-full.csv").exists():
        data=read(lab/"android-full.csv")
        rows=[row for row in data if row["foreground"]=="True" and row["state"]=="mWakefulness=Asleep"]
        # The emulator returned 100 from getconf CLK_TCK. Exclude the warmup sample.
        assert len(set(r["proc"] for r in rows))==1
        measurements["android_sleep"]=dict(
            **metrics(rows[1:],"ticks","pss_kib",1024,int(rows[0].get("hz",100))),
            fg_asleep=len(rows),samples_total=len(data))
    if (lab/"android-final.csv").exists():
        rows=read(lab/"android-final.csv")
        assert len(set(r["proc"] for r in rows))==1
        measurements["android_slint_wait"]=metrics(rows,"ticks","pss_kib",1024,int(rows[0].get("hz",100)))
    if (lab/"finalquick/process.csv").exists():
        measurements["windows_slint_final"]=windows(read(lab/"finalquick/process.csv"))
        measurements["windows_slint_meter_final"]=session_peaks(lab/"finalquick/meter.csv")
    return measurements


if __name__ == "__main__":
    print(json.dumps(report(), indent=2))
