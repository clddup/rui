from pathlib import Path
from statistics import median,quantiles
from collections import defaultdict
import csv

path = Path('target/shared')
kinds = ('native','script')
def rows(file):
    with (path/file).open() as fp:
        yield from csv.reader(fp)

def report(label, data):
    a,b=data
    delta=[y-x for x,y in zip(a,b,strict=True)]
    print(f"{label}: native {median(a):.4f}, script {median(b):.4f}, paired diff {median(delta):.4f}, range {min(delta):.4f}..{max(delta):.4f}")

runs=defaultdict(list)
for n,k,p,s,t,m,r,h in list(rows('windows-6.csv'))[1:]:
    runs[k,int(n)].append(tuple(map(float,(s,t,m,r,h))))
for label,calc in [('startup ms',lambda x:x[0][0]),
                   ('first second max MB',lambda x:max(v[2] for v in x if v[1]<1)),
                   ('last second median MB',lambda x:median(v[2] for v in x if v[1]>4)),
                   ('minimum MB',lambda x:min(v[2] for v in x)),
                   ('peak MB',lambda x:x[-1][-1])]:
    report(label,[[calc(runs[k,i]) for i in range(6)] for k in kinds])
instances=defaultdict(list)
base={}
mount_ns=defaultdict(int)
for n,k,c,ns,m,_,_ in list(rows('instances.csv'))[1:]:
    if c!='0': mount_ns[k,n]+=int(ns)
    if c=='0': base[k,n]=float(m)
    instances[k,c].append(float(m)-base[k,n])
for count in ['1','10','50','100']:
    report(f'instance {count} delta MB',[instances[k,count] for k in kinds])
if ('private','100') in instances:
    for count in ['1','10','50','100']:
        old, new = (median(instances[k,count]) for k in ['private','script'])
        print(f'{count} VM models: {old:.4f} -> {new:.4f} MB ({(new/old-1)*100:+.1f}%)')
    for k in ['private','script']:
        print(k,'100 model setup ms',median(v for (kind,t),v in mount_ns.items() if kind==k)/1e6)
model=list(rows('model.csv'))
report('update only us',[[float(r[j])/1000 for r in model] for j in (1,2)])
series=defaultdict(list)
for i,k,event,ns in rows('frames.csv'):
    for tag in [event, 'all']:
        series[k,tag].append(float(ns)/1000)
for tag in ['add','gift','reset','all']:
    for k in kinds:
        v=series[k,tag]
        print(f'{tag} {k} n={len(v)} p50={median(v):.2f}us p95={quantiles(v,n=100)[94]:.2f}us')
report('click round median us',[[median(series[k,'all'][i:i+75]) for i in range(0,len(series[k,'all']),75)] for k in kinds])
