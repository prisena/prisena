#!/usr/bin/env python3
"""Python namespace audit; --pack additionally invokes ONLY pinned JDK jar, never Java/services.
Compile outputs/source packet are readonly. --output must be a fresh TMP/sandbox output.
"""
import argparse,hashlib,json,shutil,struct,subprocess,zipfile
from pathlib import Path
EXPECTED_RECEIPT='430bbb0d5bd9a2263c4e9a591bbaad663dcc6f00ba3d3172dc4ba2c1cae9d15d'
NEW='org/apache/hadoop/hdfs/server/datanode/PrisenaAcceptanceTokenRefusal'
DUAL='spikes/hdfs-dn-coexistence/integration/dual-listener/compile/cohort.json'
RECEIVER='spikes/hdfs-dn-coexistence/integration/compile/cohort.json'
def need(ok,code):
 if not ok:raise ValueError(code)
def sha(p):
 h=hashlib.sha256()
 with p.open('rb') as f:
  for b in iter(lambda:f.read(1048576),b''):h.update(b)
 return h.hexdigest()
def fact(p):return {'sha256':sha(p),'bytes':p.stat().st_size,'mode':oct(p.stat().st_mode&0o777)}
def within(name,prefix):return name==prefix or name.startswith(prefix+'$')
def binary_name(p):
 b=p.read_bytes();need(len(b)<=8388608 and b[:4]==b'\xca\xfe\xba\xbe','class-magic-size')
 def u2(i):need(i+2<=len(b),'class-u2');return struct.unpack_from('>H',b,i)[0]
 need(u2(6)==61,'class-not-pinned-Java17');count=u2(8);cp={};i=10;n=1
 while n<count:
  need(i<len(b),'constant-pool-truncated');tag=b[i];i+=1
  if tag==1:
   length=u2(i);i+=2;need(i+length<=len(b),'utf8-truncated');cp[n]=(tag,b[i:i+length]);i+=length
  elif tag in (7,8,16,19,20):cp[n]=(tag,u2(i));i+=2
  elif tag in (3,4,9,10,11,12,17,18):i+=4
  elif tag in (5,6):i+=8;n+=1
  elif tag==15:i+=3
  else:raise ValueError('unknown-constant-pool-tag')
  need(i<=len(b),'constant-pool-overrun');n+=1
 need(i+6<=len(b),'class-header-truncated');this=u2(i+2);need(this in cp and cp[this][0]==7,'this-class-index');nameidx=cp[this][1]
 need(nameidx in cp and cp[nameidx][0]==1,'class-name-index');name=cp[nameidx][1].decode('ascii')
 need(name and all(c.isalnum() or c in '_/$' for c in name),'binary-name-shape');return name

def tree(root,prefix_to_source,receipt_facts=None):
 rows={};seen=set()
 for p in sorted(root.rglob('*')):
  need(not p.is_symlink(),'symlink-output')
  if not p.is_file():continue
  rel=p.relative_to(root).as_posix();need(rel.endswith('.class'),'nonclass-in-compiler-class-tree');name=binary_name(p)
  need(name+'.class'==rel and name not in seen,'binary-name-path-or-duplicate');seen.add(name)
  matches=[k for k in prefix_to_source if within(name,k)];need(len(matches)==1,'class-namespace-not-exclusive')
  f=fact(p)
  if receipt_facts is not None:need(receipt_facts.get(rel)==f,'actual-class-receipt-mismatch')
  rows[rel]={**f,'binaryName':name,'source':prefix_to_source[matches[0]],'compilerGroup':root.name}
 need(bool(rows),'empty-namespace')
 for prefix in prefix_to_source:need(prefix+'.class' in rows,'missing-outer-class')
 if receipt_facts is not None:need(set(rows)==set(receipt_facts),'receipt-set-mismatch')
 return rows

def origins(sources,prefixes,root):
 mapping={}
 for prefix in prefixes:
  matches=[s for s in sources if s.endswith('/'+prefix.rsplit('/',1)[1]+'.java')]
  need(len(matches)==1,'source-origin-not-unique');mapping[prefix]=root+'/'+matches[0]
 return mapping

def entries(p):
 with zipfile.ZipFile(p) as z:
  names=z.namelist();need(len(names)==len(set(names)),'duplicate-jar-entry')
  need(all(not n.startswith('/') and '..' not in n.split('/') for n in names),'unsafe-jar-entry')
  return {n:hashlib.sha256(z.read(n)).hexdigest() for n in names if not n.endswith('/')}

