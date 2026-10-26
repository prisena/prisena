#!/usr/bin/env python3
"""Export only this owned fixture's synthetic Host keys and explicit profiles."""
import argparse
import json
from pathlib import Path
import shutil
from proof_runtime import IMAGE, docker_cli, docker_run, local_docker_host, owned_runtime


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--runtime-root', required=True)
    parser.add_argument('--docker-host', required=True, type=local_docker_host)
    args = parser.parse_args()
    root, meta = owned_runtime(args.runtime_root)
    cli = docker_cli(root, args.docker_host)
    name = meta['name']
    obj = json.loads(docker_run(cli, 'inspect', name).stdout)[0]
    if obj['Config']['Labels'].get('org.prisena.proof') != name or obj['Image'] != IMAGE:
        raise SystemExit('exact owned fixture required')
    if (root / 'contract.json').exists() or any((root / 'host-only').iterdir()):
        raise SystemExit('fresh empty Host export required; never merge synthetic credential cohorts')
    docker_run(cli, 'exec', name, 'test', '-f', '/proof/bootstrapped')
    keytabs = {k: str(root / 'host-only' / (k + '.keytab')) for k in ['admin','reader','denied','shortreader','invalid-stale']}
    for filename in [k + '.keytab' for k in keytabs] + ['krb5-host.conf','krb5-worker.conf']:
        target = root / 'host-only' / filename
        docker_run(cli, 'cp', name + ':/proof/host-export/' + filename, str(target))
        if target.is_symlink() or not target.is_file() or target.stat().st_size > 65536:
            raise RuntimeError('unexpected fixture export shape')
        target.chmod(0o600)
    worker = root / 'worker-input/krb5.conf'
    shutil.copyfile(root / 'host-only/krb5-worker.conf', worker); worker.chmod(0o600)
    expected = root / 'worker-input/expected.parquet'
    shutil.copyfile(root / 'fixture/proof.parquet', expected); expected.chmod(0o600)
    contract = {'scope': 'owned synthetic prototype only; no application acceptance',
                'realm': meta['realm'], 'endpoints': meta['endpoints'], 'services': meta['services'],
                'hostProfile': str(root / 'host-only/krb5-host.conf'), 'workerProfile': str(worker),
                'hostKeytabs': keytabs, 'fixture': meta['fixture']}
    (root / 'contract.json').write_text(json.dumps(contract, indent=2) + '\n')
    print(root / 'contract.json')


if __name__ == '__main__':
    main()
