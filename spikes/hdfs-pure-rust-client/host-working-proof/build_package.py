from pathlib import Path
import json,subprocess,hashlib,gzip,shutil,collections
P=Path(__file__).parent;S=Path('/private/tmp/prisena-hdfs-owner-final-v3-refresh-20261029');R=Path('/Users/xunixhuang/.codex/worktrees/hdfs-pure-rust-client/prisena');REV='e55cfaa8fe05fe2dae87b7b578e75a133314431a'
sha=lambda b:hashlib.sha256(b).hexdigest()
def blob(path):
 r=subprocess.run(['git','show',REV+':'+path],cwd=R,capture_output=True);return r.stdout if r.returncode==0 else None
for n in ['frozen','stored','review','scripts','support']: (P/n).mkdir(exist_ok=True)
idx=json.loads((S/'SOURCE_INDEX.json').read_text());sources=json.loads((S/'FINAL_SOURCE_INDEX.json').read_text());sourcepaths={r['path']for r in sources};records=[]
for row in sources:
 name=row['path'];candidates=[]
 if name.startswith('provider/'):tail=name[len('provider/'):];candidates=['third_party/krb5/'+tail,'third_party/krb5/history/v5/'+tail]
 elif name.startswith('checks/core/'):candidates=['crates/prisena-core/'+name[len('checks/core/'):]]
 elif name.startswith('crates/'):candidates=[name]
 elif name.startswith('nn/'):candidates=['crates/prisena-hdfs-nn/'+name[len('nn/'):]]
 match=None
 for candidate in candidates:
  b=blob(candidate)
  if b is not None and sha(b)==row['sha256']and len(b)==row['bytes']:match=candidate;break
 if match:records.append(dict(row,kind='git',revision=REV,repositoryPath=match))
 else:
  q=P/'stored'/name;q.parent.mkdir(parents=True,exist_ok=True);shutil.copy2(S/name,q);records.append(dict(row,kind='stored',storedPath='stored/'+name))
(P/'source-bindings.json').write_text(json.dumps(records,indent=2)+'\n')
# Preserve original receipt/index bytes; lossless compression, never a substitute summary.
artifacts=[]
for row in idx:
 name=row['path']
 if name in sourcepaths:continue
 if name.endswith(('.ll','.bc')):artifacts.append(dict(row,kind='regeneratedCompilerArtifact'));continue
 src=S/name
 if row['bytes']>200000 and name.endswith('.json'):
  rel='frozen/'+name+'.gz';q=P/rel;q.write_bytes(gzip.compress(src.read_bytes(),compresslevel=9,mtime=0));kind='gzipExactBytes'
 else:
  rel='frozen/'+name;q=P/rel;shutil.copy2(src,q);kind='exactBytes'
 artifacts.append(dict(row,kind=kind,storedPath=rel))
shutil.copy2(S/'SOURCE_INDEX.json',P/'frozen/SOURCE_INDEX.json');(P/'artifact-bindings.json').write_text(json.dumps(artifacts,indent=2)+'\n')
# Readable complete numeric objects; these are an index into archived actual evidence.
rows=json.loads((S/'all-functions-census.json').read_text())+json.loads((S/'sysroot-std-census.json').read_text());dem=json.loads((S/'all-demangled-symbols.json').read_text());extra=[r['symbol']for r in rows if r['symbol']not in dem]
if extra:
 vals=subprocess.run(['c++filt','--no-strip-underscore'],input='\n'.join(extra)+'\n',capture_output=True,text=True,check=True).stdout.splitlines();dem.update(zip(extra,vals))
with (P/'review/functions.tsv').open('w')as f,(P/'review/fixed-objects.tsv').open('w')as o:
 f.write('id\tmodule\tchargeBytes\tssaValues\tssaChargeBytes\tmaxSSABytes\treturnChargeBytes\tname\n');o.write('functionId\tkind\tnameOrParameter\tbytes\talign\tcharge\n')
 for i,r in enumerate(rows):
  f.write('\t'.join(map(str,[i,Path(r['module']).name,r['charge'],r['SSAValues'],r['SSACharge'],r['maxSSABytes'],r['returnCharge'],dem[r['symbol']]]))+'\n')
  for kind,key in [('alloca','allocas'),('argument','arguments'),('sretByvalTarget','pointees')]:
   for v in r[key]:o.write('\t'.join(map(str,[i,kind,v.get('name',v.get('parameter','')),v['bytes'],v.get('align',''),v['charge']]))+'\n')
