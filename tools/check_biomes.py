"""Check music references in a local misode/mcmeta biome summary cache."""
import json
import sys
from pathlib import Path

cache = Path(sys.argv[1])
versions = json.loads(Path(__file__).with_name("indexes.json").read_bytes())
biomes = ("plains forest lush_caves meadow cherry_grove swamp jungle desert "
          "badlands grove snowy_slopes").split()
# Sheep, pig, chicken, cow, rabbit and total creature weight.
expected = {
    "plains": (12,10,10,8,0,46), "forest": (12,10,10,8,0,45),
    "meadow": (2,0,0,0,2,5), "cherry_grove": (2,1,0,0,2,5),
    "swamp": (12,10,10,8,0,50), "jungle": (12,10,20,8,0,91),
    "snowy_slopes": (0,0,0,0,4,9), "lush_caves": (0,0,0,0,0,0),
}
for version in versions:
    if version == "1.20":
        expected.update(grove=(12,10,10,8,4,60), badlands=(0,0,0,0,0,0), desert=(0,0,0,0,4,4))
    elif version == "1.20.5":
        expected.update(grove=(0,0,0,0,8,13), badlands=(0,0,0,0,0,6))
    elif version == "1.21.5":
        expected.update(badlands=(12,10,10,8,0,46), desert=(0,0,0,0,12,13))
    data = json.loads((cache / ("b" + version)).read_bytes())
    for name in biomes:
        biome = data[name]
        spawns = biome.get("spawners")
        if spawns is None:
            attr = biome["attributes"]["minecraft:gameplay/natural_mob_spawns"]
            spawns = attr.get("argument", attr)["spawns_by_category"]
        rows = spawns.get("creature", [])
        actual = tuple(sum(row["weight"] for row in rows if row["type"] == "minecraft:"+mob)
                       for mob in ("sheep","pig","chicken","cow","rabbit"))
        actual += (sum(row["weight"] for row in rows),)
        if actual != expected[name]:
            raise ValueError((version, name, actual, expected[name]))
        if name == "lush_caves" and not any(row["type"] == "minecraft:bat"
                                            for row in spawns.get("ambient", [])):
            raise ValueError((version, name, "bat missing"))
        entry = biome.get("effects", {}).get("music")
        attr = biome.get("attributes", {}).get("minecraft:audio/background_music", {})
        if attr:
            entry = attr["default"]
        if name == "plains" and entry is None:
            continue
        if isinstance(entry, list):
            if len(entry) != 1:
                raise ValueError((version, name, entry))
            entry = entry[0]["data"]
        if (not entry or entry["sound"] != "minecraft:music.overworld." + name
                or entry["min_delay"] != 12000 or entry["max_delay"] != 24000
                or entry.get("replace_current_music", False)):
            raise ValueError((version, name, entry))
print(f"Checked {len(versions)} versions x {len(biomes)} biomes.")
