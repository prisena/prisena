#!/bin/bash
set -euo pipefail
probe_output=/owned-output
/opt/hadoop/bin/hdfs version > "$probe_output/hadoop-version.txt" 2>&1
python3 - <<'PY'
import hashlib,json,pathlib,shutil
java=pathlib.Path(shutil.which('java')).resolve()
jdk=java.parent.parent
paths=[java,jdk/'release',jdk/'lib/modules',jdk/'conf/security/java.security']
paths.extend(pathlib.Path("/probe-deps").glob("*.jar"))
patterns=[
 '/opt/hadoop/share/hadoop/common/hadoop-common-*.jar',
 '/opt/hadoop/share/hadoop/common/lib/hadoop-auth-*.jar',
 '/opt/hadoop/share/hadoop/hdfs/hadoop-hdfs-*.jar',
]
for pattern in patterns:
    paths.extend(pathlib.Path('/').glob(pattern.lstrip('/')))
rows=[]
for p in sorted(set(paths)):
    if p.is_file():
        digest=hashlib.sha256()
        with p.open('rb') as source:
            for block in iter(lambda:source.read(1048576),b''): digest.update(block)
        rows.append({'path':str(p),'bytes':p.stat().st_size,'sha256':digest.hexdigest()})
pathlib.Path('/owned-output/provider-artifact-sha256.json').write_text(json.dumps(rows,indent=2)+'\n')
PY
bash /probe/run.sh "$probe_output" /probe-deps
