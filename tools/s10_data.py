"""Generate the built-in synthetic scenarios without recordings or private inputs."""
import argparse
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "crates/core/src/remix"

# Each row is a musical progression, not a player or a match history.
# The entries describe the opener, stage 2, stage 3, pivot, late game and finale.
PROGRESSIONS = (
    ("B1", "B2T1", "B4T1", "B4T2", "B4T3S1", "B6T2S1"),
    ("C1", "C3", "C3E2", "C5E2", "C5E2M1", "C5E2M1I1"),
    ("A1", "A2K1", "A4K1", "A4K3", "A4K3I1", "A6K3"),
    ("H1", "H3", "H3J2", "H5J2", "H5J2S1", "H5J3S1"),
    ("F1", "F2P1", "F3P2", "F4P3", "F4P3S1", "F5P3S1"),
    ("T1", "T2B1", "T4B1", "T4B2I1", "T6B1I1", "T6B2I1"),
    ("D1", "D3J1", "D3U1", "D4U2", "D5U2I1", "D5U3I1"),
    ("K1", "K3", "K3E2", "K5E2", "K5E2U1", "K7E1U1"),
    ("P1", "P3", "P3B2", "P5B2", "P5B2M1", "P7B1M1"),
)


def route(index, boards):
    """Emit decisecond anchors and edits. Stage 1 is shorter than later stages."""
    edits = dict(zip((12, 21, 32, 42, 51, 61), boards, strict=True))
    events = []
    start = 0
    for stage, rounds in enumerate((4, 7, 7, 7, 7, 2 + index % 6), start=1):
        for step in range(1, rounds + 1):
            key = stage * 10 + step
            events.append((start, f"{stage}-{step}"))
            if key in edits:
                events.append((start + 40 + index * 3, edits[key]))
            if key == 25 + index % 3:
                # Include both brief glances and visits that cross the one-second filter.
                away = PROGRESSIONS[(index + 2) % len(PROGRESSIONS)][1]
                events.extend(((start + 150, "@" + away), (start + 155 + 15 * (index % 3), "@")))
            base = 25 if stage == 1 else 34 if step == 4 else 52 + stage * 2
            start += 10 * (base + (17 * index + 7 * key) % 13)
    events.append((start, "!"))
    return " ".join(f"{time}:{code}" for time, code in events)


def scenarios():
    routes, shops = [], []
    for index, boards in enumerate(PROGRESSIONS):
        routes.append(route(index, boards))
        # Each shop sequence covers 4-1, 4-2, 4-3, 4-5 and 4-6, skipping the draft.
        current, pivot = boards[2:4]
        interim = current + ("S1" if "S" not in pivot else "I1")
        shops.append(f"6,11,19,72,78 {current} {current} {interim} {pivot} {pivot}")
        shops.append(f"4,7,12,15,20,24,84,87 {current} {interim} {pivot} {pivot} {pivot}")
    return {"routes.txt": "\n".join(routes) + "\n", "shops.txt": "\n".join(shops) + "\n"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="compare without writing")
    args = parser.parse_args()
    for name, content in scenarios().items():
        path = OUTPUT / name
        if args.check:
            if path.read_text(encoding="ascii") != content:
                raise SystemExit(f"Unexpected {name}. Check the scenario generator before committing.")
        else:
            path.write_text(content, encoding="ascii", newline="\n")
        print(name, len(content.splitlines()))


if __name__ == "__main__":
    main()
