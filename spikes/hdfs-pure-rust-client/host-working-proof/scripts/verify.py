"""Verify authentic compressed receipts, complete recorded object tables, source hashes and arithmetic only."""
from pathlib import Path
import json,gzip,hashlib,csv,io
P=Path(__file__).resolve().parents[1];sha=lambda b:hashlib.sha256(b).hexdigest()
package=json.loads((P/'PACKAGE_INDEX.json').read_text())
for item in package:
 q=P/item['path'];b=q.read_bytes();assert len(b)==item['bytes']and sha(b)==item['sha256']and q.stat().st_mode&0o777==item['mode'],item['path']
records=json.loads((P/'artifact-bindings.json').read_text());checked=0
for r in records:
 if r['kind']=='regeneratedCompilerArtifact':continue
 b=(P/r['storedPath']).read_bytes()
 if r['kind']=='gzipExactBytes':b=gzip.decompress(b)
 assert len(b)==r['bytes']and sha(b)==r['sha256'],r['path'];checked+=1
idx=(P/'frozen/SOURCE_INDEX.json').read_bytes();assert sha(idx)=='a5edb7c7805bccdd26a930fcaf3ba77519e787b82da0015a5fd2f8ddd5f151c7'
fb=json.loads((P/'frozen/FINAL_BOUND.json').read_text());assert sha((P/'frozen/FINAL_BOUND.json').read_bytes())=='97bc62ec8994c106fd601f060ab618c323e3dea8e2234ca36726c30545c11b72'
allrows=[]
for name in ['all-functions-census.json','sysroot-std-census.json']:
 r=next(x for x in records if x['path']==name);allrows+=json.loads(gzip.decompress((P/r['storedPath']).read_bytes()))
for r in allrows:
 n=sum(x['charge']for k in ['allocas','arguments','pointees']for x in r[k])+r['SSACharge']+r['returnCharge'];assert n==r['charge']
assert len(allrows)==11413 and sum(r['charge']for r in allrows)==8364190
with (P/'review/functions.tsv').open()as f:t=list(csv.DictReader(f,delimiter='\t'))
assert len(t)==len(allrows)and sum(int(r['chargeBytes'])for r in t)==8364190
assert sum(fb['components'].values())==10473545;assert fb['workingQuoteBytes']==10485760;assert 10485760-10473545==12215;assert fb['ownerSubtotalBytes']==15945760;assert 16777216-15945760==831456
assert len(json.loads((P/'frozen/FINAL_SOURCE_INDEX.json').read_text()))==len(json.loads((P/'source-bindings.json').read_text()))==239
print(json.dumps({'authenticatedReceiptFiles':checked,'originalIndexEntries':len(json.loads(idx)),'frozenSourceInputs':239,'fullFunctionRows':len(allrows),'fixedBytes':8364190,'completeUpper':10473545,'workingQuote':10485760,'normalOrCodegenExecuted':False},indent=2))
