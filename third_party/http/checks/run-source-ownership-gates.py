#!/usr/bin/env python3
"""Root-only fresh exact-source behavioral mutations. Never executes on import.
A verifier failure or unrelated compiler failure is never behavioral RED.
"""
import argparse,hashlib,json,os,shutil,subprocess,tempfile
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
KINDS=('positive','before-map-payment','early-map-refund')
TESTS={
 'positive':'native_map_values_clone_and_into_iter_retain_actual_generations_until_system_free',
 'before-map-payment':'payment_refusal_foreign_scope_and_unfunded_value_refuse_before_native_constructor',
 'early-map-refund':'native_map_values_clone_and_into_iter_retain_actual_generations_until_system_free',
}
def sha(path):return hashlib.sha256(path.read_bytes()).hexdigest()
def mutate(root,kind):
 file=root/'src/header/map.rs';value=file.read_text();before=sha(file)
 if kind=='before-map-payment':
  start=value.index('    fn allocate_native(');end=value.index('    /// Create an empty',start)
  method=value[start:end]
  payment='        let funding =\n            MapFunding::reserve(scope, Self::native_layouts(raw_cap, entry_cap, extra_cap)?)?;\n        Self::allocate_native_funded(raw_cap, entry_cap, extra_cap, funding)'
  deferred='        Self::allocate_native_funded(raw_cap, entry_cap, extra_cap, || {\n            MapFunding::reserve(scope, Self::native_layouts(raw_cap, entry_cap, extra_cap)?)\n        })'
  assert method.count(payment)==1
  method=method.replace(payment,deferred,1)
  signature='        mut funding: crate::native_funding::MapFunding,'
  assert method.count(signature)==1
  method=method.replace(signature,'        funding: impl FnOnce() -> Result<crate::native_funding::MapFunding, crate::native_funding::Error>,',1)
  assert method.count('        match allocation {')==1
  # Actual exact_vec arrays exist before the SAME original payer is called.
  method=method.replace('        match allocation {','        let mut funding = match funding() {\n            Ok(funding) => funding,\n            Err(error) => { drop(allocation); return Err(error); }\n        };\n        match allocation {',1)
  value=value[:start]+method+value[end:]
  # Metadata already has its checked original funding before this common
  # allocator; adapt only its argument, preserving qualification timing.
  metadata='        Self::allocate_native_funded(raw, entries, extras, funding)'
  assert value.count(metadata)==1
  value=value.replace(metadata,'        Self::allocate_native_funded(raw, entries, extras, || Ok(funding))',1)
 elif kind=='early-map-refund':
  start=value.index('impl<T> Drop for HeaderMap<T> {');end=value.index('impl<T: Clone> Clone',start)
  method=value[start:end]
  payment='        if let Some(native) = native {\n            native.release();\n        }\n'
  assert method.count(payment)==1
  method=method.replace(payment,'',1)
  assert method.count('        drop(indices);')==1
  method=method.replace('        drop(indices);',payment+'        drop(indices);',1)
  value=value[:start]+method+value[end:]
 else:method=value[value.index('impl<T> Drop for HeaderMap<T> {'):value.index('impl<T: Clone> Clone')]
 file.write_text(value)
 assert kind=='positive' or sha(file)!=before
 return file,{'mutation':kind,'beforeSha256':before,'sourceSha256':sha(file),'mutatedFunction':method}
