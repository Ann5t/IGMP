"""Compare Rust rule outputs with audio-only matches. No audio is added to the repository."""
from pathlib import Path
import json,subprocess,sys,collections
root=Path(__file__).resolve().parents[1]
if len(sys.argv) != 3:
    raise SystemExit("Pass a local observations directory and its matching board histories.")
d=Path(sys.argv[1])
source=Path(sys.argv[2])
if source.resolve() == (root/'crates/core/src/remix/routes.txt').resolve():
    raise SystemExit("Synthetic demo routes cannot validate recorded matches.")
routes=source.read_text(encoding='ascii').splitlines()
(root/'out').mkdir(exist_ok=True)
labels=[]; allrows=[]
for i,route in enumerate(routes,1):
    seq=[(int(t)/10,k)for t,k in (x.split(':') for x in route.split())]
    audio={t:k for t,q,k,*_ in json.loads((d/f'audio{i}.json').read_text()) if q>=.70}
    stage=11;home='';visit=''
    for (t,k),(until,_) in zip(seq,seq[1:]):
        if '-' in k: stage=int(k.replace('-',''))
        elif k.startswith('@'):visit=k[1:]
        else:home=k
        if (stage>14 and stage%10==4) or visit or not home:continue
        # First eight stable seconds per state. Ignore fades and keep missing roles unknown.
        votes=[collections.Counter() for _ in range(3)]
        for u in range(int(t+3.999),min(int(until),int(t+11.999))):
            for j,c in enumerate(audio.get(u,'???')):
                if c!='?':votes[j][c]+=1
        ref=''.join(v.most_common(1)[0][0] if v and max(v.values())>=2 and max(v.values())>=.75*v.total() else '?' for v in votes)
        allrows.append((i,t,stage,home,ref))
def predict(previous,alt=False):
    p=root/'target/release/examples/remix_check'
    if sys.platform=='win32':p=p.with_suffix('.exe')
    queries=''.join(f'{b} {s//10} {prev}\n' for (_,_,s,b,_),prev in zip(allrows,previous))
    return [line.split()[int(alt)] for line in subprocess.check_output([p,'rules'],input=queries,text=True).splitlines()]
prev=['---']*len(allrows)
for _ in range(50):
    guesses=predict(prev)
    updated=['---']+[g if a[0]==b[0] else '---' for g,a,b in zip(guesses,allrows,allrows[1:])]
    if prev==updated:break
    prev=updated
else:raise ValueError('replay did not stabilize')
print('same-source board replay without round variation; excludes scouting and carousel')
pairs=[(r[-1],g)for r,g in zip(allrows,guesses)if r[-1]!='???']
for j in range(3):
    pool=[(x,y)for x,y in pairs if x[j]!='?']
    print(['lead','chords','drums'][j],sum(x[j]==y[j]for x,y in pool),'/',len(pool))
full=[(x,y)for x,y in pairs if '?' not in x]
print('complete',sum(x==y for x,y in full),'/',len(full))
lines=[f'{i} {t} {s} {b} {ref} {g}'for (i,t,s,b,ref),g in zip(allrows,guesses) if any(x!='?' and x!=y for x,y in zip(ref,g))]
print('failures',len(lines))
(root/'out/s10-errors.txt').write_text('\n'.join(lines)+'\n')


other=predict(prev,True)
collisions=[]
for (i,t,s,b,ref),normal,alt in zip(allrows,guesses,other):
    if s<=21 or ref=='???' or normal[1]==alt[1] or ref[1]=='?':continue
    if not any(tok==f"{round(t*10)}:{s//10}-{s%10}" for tok in routes[i-1].split()):continue
    collisions.append((i,t,b,normal,alt,ref))
print("round alternatives",len(collisions),"alternate observed",sum(r[1]==a[1] for _,_,_,n,a,r in collisions))
for i in range(1,len(routes)+1):
    print(i,collections.Counter("base" if r[1]==n[1]else "alt" if r[1]==a[1]else "other" for j,_,_,n,a,r in collisions if j==i))
