#!/usr/bin/env python3
from pathlib import Path
import hashlib,json,tempfile
IMAGE="sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775"
root=Path(tempfile.mkdtemp(prefix="prisena-hdfs-service-ticket-proof-20261026.",dir="/private/tmp"))
root.chmod(0o700)
for name in ["docker-config","fixture","patch","host-only","worker-input","observations"]:
    (root/name).mkdir(mode=0o700)
(root/"docker-config"/"config.json").write_text("{}\n")
source=Path(__file__).resolve().parents[3]/"test-data/prisena-demo.parquet"
content=source.read_bytes()
expected="78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588"
assert hashlib.sha256(content).hexdigest()==expected
(root/"fixture"/"proof.parquet").write_bytes(content)
metadata={"scope":"isolated service-ticket-only native GSS prototype; no application adoption","image":IMAGE,"name":"prisena-hdfs-service-ticket-"+root.name.rsplit(".",1)[-1].replace("_","-"),"runtimeRoot":str(root),"realm":"PRISENA.GSS.PROOF","endpoints":{"namenode":"hdfs://localhost:19100","datanode":"localhost:19966","kdc":"localhost:61188"},"services":["nn/localhost@PRISENA.GSS.PROOF","dn/localhost@PRISENA.GSS.PROOF"],"hostIdentities":{"admin":"hadoop@PRISENA.GSS.PROOF","reader":"reader@PRISENA.GSS.PROOF","denied":"denied@PRISENA.GSS.PROOF"},"fixture":{"sourceSha256":expected,"bytes":len(content),"hdfsPath":"/prisena-tests/service-ticket-gss/proof.parquet","blockSize":65536},"workerMustReceive":"exact finite NN/DN service tickets only; no Host keytab/TGT/cache directory grants"}
(root/"runtime.json").write_text(json.dumps(metadata,indent=2)+"\n")
Path("/private/tmp/prisena-hdfs-service-ticket-proof-current-path").write_text(str(root)+"\n")
print(root)
