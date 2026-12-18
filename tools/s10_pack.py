"""Prepare locally authorized synchronized tracks without bundling any recordings."""
import argparse, json, re, shutil, subprocess, tempfile, wave, hashlib
from pathlib import Path

ROLES = ('HJKMPTU','ABCDEFHKPT','ABCDEFHIKPST')
def pack(src,dest,ffmpeg=None):
    if dest.exists():
        raise FileExistsError(f'Choose an unused destination. Existing pack preserved: {dest}')
    dest.parent.mkdir(parents=True,exist_ok=True)
    sizes={}
    hashes={}
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        work=Path(tmp)/'pack'
        work.mkdir()
        for p in sorted(src.iterdir()):
            if not p.is_file() or p.suffix.lower() not in {'.flac','.wav','.ogg','.m4a','.aac','.mp3','.pcm'}:continue
            m=re.fullmatch(r'(early|late)-([A-Z])-([012])',p.stem)
            if not m or m[2] not in ROLES[int(m[3])]:
                raise ValueError(f'Unrecognized voice {p.name}')
            dst=work/(p.stem+'.pcm')
            if dst.exists():raise ValueError(f'Duplicate voice {p.stem}')
            if p.suffix.lower()=='.pcm':shutil.copyfile(p,dst)
            else:
                subprocess.run([ffmpeg or 'ffmpeg','-v','error','-nostdin','-i',str(p),'-vn','-ar','24000','-ac','1','-f','s16le',str(dst)],check=True)
            size=dst.stat().st_size
            if size<48000 or size%2 or sizes.setdefault(m[1],size)!=size:
                raise ValueError(f'{p.name} must be at least one second and all voices per phase must have identical sample counts')
            with dst.open('rb') as f:hashes[dst.name]=hashlib.file_digest(f,'sha256').hexdigest()
        if not hashes:raise ValueError('No stems found')
        (work/'manifest.json').write_text(json.dumps(dict(rate=24000,channels=1,sha256=hashes),indent=2),encoding='utf8')
        work.rename(dest)
    return len(hashes)
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('source',type=Path)
    p.add_argument('dest',type=Path)
    p.add_argument('--ffmpeg')
    a=p.parse_args()
    print(f'{pack(a.source,a.dest,a.ffmpeg)} voices in {a.dest}')
