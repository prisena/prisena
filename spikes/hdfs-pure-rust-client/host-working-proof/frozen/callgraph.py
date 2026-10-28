from pathlib import Path
import json,subprocess,re,collections,sys
sys.setrecursionlimit(30000)
P=Path(__file__).parent;rows=json.loads((P/'all-functions-census.json').read_text());names=sorted({r['symbol']for r in rows}|{x for r in rows for x in r['directCalls']if not x.startswith('llvm.')});dem=subprocess.run(['c++filt','--no-strip-underscore'],input='\n'.join(names)+'\n',capture_output=True,text=True,check=True).stdout.splitlines();assert len(dem)==len(names)
mp={k:re.sub(r'^<(alloc::[^<>]+)>',r'\1',v)for k,v in zip(names,dem)}
defs=collections.defaultdict(list)
for r in rows:defs[mp[r['symbol']]].append(r)
g={name:{mp[cs]for r in rs for cs in r['directCalls']if not cs.startswith('llvm.')and mp[cs]in defs}for name,rs in defs.items()}
idx={};low={};stack=[];live=set();n=0;sccs=[]
def visit(v):
 global n
 idx[v]=low[v]=n;n+=1;stack.append(v);live.add(v)
 for w in g[v]:
  if w not in idx:visit(w);low[v]=min(low[v],low[w])
  elif w in live:low[v]=min(low[v],idx[w])
 if low[v]==idx[v]:
  group=[]
  while True:
   w=stack.pop();live.remove(w);group.append(w)
   if w==v:break
  if len(group)>1 or v in g[v]:sccs.append(sorted(group))
for v in g:
 if v not in idx:visit(v)
(P/'all-demangled-symbols.json').write_text(json.dumps(mp,indent=2)+'\n');(P/'recursion-components.json').write_text(json.dumps(sccs,indent=2)+'\n')
print('SCCcount',len(sccs))
for group in sccs:
 print('GROUP',len(group));print('\n'.join(group))
