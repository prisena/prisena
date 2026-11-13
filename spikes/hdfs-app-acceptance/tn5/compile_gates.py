#!/usr/bin/env python3
"""PREPARED_NOTRUN. Future compiler + pure-metadata tests only. No Docker/fixture/network actions.
Requires reviewed read-only packet=/packet, candidate dual sources=/input,
receiver sources=/receiver-input, exact paired overlays=/modules, pinned compiler image.
"""
import argparse,hashlib,json,os,shutil,subprocess,zipfile
from pathlib import Path
P=Path(__file__).parent
D='spikes/hdfs-dn-coexistence/integration/dual-listener/compile/cohort.json'
R='spikes/hdfs-dn-coexistence/integration/compile/cohort.json'
def need(ok,why):
 if not ok:raise RuntimeError(why)
def digest(p):
 h=hashlib.sha256()
 with p.open('rb') as f:
  for b in iter(lambda:f.read(1048576),b''):h.update(b)
 return h.hexdigest()
def inventory(p):
 return {str(q.relative_to(p)):{'sha256':digest(q),'bytes':q.stat().st_size,'mode':oct(q.stat().st_mode&0o777)} for q in sorted(p.rglob('*')) if q.is_file()}
def main():
 a=argparse.ArgumentParser();a.add_argument('--output',type=Path,required=True);v=a.parse_args();out=v.output.resolve()
 need(str(out).startswith('/output/') or str(out).startswith('/private/tmp/'),'fresh-compiler-output-only')
 c=json.loads((P/'baseline-policy'/D).read_text());r=json.loads((P/'baseline-policy'/R).read_text())
 inputs=json.loads((P/'compile-input-manifest.json').read_text())
 before={}
 for mount in ['input','receiver-input']:
  for rel,want in inputs[mount].items():
   q=Path('/'+mount)/rel;need(q.is_file() and not q.is_symlink(),'missing explicit source')
   need(digest(q)==want['sha256'],'source-byte-refusal');before[str(q)]=digest(q)
 for name,want in c['toolsSha256'].items():need(digest(Path(name))==want,'pinned-tool-refusal');before[name]=want
 for name in c['classpath']:need(digest(Path(name))==c['jarsSha256'][name],'pinned-classpath-refusal');before[name]=c['jarsSha256'][name]
 for module,want in c['moduleJars'].items():
  q=Path('/modules')/(module+'-prototype.jar');need(digest(q)==want['sha256'],'paired-overlay-refusal')
  with zipfile.ZipFile(q) as z:need({n:hashlib.sha256(z.read(n)).hexdigest() for n in z.namelist() if not n.endswith('/')}==want['entries'],'overlay-entry-refusal')
  before[str(q)]=want['sha256']
 # Installed modules/release hashes are exact explicit compiler inputs, not a java-version claim.
 for q,key in [(Path('/opt/java/openjdk/lib/modules'),'javaModulesSha256'),(Path('/opt/java/openjdk/release'),'javaReleaseSha256')]:
  need(digest(q)==c[key],'java-base-refusal');before[str(q)]=c[key]
 out.mkdir(parents=True,exist_ok=False);empty=out/'empty';empty.mkdir();logs=out/'logs';logs.mkdir();seq=0
 common=['/opt/java/openjdk/bin/javac','-J-Xmx384m','-source','17','-target','17','--system','/opt/java/openjdk','-encoding','UTF-8','-g:source,lines','-proc:none','-implicit:none','-Xlint:all','-Xmaxwarns','1000','-sourcepath',str(empty)]
 overlays=['--add-modules','jdk.security.jgss','--patch-module','jdk.security.jgss=/modules/jdk.security.jgss-prototype.jar','--patch-module','java.security.jgss=/modules/java.security.jgss-prototype.jar']
 warn=json.loads((P/'source/spikes/hdfs-dn-coexistence/integration/dual-listener/compile/warning-allowance.json').read_text())
 def run(label,argv,stderr=b''):
  nonlocal seq
  seq+=1;op=logs/f'{seq:02}-{label}.stdout';ep=logs/f'{seq:02}-{label}.stderr'
  with op.open('xb') as so,ep.open('xb') as se:result=subprocess.run(argv,stdin=subprocess.DEVNULL,stdout=so,stderr=se,timeout=600,check=False)
  need(result.returncode==0,'compiler/test-refusal:'+label);need(ep.stat().st_size<=1048576,'diagnostic-limit');need(ep.read_bytes()==stderr,'literal-diagnostic-refusal:'+label)
  (logs/f'{seq:02}-{label}.command.json').write_text(json.dumps(argv,indent=2))
 def compile(label,srcs,dest,cp,strict=True,extra=(),stderr=b''):
  dest.mkdir();run(label,common+list(extra)+(['-Werror'] if strict else [])+['-classpath',':'.join(map(str,cp)),'-d',str(dest)]+list(map(str,srcs)),stderr)
 for cohort in ['A','B']:
  dest=out/cohort;dest.mkdir();unit=dest/'unit';unit.mkdir()
  slot=Path('/input/src/org/apache/hadoop/hdfs/server/datanode/PrisenaAcceptanceTokenRefusal.java')
  run(cohort+'-pure-unit-compile',['/opt/java/openjdk/bin/javac','-J-Xmx128m','--release','17','-encoding','UTF-8','-proc:none','-implicit:none','-Xlint:all','-Werror','-sourcepath',str(empty),'-classpath',str(empty),'-d',str(unit),str(slot),str(P/'PrisenaAcceptanceTokenRefusalChecks.java')])
  run(cohort+'-pure-unit-run',['/opt/java/openjdk/bin/java','-Xms16m','-Xmx128m','-cp',str(unit),'org.apache.hadoop.hdfs.server.datanode.PrisenaAcceptanceTokenRefusalChecks'])
  compile(cohort+'-original',[Path('/input')/s for s in c['originalSources']],dest/'original',c['classpath'],False,stderr=warn['originalStderr'].encode())
  compile(cohort+'-receiver',[Path('/receiver-input')/s for s in r['ownedSources']],dest/'receiver',c['classpath'],True,overlays)
  compile(cohort+'-lifecycle',[Path('/input')/c['lifecycleSource']],dest/'lifecycle',[empty])
  owned=c['ownedSources']+['src/org/apache/hadoop/hdfs/server/datanode/PrisenaAcceptanceTokenRefusal.java']
  compile(cohort+'-joint',[Path('/input')/s for s in c['derivativeSources']+owned],dest/'joint',[dest/'receiver',dest/'lifecycle',*c['classpath']],False,overlays,warn['modifiedStderr'].encode())
  derived=dest/'derived-only';derived.mkdir()
  for q in (dest/'joint').rglob('*.class'):
   rel=q.relative_to(dest/'joint');name=str(rel).removesuffix('.class')
   if any(name==prefix or name.startswith(prefix+'$') for prefix in c['classPrefixes']):
    target=derived/rel;target.parent.mkdir(parents=True,exist_ok=True);shutil.copyfile(q,target)
  need(bool(inventory(derived)),'empty-real-derivative-set')
  compile(cohort+'-owned-independent',[Path('/input')/s for s in owned],dest/'owned-independent',[derived,dest/'receiver',dest/'lifecycle',*c['classpath']],True,overlays)
  for rel,fact in inventory(dest/'owned-independent').items():need(inventory(dest/'joint').get(rel)==fact,'independent-owned-byte-refusal')
 for part in ['unit','original','receiver','lifecycle','joint','derived-only','owned-independent']:need(inventory(out/'A'/part)==inventory(out/'B'/part),'AB-byte-refusal:'+part)
 for path,want in before.items():need(digest(Path(path))==want,'input-changed')
 expected_contract=json.loads((P/'compiled-class-contract.json').read_text())['classes']
 for part,want in expected_contract.items():need(inventory(out/'A'/part)==want and inventory(out/'B'/part)==want,'frozen-class-contract-difference:'+part)
 source_contract=json.loads((P/'reproducer-contract.json').read_text());need(before==source_contract['all412LogicalInputPins'],'frozen-source-contract-difference')
 receipt={'status':'COMPILE_AND_PURE_METADATA_ONLY_COMPLETED','native':'UNRUN','wholeBundleReady':False,'sourceContractSha256':digest(P/'reproducer-contract.json'),'freshReceiptApproval':'Raw result SHA must be externally frozen by Root; producer success is not its own approval','scope':'No app/server class initialization, GSS/credential/fixture/network or daemon. Pure unit main only. Packaging, complete class namespace audit, immutable Java+overlay+server+effective-policy freeze and normal disarmed/coexistence qualification remain separate.','inputs':before,'classes':{part:inventory(out/'A'/part) for part in ['receiver','joint','owned-independent']}}
 (out/'result.json').write_text(json.dumps(receipt,indent=2))
if __name__=='__main__':main()
