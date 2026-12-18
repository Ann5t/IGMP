"""Recompute normalized residual rain energy from local verified Java assets."""
import hashlib
import sys
from pathlib import Path

import numpy as np
import soundfile as sf


def release(objects):
    rows = (Path(__file__).parents[1] / "crates/core/src/pools.tsv").read_text().splitlines()
    assets = {h for g, k, h, *_ in map(str.split, rows) if g == "0" and k == "12"}
    if not assets:
        raise ValueError("empty rain event")
    energy = np.zeros(11)
    lengths = []
    for h in sorted(assets):
        path = objects / h[:2] / h
        if hashlib.sha1(path.read_bytes()).hexdigest() != h:
            raise ValueError("invalid object " + h)
        data, rate = sf.read(str(path), always_2d=True)
        mono = data.mean(axis=1)
        lengths.append(len(mono)/rate)
        if lengths[-1] > 2.2:
            raise ValueError("extend the curve to cover longer samples")
        energy += np.histogram(np.arange(len(mono))/rate, np.arange(12)*0.2,
                               weights=mono**2/rate)[0]
    curve = np.sqrt(np.cumsum(energy[::-1])[::-1] / energy.sum())
    print(len(assets), min(lengths), max(lengths))
    print(np.append(curve, 0).round(4))


if __name__ == "__main__":
    release(Path(sys.argv[1]))
