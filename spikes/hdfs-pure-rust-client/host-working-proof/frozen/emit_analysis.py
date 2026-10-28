from pathlib import Path
import os,re,shlex,subprocess,json,time,hashlib,shutil
P=Path(__file__).parent;log=(P/'shipping-build.log').read_text();cmds={}
for line in log.splitlines():
 for crate in ['krb5','hdfs_concrete_poll_codegen_check']:
  if ' --crate-name '+crate+' 'in line and 'Running `'in line:
   start=line.index('/Users/xunixhuang/.rustup/toolchains/1.98.1-aarch64-apple-darwin/bin/rustc ');assert line.endswith('`');cmds[crate]=shlex.split(line[start:-1])
assert set(cmds)=={'krb5','hdfs_concrete_poll_codegen_check'}
(P/'actual-shipping-rustc-argv.json').write_text(json.dumps(cmds,indent=2)+'\n')
ship=cmds['hdfs_concrete_poll_codegen_check'];suffix=next(a.split('=',1)[1]for a in ship if a.startswith('extra-filename='));src=P/'target/debug/deps'/('hdfs_concrete_poll_codegen_check'+suffix+'.ll');assert src.exists();shutil.copy2(src,P/'concrete-shipping.ll')
results=[]
for crate,label,cwd in [('krb5','provider',P/'checks'),('hdfs_concrete_poll_codegen_check','concrete',P/'checks')]:
 args=cmds[crate];out=[];i=0
 while i<len(args):
  a=args[i]
  if a.startswith('--emit='):i+=1;continue
  if a=='--out-dir':i+=2;continue
  if a=='-C'and i+1<len(args)and args[i+1].startswith('extra-filename='):i+=2;continue
  out.append(a);i+=1
 out+=['--emit=llvm-ir','-o',str(P/(label+'-unshared.ll')),'-Zshare-generics=no']
 (P/(label+'-unshared-command.json')).write_text(json.dumps({'argv':out,'cwd':str(cwd),'onlySemanticDiagnosticFlagChange':'-Zshare-generics=no; output options redirected; no cfg/feature/source/target/dependency substitution','RUSTC_BOOTSTRAP':'1'},indent=2)+'\n')
 assert shutil.disk_usage('/private/tmp').free>=20*1024**3
 env=dict(os.environ,RUSTC_BOOTSTRAP='1',RUSTUP_TOOLCHAIN='1.98.1',CARGO_INCREMENTAL='0');start=time.monotonic()
 with (P/(label+'-unshared-compile.log')).open('w')as f:r=subprocess.run(out,env=env,cwd=cwd,stdout=f,stderr=subprocess.STDOUT)
 results.append({'crate':crate,'exitCode':r.returncode,'seconds':time.monotonic()-start,'bytes':(P/(label+'-unshared.ll')).stat().st_size if (P/(label+'-unshared.ll')).exists()else 0,'freeAfter':shutil.disk_usage('/private/tmp').free})
 if r.returncode:print((P/(label+'-unshared-compile.log')).read_text()[-5000:]);break
(P/'analysis-emit-result.json').write_text(json.dumps(results,indent=2)+'\n');print(json.dumps(results,indent=2))
