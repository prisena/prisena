#!/usr/bin/env python3
"""PREPARED_NOTRUN: offline non-secret artifacts only; no service or credential access.
Supplied approval digests prove byte equality, not Root authority. The coordinator
must retain the external Root frozen-review receipt binding these exact artifacts.
"""
import argparse,hashlib,json,os,re,stat
from pathlib import Path
ORACLE_SHA='78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588'
def require(ok,code):
 if not ok:raise ValueError(code)
def sha(raw):return hashlib.sha256(raw).hexdigest()
def read_raw_bounded(path,limit):
 fd=os.open(path,os.O_RDONLY|os.O_NOFOLLOW|os.O_CLOEXEC)
 with os.fdopen(fd,'rb') as f:
  before=os.fstat(f.fileno());require(stat.S_ISREG(before.st_mode) and 0<before.st_size<=limit,'metadata-file-bound')
  raw=f.read(limit+1);after=os.fstat(f.fileno())
 require((before.st_dev,before.st_ino,before.st_size,before.st_mtime_ns)==(after.st_dev,after.st_ino,after.st_size,after.st_mtime_ns),'metadata-changed')
 require(len(raw)==before.st_size and len(raw)<=limit,'metadata-limit')
 return raw

def approved_artifact(raw,approved_sha,code):
 require(isinstance(approved_sha,str) and re.fullmatch(r'[0-9a-f]{64}',approved_sha) is not None,code+'-root-approved-sha-required')
 actual=sha(raw);require(actual==approved_sha,code+'-raw-sha-mismatch');return actual

