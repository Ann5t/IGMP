"""Build compact event tables from cached Java metadata. No audio retrieval."""
import json
import sys, hashlib, urllib.request, re
from pathlib import Path

root = Path(sys.argv[1])
root.mkdir(parents=True, exist_ok=True)
manifest = json.loads(Path(__file__).with_name("indexes.json").read_bytes())

def read(key, url):
    if not re.fullmatch("[a-f0-9]{40}", key):
        raise ValueError(key)
    path = root / key
    if path.exists():
        data = path.read_bytes()
    else:
        with urllib.request.urlopen(url, timeout=25) as response:
            data = response.read(32 * 1024 * 1024)
    if hashlib.sha1(data).hexdigest() != key:
        raise ValueError("Metadata checksum mismatch " + key)
    parsed = json.loads(data)
    if not path.exists():
        temp = path.with_suffix(".part")
        temp.write_bytes(data)
        temp.replace(path)
    return parsed
groups = ["26.4","26.3","26.2","26.1","1.21.11","1.21.6","1.21.5","1.21.4","1.21.2","1.21","1.20.5","1.20"]
events = ["music.game","music.menu","music.overworld.forest","music.overworld.lush_caves"]
events.extend("music.overworld."+ biome for biome in (
    "meadow","cherry_grove","swamp","jungle","desert","badlands","grove","snowy_slopes"
))
events.extend(["weather.rain","weather.rain.above","block.water.ambient",
               "entity.lightning_bolt.thunder","ambient.cave"])
events.extend(["block.campfire.crackle","block.lava.ambient","block.lava.pop",
               "entity.sheep.ambient","entity.pig.ambient","entity.chicken.ambient",
               "entity.cow.ambient","entity.rabbit.ambient","entity.bat.ambient"])
events.append("entity.lightning_bolt.impact")
events.extend(["block.sand.idle","block.dry_grass.ambient"])
rows = {}
titles = {}
# Preserve saved group codes. Split versions with changed ambient gain or creature weights.
for ordinal, start in enumerate(groups):
    group = [0,1,2,3,9,4,5,10,6,7,8,11][ordinal]
    stop = groups[ordinal-1] if ordinal else None
    versions = list(manifest)
    for version in versions[versions.index(start):versions.index(stop) if stop else None]:
        url = manifest[version]
        if not url.startswith("https://piston-meta.mojang.com/v1/packages/"):
            raise ValueError(url)
        objects = read(url.split("/")[-2],url)["objects"]
        key = objects["minecraft/sounds.json"]["hash"]
        sounds = read(key, f"https://resources.download.minecraft.net/{key[:2]}/{key}")
        for scene, event in enumerate(events):
            if scene>=27 and event not in sounds:
                continue
            tracks = []
            for item in sounds[event]["sounds"]:
                if isinstance(item,str):
                    item={"name":item}
                assert item.get("pitch",1)==1 and item.get("type","file")=="file"
                entry = objects["minecraft/sounds/"+item["name"]+".ogg"]
                if scene < 12:
                    title = Path(item["name"]).name.replace("_", " ").title()
                    titles[entry["hash"]] = title
                tracks.append((entry["hash"],entry["size"],item.get("weight",1),item.get("volume",1)))
            key = (group,scene)
            if rows.setdefault(key,sorted(tracks)) != sorted(tracks):
                raise ValueError((version,event))
Path("crates/core/src/pools.tsv").write_text("".join(
    f"{g} {s} {h} {size} {w} {v}\n"
    for (g,s),tracks in rows.items() for h,size,w,v in tracks),encoding="ascii",newline="\n")

Path("crates/app/src/titles.tsv").write_text(
    "".join(f"{key} {title}\n" for key, title in sorted(titles.items())),
    encoding="utf8", newline="\n",
)
