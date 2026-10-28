from pathlib import Path
import re,json
P=Path(__file__).parent;rows=[]
for p in [P/'provider-unshared.ll',P/'concrete-unshared.ll']:
 s=p.read_text();meta={int(m.group(1)):m.group(2)for l in s.splitlines()if(m:=re.match(r'!(\d+) = (.*)',l))}
 def scope(i):
  x=meta.get(i,'');n=re.search(r'name: "([^"]+)"',x);q=re.search(r'scope: !(\d+)',x)
  return (scope(int(q.group(1)))+'::'if q else'')+(n.group(1)if n else'')
 for m in re.finditer(r'^define ([^\n]+)\n(.*?)^}',s,re.M|re.S):
  h=m.group(1);di=re.search(r'!dbg !(\d+)',h);name=scope(int(di.group(1)))if di else''
  if name.startswith(('core::','alloc::','std::')):rows.append({'module':str(p),'symbol':re.search(r'@([^ (]+)\(',h).group(1),'name':name})
(P/'census.json').write_text(json.dumps(rows,indent=2)+'\n');print('selected',len(rows))
