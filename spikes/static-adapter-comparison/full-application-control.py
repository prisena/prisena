from pathlib import Path
import subprocess,json,hashlib,difflib,tomllib
import argparse
parser=argparse.ArgumentParser(description='Measure the real application with the same Paimon helper refactor; restores that source in finally.')
parser.add_argument('checkout',type=Path)
parser.add_argument('results',type=Path)
parser.add_argument('target',type=Path)
args=parser.parse_args()
root=args.checkout.resolve()
out=args.results.resolve()
target=args.target.resolve()
manifest=tomllib.loads((root/'Cargo.toml').read_text())
shell=tomllib.loads((root/'src-tauri/Cargo.toml').read_text())
assert shell['lib']['crate-type']==['rlib'], 'use the rlib-only application checkout'
assert manifest.get('profile',{}).get('dev',{}).get('debug')==1, 'use dev.debug=1'
# Run only in an explicitly supplied checkout whose measured leaf is clean.
subprocess.run(['git','-C',str(root),'diff','HEAD','--quiet','--','crates/prisena-paimon/src/quick_look.rs'],check=True)
out.mkdir(parents=True,exist_ok=True)
(root/'.scratch').mkdir(exist_ok=True)
harness=root/'scripts/measure-dev-build.mjs'
source=root/'crates/prisena-paimon/src/quick_look.rs'
original=source.read_text()
before="fn distinct<'a>(values: impl Iterator<Item = &'a str>) -> Vec<&'a str> {\n    let mut seen = BTreeSet::new();"
after=before.replace('BTreeSet::new()','std::collections::HashSet::new()')
assert original.count(before)==1
changed=original.replace(before,after,1)
records=[]
def build(label):
    subprocess.run(['node',str(harness),'--label',label,'--cwd',str(root),'--output-dir',str(out/label),'--cargo-target-dir',str(target),'--env','MACOSX_DEPLOYMENT_TARGET=26.0','--','cargo','build','-p','prisena','--bins','--features','tauri/custom-protocol','--locked','--offline','--timings','--message-format=json'],check=True)
    s=json.loads((out/label/'summary.json').read_text())
    units=json.loads((out/label/'cargo-units.json').read_text())
    fresh={}
    for line in (out/label/'stdout.log').read_text().splitlines():
        try: event=json.loads(line)
        except json.JSONDecodeError: continue
        if event.get('reason')=='compiler-artifact' and event['target']['name'].startswith('prisena'):
            fresh[event['target']['name']]=event['fresh']
    source_identity = {key: s['source'][key] for key in ['sha', 'dirty', 'status']}
    overrides = dict(s['suppliedBuildOverrides'])
    if 'CARGO_TARGET_DIR' in overrides:
        overrides['CARGO_TARGET_DIR'] = '<provided-target-directory>'
    records.append({'label':label,'seconds':s['run']['durationSeconds'],'source':source_identity,'command':s['command'],'overrides':overrides,'timingSha256':hashlib.sha256(Path(s['cargoTiming']['report']).read_bytes()).hexdigest(),'localUnits':units['localUnits'],'fresh':fresh})
build('fullapp-implementation-conditioning')
build('fullapp-implementation-warm')
if source.read_text() != original:
    raise RuntimeError('source changed during conditioning; refusing benchmark mutation')
(out/'fullapp-implementation.patch').write_text(''.join(difflib.unified_diff(original.splitlines(keepends=True),changed.splitlines(keepends=True),fromfile='a/crates/prisena-paimon/src/quick_look.rs',tofile='b/crates/prisena-paimon/src/quick_look.rs')))
try:
    source.write_text(changed)
    build('fullapp-implementation-change')
finally:
    if source.read_text()!=changed: raise RuntimeError('source changed externally; refusing restore')
    source.write_text(original)
report={'base':subprocess.check_output(['git','-C',str(root),'rev-parse','HEAD'],text=True).strip(),'scope':'Actual full macOS application, rlib only, dev.debug=1, direct Cargo with native feature/deployment context; no frontend hook. Not an extracted core.','mutation':'Same first-seen distinct membership-only change as static comparison; ordered Vec preserved.','sourceBeforeSha256':hashlib.sha256(original.encode()).hexdigest(),'sourceChangedSha256':hashlib.sha256(changed.encode()).hexdigest(),'sourceRestored':source.read_text()==original,'runs':records}
(out/'fullapp-implementation-control.json').write_text(json.dumps(report,indent=2)+'\n')
print(json.dumps({'sourceRestored':report['sourceRestored'],'runs':[{'label':r['label'],'seconds':r['seconds'],'fresh':r['fresh']} for r in records]},indent=2))