def freeze(state,request_raw,review_raw,bundle,witness_raw,approved_request_sha,approved_review_sha):
 # Verify the entire original files BEFORE parsing any typed request fields.
 request_sha=approved_artifact(request_raw,approved_request_sha,'request-plan')
 review_sha=approved_artifact(review_raw,approved_review_sha,'source-review')
 require(bool(review_raw),'source-review-empty')
 request=json.loads(request_raw)
 require(isinstance(request,dict) and request.get('schema')=='tn5-original-request-plan-v1','request-plan-schema')
 run=state['runId'];require(isinstance(run,str) and re.fullmatch(r'[A-Za-z0-9._-]{1,80}',run),'run-id')
 root='/acceptance/alice/hd16-owned-'+sha(run.encode('ascii'))[:24]
 require(state['schema']=='hd16-owned-v1' and state['root']==root and state['phase']=='baseline','owned-state')
 target=state['target'];require(target in ['oracle.parquet','oracle-copy'],'target')
 w=state['baseline'];require(w['path']==root+'/'+target and type(w['fileId']) is int and w['fileId']>0,'owned-path')
 require(w['length']==w['bytes']==346300 and w['sha256']==ORACLE_SHA,'oracle')
 require(w['underConstruction'] is False and w['lastBlockComplete'] is True,'closed')
 require(w['owner']=='alice' and w['replication']==1,'owned-profile')
 blocks=w['blocks'];require(isinstance(blocks,list) and 0<len(blocks)<=64,'block-count');offset=0
 for b in blocks:
  require(all(type(b[k]) is int for k in ['offset','length','blockId','generationStamp']),'block-integer')
  require(b['offset']==offset and b['length']>0 and b['blockId']>0 and b['generationStamp']>0 and b['corrupt'] is False,'block-vector');offset+=b['length']
 require(offset==w['length'],'block-total')
 # Status/bool fields are workflow descriptions, NEVER evidence of approval/provenance.
 require(request['status']=='ORIGINAL_REQUEST_SOURCE_VERIFIED' and request['profile']=='read'
         and request['runId']==run and request['fileId']==w['fileId'] and request['ownedPath']==w['path'],'original-request-binding')
 require(request['witnessSha256']==sha(witness_raw),'original-witness-binding')
 require(request['gssEndpoint']==bundle['gssEndpoint']=={'ip':'127.0.0.1','port':19868},'gss-endpoint-binding')
 require(request['advertisedDataNode']==bundle['advertisedDataNode']=={'ip':'127.0.0.1','port':19866},'advertised-endpoint-binding')
 require(request['peerPrincipal']==bundle['peerPrincipal']=='dn/fixture.test@PRISENA.TEST','peer-binding')
 require(request['clientPrincipal']==bundle['clientPrincipal']=='alice@PRISENA.TEST','client-binding')
 require(all(type(request[k]) is int for k in ['fileId','blockId','generationStamp','blockLength','offset','length','ttlMillis','expectedAuthenticatedReadConnectionOrdinal']),'request-integer')
 selected=[b for b in blocks if (b['poolId'],b['blockId'],b['generationStamp'])==(request['poolId'],request['blockId'],request['generationStamp'])]
 require(len(selected)==1,'selected-exact-block');b=selected[0]
 require(request['blockLength']==b['length'] and 0<=request['offset']<b['length'] and 0<request['length']<=b['length']-request['offset'],'exact-original-range')
 require(bundle['profile']=='read' and bundle['status']=='WHOLE_BUNDLE_COMPILED_AB_AND_REVIEWED' and bundle['image']=='sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775','whole-bundle-not-ready')
 require(bundle['runId']==run and isinstance(bundle['serverEpoch'],str) and re.fullmatch('[0-9a-f]{32}',bundle['serverEpoch']) and request['serverEpoch']==bundle['serverEpoch'],'server-epoch')
 require(bundle['baseBundleSha256']==request['baseBundleSha256'] and isinstance(bundle['baseBundleSha256'],str) and re.fullmatch('[0-9a-f]{64}',bundle['baseBundleSha256']),'whole-bundle-binding')
 require(bundle['runtimeOverlayServerPolicyVerified'] is True,'whole-unit-workflow-state')
 require(request['exclusiveOriginalJobPlanned'] is True and request['expectedAuthenticatedReadConnectionOrdinal']==1,'exclusive-job-plan')
 require(1<=request['ttlMillis']<=60000,'ttl')
 # Optional descriptive cross-reference cannot replace the separately approved raw SHA.
 if 'sourceReviewSha256' in request:require(request['sourceReviewSha256']==review_sha,'source-review-cross-reference')
 fields=[run,bundle['serverEpoch'],bundle['baseBundleSha256'],request['witnessSha256'],w['fileId'],target,b['poolId'],b['blockId'],b['generationStamp'],b['length'],request['offset'],request['length'],request['ttlMillis'],1]
 raw='|'.join(map(str,fields));require(len(raw)<=2048 and raw.isascii(),'arm-bound')
 # The two artifact raw-byte SHA values are INSIDE the final identity, not merely in a report.
 identity={'schema':'tn5-whole-armed-unit-v2','baseBundleSha256':bundle['baseBundleSha256'],
           'armSha256':sha(raw.encode('ascii')),'requestPlanRawSha256':request_sha,
           'sourceReviewRawSha256':review_sha,'runId':run,'serverEpoch':bundle['serverEpoch']}
 return {'status':'PREPARED_STARTUP_ARM_NOT_INSTALLED','property':'dfs.datanode.prisena.acceptance.tn5.arm.v1',
         'rawValue':raw,'witnessSha256':request['witnessSha256'],'baseBundleSha256':bundle['baseBundleSha256'],
         'serverEpoch':bundle['serverEpoch'],'armedWholeIdentityManifest':identity,
         'armedWholeIdentitySha256':sha(json.dumps(identity,sort_keys=True,separators=(',',':')).encode()),
         'authorityNote':'CLI SHA proves exact bytes only. External Root frozen-review receipt binding both real artifacts is retained by coordinator; no signature or Job/path wire authentication is introduced.'}

def main():
 a=argparse.ArgumentParser(description=__doc__)
 a.add_argument('--owned-state',type=Path,required=True)
 a.add_argument('--original-request-plan',type=Path,required=True)
 a.add_argument('--source-review',type=Path,required=True)
 a.add_argument('--root-approved-request-plan-sha256',required=True)
 a.add_argument('--root-approved-source-review-sha256',required=True)
 a.add_argument('--reviewed-whole-bundle',type=Path,required=True)
 a.add_argument('--out',type=Path,required=True)
 v=a.parse_args()
 # No default approval digest, fabricated artifact or replacement by JSON re-encoding.
 wb=read_raw_bounded(v.owned_state,65536);rp=read_raw_bounded(v.original_request_plan,16384)
 sr=read_raw_bounded(v.source_review,1048576);bb=read_raw_bounded(v.reviewed_whole_bundle,1048576)
 data=freeze(json.loads(wb),rp,sr,json.loads(bb),wb,v.root_approved_request_plan_sha256,v.root_approved_source_review_sha256)
 require(str(v.out.resolve()).startswith('/private/tmp/'),'tmp-output-only')
 with v.out.open('x') as f:json.dump(data,f,indent=2)
if __name__=='__main__':main()
