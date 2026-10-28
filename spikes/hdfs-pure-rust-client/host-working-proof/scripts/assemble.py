"""Materialize exact frozen inputs, then optionally redirect manifest paths. No codegen/runtime."""
from pathlib import Path
import argparse,json,subprocess,hashlib,gzip,os
P=Path(__file__).resolve().parents[1]
sha=lambda b:hashlib.sha256(b).hexdigest()
p=argparse.ArgumentParser();p.add_argument('--repo',required=True);p.add_argument('--output',required=True);p.add_argument('--portable',action='store_true');a=p.parse_args();repo=Path(a.repo).resolve();out=Path(a.output).resolve();assert not out.exists(),'Output must be new';out.mkdir(parents=True)
rows=json.loads((P/'source-bindings.json').read_text());patches=[]
for r in rows:
 rel=Path(r['path']);assert not rel.is_absolute()and'..'not in rel.parts;q=out/rel;q.parent.mkdir(parents=True,exist_ok=True)
 if r['kind']in ['git','gitPatch']:
  data=subprocess.check_output(['git','show',r['revision']+':'+r['repositoryPath']],cwd=repo)
  if r['kind']=='gitPatch':assert sha(data)==r['baseSha256'];patches.append(r)
 elif r['kind']=='storedGzip':data=gzip.decompress((P/r['storedPath']).read_bytes())
 else:data=(P/r['storedPath']).read_bytes()
 q.write_bytes(data);q.chmod(r['mode'])
for r in patches:
 patch=P/r['storedPath'];assert sha(patch.read_bytes())==r['patchSha256'];subprocess.run(['git','apply','--whitespace=nowarn',str(patch)],cwd=out,check=True)
for r in rows:
 q=out/r['path'];b=q.read_bytes();assert sha(b)==r['sha256']and len(b)==r['bytes']and q.stat().st_mode&0o777==r['mode'],r['path']
rewrites=[]
if a.portable:
 # Only paths in manifests change. Source Rust bytes remain frozen exactly.
 for q in out.rglob('Cargo.toml'):
  old=q.read_text();new=old.replace('/private/tmp/prisena-hdfs-owner-final-v3-refresh-20261029',str(out)).replace('/Users/xunixhuang/.codex/worktrees/hdfs-pure-rust-client/prisena',str(repo))
  if new!=old:q.write_text(new);rewrites.append({'path':str(q.relative_to(out)),'beforeSha256':sha(old.encode()),'afterSha256':sha(new.encode())})
(out/'materialization.json').write_text(json.dumps({'sourceFilesVerified':len(rows),'portableManifestPathRewrites':rewrites,'providerTestsOrRuntimeExecuted':False},indent=2)+'\n');print(json.dumps({'exactSources':len(rows),'portableManifestRewrites':len(rewrites),'output':str(out)},indent=2))
