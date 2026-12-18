"""Generate anonymous board histories from the research directory, no music predictions."""
from pathlib import Path
import json, sys, re
from statistics import median
root = Path(__file__).resolve().parents[1]
lab = Path(sys.argv[1]) if len(sys.argv)>1 else root.parent/'IGMP-S10-lab'
d=lab/'private/r12'
read=lambda name: json.loads((d/name).read_text(encoding='utf8'))
st=read('stagefix.json')
ledger=read('ledger.json')
ends=[0,2139,1839,1790,1888,2226,2194,1872,2117,2348]
bank=[]
for i in range(1,10):
    end=ends[i]
    events=[(round(t*10),k) for k,t in st[str(i)].items() if t<end]
    board=''
    for row in ledger:
        if row['game']!=i or row['kind'] not in ['面板候选','短暂上下场']:continue
        t=row['time']
        if t>=end or row['stage'].endswith('-4') and t>200:continue
        if (i==3 and 399<t<415 or i==7 and 543<t<547 or i==8 and 2086<t<2088):continue
        new=row['detail'].split(' → ')[1].split('，')[0]
        if not re.fullmatch('([A-Z][1-9])+',new) or board==new:continue
        board=new
        events.append((round(t*10),new))
    for j,t,dur,other in [(3,4098,19,'B2E2K1'),(7,5432,33,'B3E1T1'),(8,20869,7,'B1C5D1U2')]:
        if i==j:events.extend([(t,'@'+other),(t+dur,'@')])
    events.append((end*10,'!'))
    bank.append(' '.join(f'{t}:{code}'for t,code in sorted(events)))
out=root/'crates/core/src/remix'
out.mkdir(exist_ok=True)
(out/'routes.txt').write_text('\n'.join(bank)+'\n',encoding='ascii')
print('routes',len(bank),'median seconds',median(ends[1:]))
for i,line in enumerate(bank):print(i+1,' '.join(k.split(':')[1]for k in line.split() if '-'not in k))

# Only shop changes observed on-screen are retained from the earlier calibration.
rows=json.loads((lab/'r11/player_check.json').read_text())['new']
codes=dict(zip('8bit punk country disco emo edm heartsteel illbeats jazz kda maestro pentakill mixmaster truedamage hyperpop'.split(),'ABCDEFHIJKMPSTU'))
episodes=[]
for row in rows:
    refresh=[str(int(t-row['first'])) for t in row['refresh']]
    origins=[''.join(sorted(codes[k]+str(n) for k,n in a.items())) or '-' for a in row['active']]
    episodes.append(','.join(refresh or ['-'])+' '+' '.join(origins))
(out/'shops.txt').write_text('\n'.join(episodes)+'\n',encoding='ascii')
