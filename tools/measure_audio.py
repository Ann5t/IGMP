"""Offline scalar audio statistics. Reads only local, indexed 26.4 objects."""
import hashlib
import sys
from pathlib import Path
import numpy as np
import soundfile as sf

root = Path(sys.argv[1])
src = Path(__file__).resolve().parents[1]/"crates/core/src"
entries = (line.split() for line in (src/"pools.tsv").read_text().splitlines())
ids = {h for group, scene, h, *_ in entries if group == "0"}
rows = []
for h in sorted(ids):
    path = root/h[:2]/h
    if hashlib.sha1(path.read_bytes()).hexdigest() != h:
        raise ValueError(h)
    peak = 0
    energy = 0
    samples = 0
    with sf.SoundFile(str(path)) as f:
        for block in f.blocks(65536, dtype="float32"):
            peak = max(peak, np.max(np.abs(block)))
            energy += np.sum(block*block, dtype="float64")
            samples += block.size
    rows.append(f"{h} {(energy/samples)**0.5:.7f} {peak:.7f}")
(src/"levels.tsv").write_text("\n".join(rows)+"\n", encoding="ascii",newline="\n")
