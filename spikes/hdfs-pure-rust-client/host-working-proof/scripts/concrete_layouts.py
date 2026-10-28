from pathlib import Path
import re,json,hashlib
P=Path(__file__).parent;r=[]
for fn in ['concrete-shipping.ll','concrete-unshared.ll']:
 s=(P/fn).read_text();meta={int(m.group(1)):m.group(2)for l in s.splitlines()if(m:=re.match(r'!(\d+) = (.*)',l))}
 def scope(i):
  line=meta.get(i,'');n=re.search(r'name: "([^"]+)"',line);q=re.search(r'scope: !(\d+)',line)
  return (scope(int(q.group(1)))+'::'if q else'')+(n.group(1)if n else'')
 hits=[]
 for i,line in meta.items():
  if 'DICompositeType'in line:
   n=scope(i);size=re.search(r'size: (\d+)',line);al=re.search(r'align: (\d+)',line)
   if (n.endswith(('::Permit','::OperationInner','::RootInner','::PaidReply'))or'AccountArc<'in n or (n.startswith('krb5::client::host::') and'::run::{async_block_env#0}'in n)or 'FundedService<'in n):
    hits.append({'id':i,'name':n,'bytes':int(size.group(1))//8 if size else 0,'align':int(al.group(1))//8 if al else None,'debugRecord':line})
 r.append({'path':str(P/fn),'sha256':hashlib.sha256((P/fn).read_bytes()).hexdigest(),'layouts':hits})
(P/'concrete-layouts.json').write_text(json.dumps(r,indent=2)+'\n')
for x in r:
 print(x['path'])
 for v in x['layouts']:
  if (v['name'].startswith('krb5::client::host::')and'::run::{async_block_env#0}'in v['name'])or v['name'].endswith(('::Permit','::OperationInner','::RootInner','::PaidReply')):print(v['bytes'],v['align'],v['name'])
