#!/usr/bin/env python3
"""Prepare local synthetic-fixture files; no Docker or services are invoked."""
import argparse
import hashlib
import json
from pathlib import Path
import tempfile
from proof_runtime import IMAGE, SCHEMA


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--runtime-parent', type=Path, default=Path(tempfile.gettempdir()))
    args = parser.parse_args()
    parent = args.runtime_parent.resolve(strict=True)
    if not parent.is_dir() or ',' in str(parent):
        raise SystemExit('existing directory without Docker mount delimiters required')
    source = Path(__file__).resolve().parents[3] / 'test-data/prisena-demo.parquet'
    content = source.read_bytes()
    expected = '78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588'
    if hashlib.sha256(content).hexdigest() != expected:
        raise SystemExit('canonical fixture differs from approved oracle')
    root = Path(tempfile.mkdtemp(prefix='prisena-hdfs-service-ticket-proof-', dir=parent))
    root.chmod(0o700)
    for name in ['docker-config', 'fixture', 'patch', 'host-only', 'worker-input', 'observations']:
        (root / name).mkdir(mode=0o700)
    (root / 'docker-config/config.json').write_text('{}\n')
    (root / 'fixture/proof.parquet').write_bytes(content)
    metadata = {'schema': SCHEMA, 'scope': 'isolated service-ticket-only native GSS prototype; no application adoption',
                'image': IMAGE, 'name': 'prisena-hdfs-service-ticket-' + root.name.rsplit('-', 1)[-1].replace('_', '-'),
                'runtimeRoot': str(root), 'realm': 'PRISENA.GSS.PROOF',
                'endpoints': {'namenode': 'hdfs://localhost:19100', 'datanode': 'localhost:19966', 'kdc': 'localhost:61188'},
                'services': ['nn/localhost@PRISENA.GSS.PROOF', 'dn/localhost@PRISENA.GSS.PROOF'],
                'hostIdentities': {'admin': 'hadoop@PRISENA.GSS.PROOF', 'reader': 'reader@PRISENA.GSS.PROOF', 'denied': 'denied@PRISENA.GSS.PROOF'},
                'fixture': {'sourceSha256': expected, 'bytes': len(content), 'hdfsPath': '/prisena-tests/service-ticket-gss/proof.parquet', 'blockSize': 65536},
                'workerMustReceive': 'exact finite NN/DN service tickets only; no Host keytab/TGT/cache directory grants'}
    (root / 'runtime.json').write_text(json.dumps(metadata, indent=2) + '\n')
    print(root)


if __name__ == '__main__':
    main()
