"""Opt-in production codegen replay. Never executes provider/auth/Reader/test/runtime code."""
from pathlib import Path
import argparse,subprocess,sys,os,platform,json,shlex,shutil,hashlib
P=Path(__file__).resolve().parents[1]
p=argparse.ArgumentParser(description=__doc__);p.add_argument('--repo',required=True);p.add_argument('--output',required=True);p.add_argument('--cargo-home',required=True);p.add_argument('--target-dir',required=True);p.add_argument('--compile',action='store_true',help='Explicitly authorize production library code generation');a=p.parse_args()
if not a.compile:p.error('Use --compile for the explicit production codegen replay; static review uses verify.py / assemble.py.')
assert sys.platform=='darwin'and platform.machine()in ['arm64','aarch64'],'Frozen target is macOS Apple Silicon only'
rev='e55cfaa8fe05fe2dae87b7b578e75a133314431a';repo=Path(a.repo).resolve();out=Path(a.output).resolve();target=Path(a.target_dir).resolve();assert not out.exists()and not target.exists(),'Use new output and private target directories'
assert subprocess.check_output(['git','rev-parse','HEAD'],cwd=repo,text=True).strip()==rev,'Use a separate checkout of the pinned source commit'
subprocess.run(['git','diff','--quiet',rev,'--','Cargo.toml','Cargo.lock','crates','third_party/krb5'],cwd=repo,check=True)
rustc=Path(subprocess.check_output(['rustup','which','--toolchain','1.98.1','rustc'],text=True).strip());cargo=rustc.with_name('cargo');assert 'release: 1.98.1'in subprocess.check_output([str(rustc),'-vV'],text=True)
subprocess.run([sys.executable,str(P/'scripts/assemble.py'),'--repo',str(repo),'--output',str(out),'--portable'],check=True)
env=dict(os.environ,CARGO_HOME=str(Path(a.cargo_home).resolve()),CARGO_TARGET_DIR=str(target),CARGO_INCREMENTAL='0',RUSTUP_TOOLCHAIN='1.98.1',RUSTC=str(rustc),CARGO_NET_OFFLINE='true');env['PATH']=str(rustc.parent)+os.pathsep+env.get('PATH','')
for key in ['RUSTFLAGS','CARGO_ENCODED_RUSTFLAGS']:env.pop(key,None)
argv=[str(cargo),'rustc','--manifest-path',str(out/'checks/Cargo.toml'),'-p','hdfs-concrete-poll-codegen-check','--lib','--locked','--offline','-vv','--','--emit=llvm-ir']
(out/'replay-command.json').write_text(json.dumps({'argv':argv,'rustcVersion':subprocess.check_output([str(rustc),'-vV'],text=True),'noTestsOrRuntime':True},indent=2)+'\n')
with (out/'shipping-build.log').open('w')as f:subprocess.run(argv,cwd=out/'checks',env=env,stdout=f,stderr=subprocess.STDOUT,check=True)
cmds={}
for line in (out/'shipping-build.log').read_text().splitlines():
 for crate,label in [('krb5','provider'),('hdfs_concrete_poll_codegen_check','concrete')]:
  if ' --crate-name '+crate+' 'in line and 'Running `'in line:
   start=line.index(str(rustc)+' ');assert line.endswith('`');cmds[label]=shlex.split(line[start:-1])
assert set(cmds)=={'provider','concrete'}
(out/'actual-shipping-rustc-argv.json').write_text(json.dumps(cmds,indent=2)+'\n')
shipping=cmds['concrete'];suffix=next(x.split('=',1)[1]for x in shipping if x.startswith('extra-filename='));shippingdir=Path(shipping[shipping.index('--out-dir')+1]);shutil.copy2(shippingdir/('hdfs_concrete_poll_codegen_check'+suffix+'.ll'),out/'concrete-shipping.ll')
for label,args in cmds.items():
 rewritten=[];i=0
 while i<len(args):
  arg=args[i]
  if arg.startswith('--emit='):i+=1;continue
  if arg=='--out-dir':i+=2;continue
  if arg=='-C'and i+1<len(args)and args[i+1].startswith('extra-filename='):i+=2;continue
  rewritten.append(arg);i+=1
 rewritten+=['--emit=llvm-ir','-o',str(out/(label+'-unshared.ll')),'-Zshare-generics=no'];diagnostic=dict(env,RUSTC_BOOTSTRAP='1')
 with (out/(label+'-unshared.log')).open('w')as f:subprocess.run(rewritten,cwd=out/'checks',env=diagnostic,stdout=f,stderr=subprocess.STDOUT,check=True)
# Reuse the real frozen computation/extraction code, changing compiler location only.
for name in ['select_ir.py','all_census.py','std_extra_census.py','callgraph.py','concrete_layouts.py']:
 b=(P/'scripts'/name).read_text().replace('/Users/xunixhuang/.rustup/toolchains/1.98.1-aarch64-apple-darwin/bin/rustc',str(rustc));(out/name).write_text(b)
for name in ['extract-shipping-bitcode.py','extract-shipping-std-bitcode.py']:
 b=(P/'support'/name).read_text();(out/name).write_text(b);subprocess.run([sys.executable,str(out/name)],cwd=out,env=env,check=True)
for name in ['select_ir.py','all_census.py','std_extra_census.py','callgraph.py','concrete_layouts.py']:
 subprocess.run([sys.executable,str(out/name)],cwd=out,env=env,check=True)
actual=json.loads((out/'all-functions-summary.json').read_text())['aggregateCharge']+json.loads((out/'sysroot-std-summary.json').read_text())['aggregateCharge'];frozen=json.loads((P/'frozen/FINAL_BOUND.json').read_text());result={'freshFiveModuleFixedBytes':actual,'frozenFiveModuleFixedBytes':frozen['components']['five_production_modules_fixed'],'sameLayoutSum':actual==frozen['components']['five_production_modules_fixed'],'IRByteHashesExpectedToVaryWithPathsAndMetadata':True,'testsAuthOrProviderRuntimeExecuted':False};(out/'replay-comparison.json').write_text(json.dumps(result,indent=2)+'\n');print(json.dumps(result,indent=2));assert result['sameLayoutSum'],'Different emitted layout sum requires source/cohort investigation, not automatic funding acceptance'
