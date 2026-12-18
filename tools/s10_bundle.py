"""Explicit, local-only test bundle. Never collect asset caches or diagnostic directories."""
import hashlib, zipfile
from pathlib import Path
root=Path(__file__).resolve().parents[1]
out=root/'out'
files=['LICENSE','out/igmp-s10.exe','out/igmp-s10-debug.apk','out/S10-preview.wav',
       'docs/S10使用与验证.md','results/S10验证.md','docs/可复用开发手册.md',
       'tools/s10_pack.py']
bundle=out/'IGMP-S10-local.zip'
with zipfile.ZipFile(out/'igmp-s10-debug.apk') as apk:
    assert not apk.testzip()
    assert not any(n.lower().endswith(('.aac','.pcm','.mp4','.m4a','.ogg','.wav','.jks','.pem'))for n in apk.namelist())
    for abi in ['arm64-v8a','x86_64']:
        for lib in ['igmp_core','igmp_android']:
            assert apk.getinfo(f'lib/{abi}/lib{lib}.so').file_size>0
with zipfile.ZipFile(bundle,'w',compression=zipfile.ZIP_DEFLATED,compresslevel=3) as z:
    sums=[]
    for name in files:
        target=name.removeprefix('out/')
        z.write(root/name,target)
        sums.append(hashlib.sha256((root/name).read_bytes()).hexdigest()+'  '+target)
    z.writestr('offline.cmd','@echo off\r\nstart "" "%~dp0igmp-s10.exe" --offline\r\n')
    z.writestr('SHA256SUMS.txt','\n'.join(sums)+'\n')
with zipfile.ZipFile(bundle)as z:
    assert not z.testzip()
    for row in z.read('SHA256SUMS.txt').decode().splitlines():
        sha,name=row.split('  ',1)
        assert hashlib.sha256(z.read(name)).hexdigest()==sha
    print(z.namelist())
print(bundle.stat().st_size)
