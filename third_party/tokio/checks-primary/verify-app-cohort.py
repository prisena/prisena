import argparse,tomllib,json
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('--application-lock',required=True);a=p.parse_args();r=Path(__file__).resolve().parent
def ident(x):return x['name'],x['version'],x.get('source'),x.get('checksum')
allowed={ident(x) for x in tomllib.loads(Path(a.application_lock).read_text())['package']}
optional_names={'addr2line','backtrace','gimli','io-uring','rustc-demangle'}
optional={ident(x) for x in tomllib.loads((r.parent/'Cargo.lock').read_text())['package'] if x['name'] in optional_names}
actual=tomllib.loads((r/'Cargo.lock').read_text())['package'];extras=[];count=0
for x in actual:
 if not x.get('source','').startswith('registry+'):continue
 if ident(x) in allowed:count+=1;continue
 assert ident(x) in optional,x
 extras.append(ident(x))
assert len(extras)==5,extras
print(json.dumps({'applicationRegistryRecords':count,'publishedOptionalInactiveRecords':extras,'notApplicationFeatureQualification':True}))