for n in ['all_census.py','std_extra_census.py','select_ir.py','callgraph.py','concrete_layouts.py']:
 shutil.copy2(S/n,P/'scripts'/n)
# Preserve source of the arithmetic and supporting fixed-object evidence.
supports={
 'retained-heap-original.md':Path('/private/tmp/prisena-hdfs-kerberos-owner-budget-draft-20261028/BOUND_PROPOSAL.md'),
 'der-requested-layout-upper.py':Path('/private/tmp/prisena-hdfs-kerberos-owner-budget-draft-20261028/der-requested-layout-upper.py'),
 'der-requested-layout-upper.json':Path('/private/tmp/prisena-hdfs-kerberos-owner-budget-draft-20261028/der-requested-layout-upper.json'),
 'crypto-fixed-objects.md':Path('/private/tmp/prisena-hdfs-crypto-layout-audit-20261028/followup/FIXED_OBJECTS.md'),
 'crypto-node-sums.json':Path('/private/tmp/prisena-hdfs-crypto-layout-audit-20261028/followup/node-sums.json'),
 'crypto-source-index.json':Path('/private/tmp/prisena-hdfs-crypto-layout-audit-20261028/followup/source-index.json'),
 'ledger-v2-HANDOFF.md':Path('/private/tmp/prisena-hdfs-std-future-drop-v2-20261029/HANDOFF.md'),
 'ledger-v2-FINAL_SUMMARY.json':Path('/private/tmp/prisena-hdfs-std-future-drop-v2-20261029/FINAL_SUMMARY.json'),
 'ledger-v2-census.json':Path('/private/tmp/prisena-hdfs-std-future-drop-v2-20261029/census.json'),
 'ledger-v1-FINAL_SUMMARY.json':Path('/private/tmp/prisena-hdfs-std-future-drop-final-20261028/FINAL_SUMMARY.json'),
 'ledger-v1-final-census.json':Path('/private/tmp/prisena-hdfs-std-future-drop-final-20261028/final-census.json'),
 'provider-MIR-FIXED_PROVIDER.md':Path('/private/tmp/prisena-hdfs-provider-fixed-layout-20261028/FIXED_PROVIDER.md'),
 'provider-MIR-chain-census.json':Path('/private/tmp/prisena-hdfs-provider-fixed-layout-20261028/chain-census.json'),
 'provider-MIR-function-census.json':Path('/private/tmp/prisena-hdfs-provider-fixed-layout-20261028/function-census.json'),
 'extract-shipping-bitcode.py':Path('/private/tmp/prisena-hdfs-std-collections-final-20261028/extract_sysroot.py'),
 'extract-shipping-std-bitcode.py':Path('/private/tmp/prisena-hdfs-std-collections-final-20261028/extract_std.py'),
}
for name,src in supports.items():
 b=src.read_bytes();q=P/'support'/name
 if len(b)>200000 and name.endswith('.json'):q=q.with_suffix(q.suffix+'.gz');q.write_bytes(gzip.compress(b,compresslevel=9,mtime=0))
 else:q.write_bytes(b)
summary={'gitRevision':REV,'sourceFiles':len(sources),'gitBoundSourceFiles':sum(r['kind']=='git'for r in records),'storedSourceFiles':sum(r['kind']=='stored'for r in records),'storedSourceBytes':sum(r['bytes']for r in records if r['kind']=='stored'),'frozenIndexedArtifacts':len(artifacts),'notStoredIRBitcode':sum(r['kind']=='regeneratedCompilerArtifact'for r in artifacts),'fullFunctionRows':len(rows),'fixedObjectRows':'review/fixed-objects.tsv','allFixedCharges':sum(r['charge']for r in rows),'runtimeOrCodegenExecutedByPackaging':False};(P/'package-build-summary.json').write_text(json.dumps(summary,indent=2)+'\n');print(json.dumps(summary,indent=2))
