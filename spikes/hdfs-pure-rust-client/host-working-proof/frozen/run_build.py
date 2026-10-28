from pathlib import Path
import subprocess,os,time,shutil,signal,json,hashlib
P=Path(__file__).parent

def index():
 r=[]
 for root in [P/'checks',P/'nn',P/'provider',P/'crates']:
  for q in sorted(root.rglob('*')):
   if q.is_file():r.append({'path':str(q.relative_to(P)),'mode':q.stat().st_mode&0o777,'bytes':q.stat().st_size,'sha256':hashlib.sha256(q.read_bytes()).hexdigest()})
 return r
before=index();(P/'source-before.json').write_text(json.dumps(before,indent=2)+'\n')
env=dict(os.environ,CARGO_HOME='/private/tmp/prisena-hdfs-checked-provider-cargo-home-20261028',CARGO_TARGET_DIR=str(P/'target'),CARGO_INCREMENTAL='0',CARGO_NET_OFFLINE='true',RUSTUP_TOOLCHAIN='1.98.1',RUSTC='/Users/xunixhuang/.rustup/toolchains/1.98.1-aarch64-apple-darwin/bin/rustc')
argv=['/Users/xunixhuang/.rustup/toolchains/1.98.1-aarch64-apple-darwin/bin/cargo','rustc','--manifest-path',str(P/'checks/Cargo.toml'),'-p','hdfs-concrete-poll-codegen-check','--lib','--offline','--locked','-vv','--','--emit=llvm-ir']
(P/'shipping-build-command.json').write_text(json.dumps({'argv':argv,'cwd':str(P/'checks'),'environmentOverrides':{k:env[k]for k in ['CARGO_HOME','CARGO_TARGET_DIR','CARGO_INCREMENTAL','CARGO_NET_OFFLINE','RUSTUP_TOOLCHAIN','RUSTC']}},indent=2)+'\n')
mins=shutil.disk_usage('/private/tmp').free;start=time.monotonic();stopped=False
with (P/'shipping-build.log').open('w')as log:
 proc=subprocess.Popen(argv,env=env,cwd=P/'checks',stdout=log,stderr=subprocess.STDOUT,start_new_session=True)
 while proc.poll()is None:
  free=shutil.disk_usage('/private/tmp').free;mins=min(mins,free)
  if free<20*1024**3:os.killpg(proc.pid,signal.SIGTERM);stopped=True;break
  time.sleep(.5)
 code=proc.wait()
after=index();(P/'source-after.json').write_text(json.dumps(after,indent=2)+'\n')
r={'exitCode':code,'diskFloorStopped':stopped,'minimumFreeBytes':mins,'seconds':time.monotonic()-start,'sourcesExactlyUnchanged':before==after,'testsOrAuthOrNetworkRuntimeExecuted':False}
(P/'shipping-build-result.json').write_text(json.dumps(r,indent=2)+'\n');print(json.dumps(r,indent=2))
if code:print((P/'shipping-build.log').read_text()[-5000:])
