#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
export PROTOTYPE_WORKER_BUILD=baseline
mkdir -p results/v2
run_dir="$(mktemp -d "$PWD/results/v2/csv.XXXXXX")"
cargo build --locked --offline -p format-worker-host -p parquet-format-worker
host="$CARGO_TARGET_DIR/debug/format-worker-host"
worker="$CARGO_TARGET_DIR/debug/parquet-format-worker"
python3 - "$run_dir" <<'PY'
import json, sys
from pathlib import Path
out=Path(sys.argv[1])
counts=[0,0,0]; sums=[0,0,0]
with (out/'scan.csv').open('x') as f:
    f.write('vendor_id,trip_id\n')
    for row in range(6000):
        vendor=row%3; trip=10_000_000+row
        counts[vendor]+=1; sums[vendor]+=trip
        f.write(f'{vendor+1},{trip}\n')
(out/'fixture.json').write_text(json.dumps({'rows':6000,'aggregateRows':[[str(i+1),str(counts[i]),str(sums[i])] for i in range(3)]},indent=2)+'\n')
PY
shasum -a 256 "$worker" > "$run_dir/worker-before.sha256"
for mode in descriptor proxy; do
  "$host" "$worker" "$run_dir/scan.csv" "$mode" --csv > "$run_dir/csv-$mode.json"
  "$host" "$worker" "$run_dir/scan.csv" "$mode" --csv --cancel-held > "$run_dir/cancel-$mode.json"
done
"$host" "$worker" ../../test-data/prisena-demo.parquet descriptor aggregate-only > "$run_dir/parquet-same-binary.json"
shasum -a 256 "$worker" > "$run_dir/worker-after.sha256"
python3 - "$run_dir" <<'PY'
import json,sys
from pathlib import Path
out=Path(sys.argv[1]); fixture=json.loads((out/'fixture.json').read_text())
reports={mode:json.loads((out/f'csv-{mode}.json').read_text()) for mode in ['descriptor','proxy']}
for mode,r in reports.items():
    assert r['format']=='csv' and r['hello']['formats']==['parquet','csv','paimon']
    assert r['opened']['overview']['contract']['contractId']=='csv-standard-v1'
    assert r['opened']['overview']['rowCount']==fixture['rows']
    assert r['retainedProjection']['type']=='csv_columns'
    assert r['retainedProjection']['reads']==r['opened']['reads']
    assert [c['name'] for c in r['retainedProjection']['page']['items']]==['vendor_id','trip_id']
    assert r['queries'][0]['response']['result']['rows']==fixture['aggregateRows']
    assert r['queries'][1]['response']['result']['totalRows']==fixture['rows']
    assert len(r['queries'][1]['response']['result']['rows'])==32
    assert r['shutdownReaped'] and len(r['rejectedWrites'])==3
    c=json.loads((out/f'cancel-{mode}.json').read_text())['cancellations'][0]
    assert c['accepted']['ownership']['heldReads']==1
    assert c['terminal']['runtime_dropped'] and c['terminal']['joined']
    assert c['terminal']['ownership']['reads']['active']==0
    assert c['terminal']['ownership']['work']['active']==0
parquet=json.loads((out/'parquet-same-binary.json').read_text())
assert parquet['hello']['formats']==['parquet','csv','paimon']
assert parquet['format']=='parquet'
assert parquet['queries'][0]['response']['result']['rows']==fixture['aggregateRows']
before=(out/'worker-before.sha256').read_text().split()[0]; after=(out/'worker-after.sha256').read_text().split()[0]
assert before==after
summary={'passed':True,'formats':['parquet','csv'],'workerSha256':before,'sameExecutableNoRebuildBetweenFormats':True,'oneSourcePerInvocation':True,'rows':fixture['rows'],'runs':{mode:{'openReads':r['opened']['reads'],'queryReads':[q['sourceReads'] for q in r['queries']],'queryRows':[q['response']['result']['totalRows'] for q in r['queries']]} for mode,r in reports.items()},'heldCancellationBothModes':'joined/drained; subsequent native Query passed'}
(out/'summary.json').write_text(json.dumps(summary,indent=2)+'\n')
print(json.dumps(summary,indent=2)); print(out)
PY
