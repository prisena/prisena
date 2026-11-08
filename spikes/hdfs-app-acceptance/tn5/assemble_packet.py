#!/usr/bin/env python3
"""Pure Python exact TN5 variant packet assembly; never invokes Java/Docker/services.
Old normal paths are guarded from the real repository, NOT overlaid. Only explicit
new TN5 repository files may be supplied by a proposed-install candidate view.
"""
import argparse,hashlib,json
from pathlib import Path,PurePosixPath
HERE=Path(__file__).resolve().parent
BASE='spikes/hdfs-app-acceptance/tn5/'
def need(ok,why):
 if not ok:raise ValueError(why)
def digest(b):return hashlib.sha256(b).hexdigest()
def read_pinned(path,want,limit=1048576):
 need(path.is_file() and not path.is_symlink() and path.stat().st_size<=limit,'bounded-source-file')
 with path.open('rb') as f:b=f.read(limit+1)
 need(len(b)<=limit and digest(b)==want,'source-sha-mismatch:'+str(path));return b
def resolve(repo,view,rel):
 p=PurePosixPath(rel);need(not p.is_absolute() and '..' not in p.parts and rel.startswith('spikes/'),'explicit-repository-path')
 if rel.startswith(BASE) and view is not None and (view/rel).is_file():return view/rel
 return repo/rel
def assemble(repo,view,out,tools=HERE):
 contract=json.loads((tools/'source-map.json').read_text());guards=json.loads((tools/'normal-route-guards.json').read_text())['guards']
 need(not out.exists() and str(out.resolve()).startswith(('/private/tmp/','/output/')),'fresh-TMP-output-required')
 for g in guards:read_pinned(repo/g['repositoryPath'],g['sha256'])
 out.mkdir(parents=True);actual={};mounts={'input':{},'receiver-input':{}}
 def write(rel,b):
  q=out/rel;q.parent.mkdir(parents=True,exist_ok=True);q.write_bytes(b)
 for item in contract['logicalSources']:
  logical=item['logicalPath'];need(logical not in actual,'duplicate-logical-source');need(logical.startswith(('/input/','/receiver-input/')),'unknown-logical-root')
  b=read_pinned(resolve(repo,view,item['repositoryPath']),item['sha256']);need(len(b)==item['bytes'],'source-length')
  write(logical.lstrip('/'),b);actual[logical]=digest(b);mount,rel=logical[1:].split('/',1);mounts[mount][rel]={'sha256':digest(b),'bytes':len(b)}
 for x in contract['packetExtras']:write(x['packetPath'],read_pinned(repo/x['repositoryPath'],x['sha256']))
 tool_names=['compile_gates.py','pack_qualified_classes.py','freeze_arm.py','assemble_packet.py','PrisenaAcceptanceTokenRefusalChecks.java','effective-policy-contract.json','compiled-class-contract.json','source-map.json','normal-route-guards.json','sandbox-recipe.json','sandbox_recipe.py']
 for name in tool_names:
  raw=(tools/name).read_bytes()
  if name in contract.get('packetToolPins',{}):need(digest(raw)==contract['packetToolPins'][name],'persistent-tool-pin:'+name)
  write(name,raw)
 write('reproducer-contract.json',(tools/'source-map.json').read_bytes())
 variants=[]
 for x in contract['variants']:
  b=read_pinned(resolve(repo,view,x['variantRepositoryPath']),x['sha256']);write('source/'+x['normalRepositoryPath'],b)
  variants.append({'path':x['normalRepositoryPath'],'variantRepositoryPath':x['variantRepositoryPath'],'originalSha256':x['originalNormalSha256'],'candidateSha256':x['sha256'],'candidateBytes':x['bytes']})
 write('source-manifest.json',json.dumps({'scope':'variant source overlay; normal repository files unchanged','files':variants},indent=2).encode())
 write('compile-input-manifest.json',json.dumps(mounts,indent=2).encode())
 dc=json.loads((out/'baseline-policy/spikes/hdfs-dn-coexistence/integration/dual-listener/compile/cohort.json').read_text())
 external={**dc['toolsSha256'],**dc['jarsSha256'],'/opt/java/openjdk/lib/modules':dc['javaModulesSha256'],'/opt/java/openjdk/release':dc['javaReleaseSha256']}
 external.update({'/modules/'+m+'-prototype.jar':v['sha256'] for m,v in dc['moduleJars'].items()})
 full={**actual,**external};expected=contract['all412LogicalInputPins'];differences=[k for k in sorted(set(full)|set(expected)) if full.get(k)!=expected.get(k)]
 need(not differences,'logical-input-contract-first-difference:'+(differences[0] if differences else ''))
 report={'status':'PURE_PYTHON_ASSEMBLY_AND_SOURCE_IDENTITY_VERIFIED','normalGuardChecks':len(guards),'normalDefaultFilesChanged':0,'variantFiles':len(variants),'sourceLogicalInputsActuallyReadAndAssembled':len(actual),'externalImagePinsReconstructedFromImmutableCohortNotRereadOnHost':len(external),'fullLogicalInputPinsCompared':len(full),'sameAsHistorical1401Inputs':True,'firstDifference':None,'logicalSourceMapping':contract['logicalSources'],'native':'UNRUN','JavaDockerServicesInvoked':False}
 write('assembly-result.json',json.dumps(report,indent=2).encode())
 facts={str(q.relative_to(out)):{'sha256':digest(q.read_bytes()),'bytes':q.stat().st_size} for q in sorted(out.rglob('*')) if q.is_file()}
 write('packet-manifest.json',json.dumps({'files':facts,'sourceContractSha256':digest((tools/'source-map.json').read_bytes()),'scope':'source packet, not runtime qualification'},indent=2).encode())
 return {k:v for k,v in report.items() if k!='logicalSourceMapping'}
def main():
 p=argparse.ArgumentParser(description=__doc__);p.add_argument('--repository-root',type=Path,required=True);p.add_argument('--candidate-view',type=Path);p.add_argument('--output',type=Path,required=True);v=p.parse_args();print(json.dumps(assemble(v.repository_root,v.candidate_view,v.output),indent=2))
if __name__=='__main__':main()