def main():
 a=argparse.ArgumentParser();a.add_argument('--packet',type=Path,required=True);a.add_argument('--compile-output',type=Path,required=True);a.add_argument('--policy-manifest',type=Path,required=True);a.add_argument('--output',type=Path,required=True);a.add_argument('--pack',action='store_true');a.add_argument('--expected-compile-receipt-sha256',default=EXPECTED_RECEIPT,help='External Root-frozen exact receipt SHA; default historical1401 only, never learned');v=a.parse_args()
 P=v.packet;C=v.compile_output;out=v.output.resolve();need(str(out).startswith(('/private/tmp/','/output/')),'output-not-TMP')
 receipt=C/'result.json';need(len(v.expected_compile_receipt_sha256)==64 and sha(receipt)==v.expected_compile_receipt_sha256,'not-externally-frozen-compile-receipt');result=json.loads(receipt.read_text());need(result['status']=='COMPILE_AND_PURE_METADATA_ONLY_COMPLETED' and result['native']=='UNRUN','compile-scope')
 contract=json.loads((P/'reproducer-contract.json').read_text());need(result['inputs']==contract['all412LogicalInputPins'],'fresh-receipt-source-contract-difference');expected_classes=json.loads((P/'compiled-class-contract.json').read_text())['classes']
 if v.expected_compile_receipt_sha256 != EXPECTED_RECEIPT or 'sourceContractSha256' in result:need(result.get('sourceContractSha256')==sha(P/'reproducer-contract.json'),'fresh-receipt-source-map-sha-difference')
 dc=json.loads((P/'baseline-policy'/DUAL).read_text());rc=json.loads((P/'baseline-policy'/RECEIVER).read_text());source=json.loads((P/'source-manifest.json').read_text())
 receiver=origins(rc['ownedSources'],rc['ownedClassPrefixes'],'/receiver-input')
 joint=origins(dc['derivativeSources']+dc['ownedSources'],dc['classPrefixes']+dc['ownedClassPrefixes'],'/input');joint[NEW]='/input/src/'+NEW+'.java'
 lifecycle={dc['lifecycleClassPrefix']:'/input/'+dc['lifecycleSource']}
 allgroups={};global_names=set()
 for side in ['A','B']:
  allgroups[side]={}
  for group,mapping in [('receiver',receiver),('joint',joint),('lifecycle',lifecycle)]:
   rows=tree(C/side/group,mapping,result['classes'].get(group));need({k:{f:r[f] for f in ['sha256','bytes','mode']} for k,r in rows.items()}==expected_classes[group],'fresh-class-contract-difference');allgroups[side][group]=rows
   for row in rows.values():
    logical=row['source'];need(logical in result['inputs'],'source-not-compiler-pinned')
    host=P/logical.lstrip('/');need(host.is_file() and sha(host)==result['inputs'][logical],'source-byte-origin-mismatch')
  names=[r['binaryName'] for rows in allgroups[side].values() for r in rows.values()];need(len(names)==len(set(names)),'cross-jar-or-lifecycle-duplicate')
  need(len(allgroups[side]['receiver'])==12 and len(allgroups[side]['joint'])==32 and len(allgroups[side]['lifecycle'])==14,'reviewed-exact-class-count')
 need(allgroups['A']==allgroups['B'],'AB-class-identity-mismatch')
 for side in ['A','B']:
  independent=tree(C/side/'owned-independent',origins(dc['ownedSources'],dc['ownedClassPrefixes'],'/input')|{NEW:'/input/src/'+NEW+'.java'},result['classes']['owned-independent'])
  for rel,r in independent.items():need(r['sha256']==allgroups[side]['joint'][rel]['sha256'],'independent-owned-not-joint')
 unit_binding={}
 for side in ['A','B']:
  unit_binding[side]={}
  for name in [NEW,NEW+'$Result',NEW+'$State']:
   rel=name+'.class';paths={g:C/side/g/rel for g in ['unit','joint','owned-independent']}
   need(all(q.is_file() and binary_name(q)==name for q in paths.values()),'pure-unit-slot-name')
   hashes={g:sha(q) for g,q in paths.items()};need(len(set(hashes.values()))==1,'executed-pure-unit-slot-not-packed-slot')
   unit_binding[side][rel]={'rawSha256ByActualGroup':hashes,'sameBytes':True,'scope':'Previously executed pure metadata slot byte identity only, no server runtime claim'}
 policy=json.loads(v.policy_manifest.read_text());need(policy['scope']=='local-denial-only-acceptance-fixture' and policy['native']=='UNRUN','policy-scope')
 oldnormal=json.loads((P/'baseline-policy/spikes/hdfs-dn-coexistence/integration/dual-listener/normal/cohort.json').read_text())
 for n in ['LICENSE.txt','NOTICE.txt']:
  q=P/'input/upstream/hadoop'/n;need(q.is_file(),'legal-file-missing');need(sha(q)==oldnormal['serverBuild']['jars']['receiver-only.jar']['entries'][n],'legal-origin-mismatch')
 out.mkdir(parents=True,exist_ok=False)
 audit={'status':'PYTHON_NAMESPACE_AUDIT_COMPLETED_JAR_NOTRUN','native':'UNRUN','receiptSha256':v.expected_compile_receipt_sha256,'classOrigins':allgroups['A'],'classCounts':{k:len(v) for k,v in allgroups['A'].items()},'explicitAddedPrefix':NEW,'duplicateBinaryNames':0,'pureUnitSlotByteBinding':unit_binding,'excludedTrees':['unit','original','derived-only','owned-independent as packaging input'],'sixCandidateSources':source['files'],'policyManifest':fact(v.policy_manifest),'jars':None,'wholeRuntimeLoaded':False}
 if v.pack:
  # All412 exact compiler input pins must still be available readonly at logical paths.
  for name,want in result['inputs'].items():need(Path(name).is_file() and sha(Path(name))==want,'compiler-input-drift-before-pack')
  jar=Path('/opt/java/openjdk/bin/jar');need(sha(jar)==dc['toolsSha256'][str(jar)],'jar-tool-not-pinned')
  produced={}
  for side in ['A','B']:
   produced[side]={}
   for label,groups in [('receiver-only',['receiver']),('dual-listener',['joint','lifecycle'])]:
    stage=out/side/(label+'-stage');stage.mkdir(parents=True);expected={}
    for group in groups:
     for rel,row in allgroups[side][group].items():
      need(rel not in expected,'stage-duplicate');q=stage/rel;q.parent.mkdir(parents=True,exist_ok=True);shutil.copyfile(C/side/group/rel,q);expected[rel]=row['sha256']
    for n in ['LICENSE.txt','NOTICE.txt']:
     shutil.copyfile(P/'input/upstream/hadoop'/n,stage/n);expected[n]=sha(stage/n)
    target=out/side/(label+'.jar');argv=[str(jar),'--create','--file',str(target),'--date=2026-10-28T00:00:00Z','-C',str(stage),'.']
    with (out/side/(label+'.stdout')).open('xb') as so,(out/side/(label+'.stderr')).open('xb') as se:
     p=subprocess.run(argv,stdin=subprocess.DEVNULL,stdout=so,stderr=se,timeout=60,check=False)
    need(p.returncode==0 and (out/side/(label+'.stderr')).stat().st_size==0,'jar-command-refusal')
    actual=entries(target);need(set(actual)==set(expected)|{'META-INF/MANIFEST.MF'},'jar-extra-or-missing-entry')
    for n,want in expected.items():need(actual[n]==want,'jar-entry-changed')
    produced[side][label+'.jar']={**fact(target),'entries':actual,'argv':argv}
  for n in ['receiver-only.jar','dual-listener.jar']:
   need(produced['A'][n]['sha256']==produced['B'][n]['sha256'] and produced['A'][n]['entries']==produced['B'][n]['entries'],'AB-jar-byte-mismatch')
  for name,want in result['inputs'].items():need(sha(Path(name))==want,'compiler-input-drift-after-pack')
  audit['jars']=produced['A'];audit['status']='EXACT_NAMESPACE_AND_AB_JAR_PACK_COMPLETED'
 unit={'schema':'tn5-reviewed-code-policy-unit-v1','image':dc['image'],'jdkTools':dc['toolsSha256'],'installedJavaModulesSha256':dc['javaModulesSha256'],'javaReleaseSha256':dc['javaReleaseSha256'],'pairedOverlays':dc['moduleJars'],'ordered328HadoopClasspath':dc['classpath'],'hadoopJarSha256':dc['jarsSha256'],'all412CompilerInputs':result['inputs'],'sixCandidateSources':source['files'],'policyManifest':fact(v.policy_manifest),'jarArtifacts':audit['jars'],'compileReceiptSha256':v.expected_compile_receipt_sha256,'runtimeLoad':'UNRUN','actualDeploymentEffectiveConfigSha256':None,'arm':'ABSENT_DISARMED; arm identity/provenance frozen separately before later authorized switch'}
 audit['codePolicyWholeIdentityManifest']=unit;audit['codePolicyWholeIdentitySha256']=hashlib.sha256(json.dumps(unit,sort_keys=True,separators=(',',':')).encode()).hexdigest()
 audit['fullDeploymentWholeUnitReady']=False;audit['remaining']='actual effective deployment configuration/loaded origins/runId/serverepoch and separately approved disarmed/armed native lifecycle; no old-normal equality or native/runtime qualification claim'
 (out/'result.json').write_text(json.dumps(audit,indent=2))
if __name__=='__main__':main()