def run(kind,args):
 area=Path(tempfile.mkdtemp(prefix=kind+'-',dir=args.work_root));dest=area/'http'
 shutil.copytree(ROOT,dest,ignore=shutil.ignore_patterns('target','__pycache__'))
 shutil.copytree(args.bytes_source,area/'bytes',ignore=shutil.ignore_patterns('target','__pycache__'))
 file,report=mutate(dest,kind)
 digest=hashlib.sha256()
 for source in sorted((dest/'src').rglob('*.rs')):digest.update(str(source.relative_to(dest)).encode());digest.update(source.read_bytes())
 report['entirePrimarySourceSha256']=digest.hexdigest();report['test']=TESTS[kind]
 target=Path(args.target_dir)/(kind+'-'+digest.hexdigest()[:12]+'-'+hashlib.sha256(str(area).encode()).hexdigest()[:8])
 assert not target.exists(),'a fresh unique primary target is mandatory'
 env=dict(os.environ,CARGO_BUILD_JOBS='2',CARGO_INCREMENTAL='0',CARGO_TARGET_DIR=str(target))
 manifest=dest/'checks/source-tests/Cargo.toml';report['manifest']=str(manifest);report['manifestSha256']=sha(manifest)
 command=['cargo','+1.98.1','test','--manifest-path',str(manifest),'--test','native_headers','--offline','--locked','--no-run','--message-format=json-render-diagnostics']
 compiled=subprocess.run(command,env=env,text=True,stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=False)
 (area/'compile.jsonl').write_text(compiled.stdout);(area/'compile-stderr.log').write_text(compiled.stderr)
 print(compiled.stderr,end='',flush=True)
 report['compileExitCode']=compiled.returncode
 report_path=area/'provenance.json';report_path.write_text(json.dumps(report,indent=2)+'\n')
 assert compiled.returncode==0,f'{kind}: unrelated compile failure is NOT behavioral RED; {report_path}'
 artifacts=[]
 for line in compiled.stdout.splitlines():
  try:item=json.loads(line)
  except json.JSONDecodeError:continue
  if item.get('reason')=='compiler-artifact':artifacts.append(item)
 primary=[a for a in artifacts if Path(a['target']['src_path']).resolve()==(dest/'src/lib.rs').resolve()]
 tests=[a for a in artifacts if a.get('executable') and Path(a['target']['src_path']).resolve()==(dest/'checks/tests/native_headers.rs').resolve()]
 assert len(primary)==1 and not primary[0].get('fresh'),'actual primary source did not freshly compile'
 assert len(tests)==1 and not tests[0].get('fresh'),'exact native test binary did not freshly compile'
 executable=Path(tests[0]['executable']);report['sourceArtifact']=primary[0];report['testArtifact']=tests[0]
 report['executable']=str(executable);report['executableSha256']=sha(executable)
 dep_info=executable.with_suffix('.d')
 if dep_info.exists():(area/'dep-info.txt').write_bytes(dep_info.read_bytes());report['depInfo']=str(dep_info)
 assert sha(file)==report['sourceSha256'],'source changed after compile'
 tested=subprocess.run([str(executable),TESTS[kind],'--exact','--test-threads=1'],env=env,text=True,stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=False,timeout=60)
 (area/'test-stdout.log').write_text(tested.stdout);(area/'test-stderr.log').write_text(tested.stderr)
 print(tested.stdout,end='',flush=True);print(tested.stderr,end='',flush=True)
 report['testExitCode']=tested.returncode;report['expected']='GREEN' if kind=='positive' else 'RED'
 report['sourceUnchangedAfterRun']=sha(file)==report['sourceSha256'];report['executableUnchangedAfterRun']=sha(executable)==report['executableSha256']
 report_path.write_text(json.dumps(report,indent=2)+'\n')
 assert report['sourceUnchangedAfterRun'] and report['executableUnchangedAfterRun'],'source/artifact race'
 assert (tested.returncode==0)==(kind=='positive'),f'{kind}: incorrect behavioral result; {report_path}'
 print(json.dumps({'case':kind,'result':report['expected'],'provenance':str(report_path)}),flush=True)
def main():
 parser=argparse.ArgumentParser();parser.add_argument('--work-root',required=True);parser.add_argument('--target-dir',required=True);parser.add_argument('--bytes-source',required=True);parser.add_argument('--case',choices=KINDS,action='append');args=parser.parse_args()
 args.work_root=Path(args.work_root);args.work_root.mkdir(parents=True,exist_ok=True)
 assert (ROOT/'checks/source-tests/Cargo.lock').is_file(),'Root must normalize/record the independent primary lock first'
 for kind in args.case or KINDS:run(kind,args)
if __name__=='__main__':main()
