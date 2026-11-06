#!/usr/bin/env python3
"""Root-only pristine source lint baseline; NOT a behavioral mutation gate."""
import argparse,collections,hashlib,json,os,shutil,subprocess,tarfile,tempfile
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
ARCHIVE_SHA='6970f50e31d6fc17d3fa27329444bfa74e196cf62e95052a3f6fee181dba6425'
def sha(path):return hashlib.sha256(path.read_bytes()).hexdigest()
def main():
 parser=argparse.ArgumentParser();parser.add_argument('--bytes-source',required=True);parser.add_argument('--work-root',required=True);parser.add_argument('--target-dir',required=True);args=parser.parse_args()
 work=Path(args.work_root);work.mkdir(parents=True,exist_ok=True);area=Path(tempfile.mkdtemp(prefix='pristine-http-lints-',dir=work));dest=area/'http'
 shutil.copytree(ROOT,dest,ignore=shutil.ignore_patterns('target','__pycache__'))
 shutil.copytree(args.bytes_source,area/'bytes',ignore=shutil.ignore_patterns('target','__pycache__'))
 archive=dest/'upstream/http-1.4.2.crate';assert sha(archive)==ARCHIVE_SHA
 original=[]
 with tarfile.open(archive) as tar:
  for entry in tar.getmembers():
   assert entry.isfile();rel='/'.join(entry.name.split('/')[1:]);assert rel and '..' not in Path(rel).parts
   path=dest/rel;path.parent.mkdir(parents=True,exist_ok=True);data=tar.extractfile(entry).read();path.write_bytes(data);path.chmod(entry.mode)
   original.append({'path':rel,'sha256':sha(path),'mode':oct(entry.mode)})
 assert len(original)==35
 manifest=dest/'checks/source-tests/Cargo.toml';assert manifest.is_file() and manifest.with_name('Cargo.lock').is_file(),'Root normalizes independent lock first'
 target=Path(args.target_dir)/hashlib.sha256(str(area).encode()).hexdigest()[:16];assert not target.exists(),'fresh primary target required'
 env=dict(os.environ,CARGO_BUILD_JOBS='2',CARGO_INCREMENTAL='0',CARGO_TARGET_DIR=str(target),CLIPPY_CONF_DIR=str(manifest.parent))
 command=['cargo','+1.98.1','clippy','--manifest-path',str(manifest),'--lib','--offline','--locked','--message-format=json','--','-D','warnings']
 result=subprocess.run(command,env=env,text=True,stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=False)
 (area/'clippy.jsonl').write_text(result.stdout);(area/'clippy-stderr.log').write_text(result.stderr)
 diagnostics=[]
 for line in result.stdout.splitlines():
  try:item=json.loads(line)
  except json.JSONDecodeError:continue
  if item.get('reason')=='compiler-message' and item['message']['level']=='error':diagnostics.append(item['message'])
 actual=collections.Counter((item.get('code') or {}).get('code') for item in diagnostics)
 expected=collections.Counter({'clippy::manual_non_exhaustive':3,'clippy::needless_maybe_sized':1})
 report={'meaning':'Pristine lint baseline only; no behavioral RED, old compiler or source qualification claim.','sourceArchiveSha256':ARCHIVE_SHA,'exact35OriginalFiles':original,'manifest':str(manifest),'manifestSha256':sha(manifest),'command':command,'exitCode':result.returncode,'diagnostics':diagnostics,'actualLintCounts':dict(actual),'expectedLintCounts':dict(expected)}
 output=area/'pristine-lint-baseline.json';output.write_text(json.dumps(report,indent=2)+'\n')
 print(result.stderr,end='',flush=True)
 assert result.returncode!=0 and actual==expected,f'unexpected pristine baseline; inspect {output}'
 for entry in original:assert sha(dest/entry['path'])==entry['sha256'],'source changed during baseline'
 print(json.dumps({'pristineBaseline':'exact four original API lints reproduced','report':str(output)}),flush=True)
if __name__=='__main__':main()
