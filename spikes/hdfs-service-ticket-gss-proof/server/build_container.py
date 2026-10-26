#!/usr/bin/env python3
"""Compile approved sources in the cached fixture image, without network/services."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'runtime'))
from proof_runtime import IMAGE, local_docker_host, docker_environment


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--docker-host', required=True, type=local_docker_host)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--scratch-parent', type=Path, default=Path(tempfile.gettempdir()))
    args = parser.parse_args()
    source = Path(__file__).resolve().parent
    out = args.output.absolute()
    if out.exists() or not out.parent.is_dir() or out.parent.resolve() != out.parent:
        raise SystemExit('fresh absolute output under existing direct parent required')
    if any(',' in str(p) for p in [source, out]):
        raise SystemExit('Docker bind paths cannot contain commas')
    scratch = Path(tempfile.mkdtemp(prefix='prisena-gss-server-compile-', dir=args.scratch_parent.resolve()))
    scratch.chmod(0o700)
    config = scratch / 'docker-config'; config.mkdir(mode=0o700)
    (config / 'config.json').write_text('{}\n')
    cli = ['docker', '--config', str(config), '--host', args.docker_host]
    env = docker_environment()
    def run(*parts, check=True, timeout=30):
        return subprocess.run(cli + list(parts), env=env, text=True, capture_output=True, check=check, timeout=timeout)
    name = 'prisena-gss-compile-' + scratch.name.rsplit('-', 1)[-1].replace('_', '-')
    record = {'scope': 'networkless exact fixture-image two-class compilation; no service startup',
              'dockerHost': args.docker_host, 'containerName': name, 'startedAtUtc': datetime.datetime.now(datetime.timezone.utc).isoformat()}
    created = False
    try:
        image = json.loads(run('image', 'inspect', IMAGE).stdout)[0]
        if image['Id'] != IMAGE or image['Os'] != 'linux' or image['Architecture'] != 'arm64':
            raise RuntimeError('exact cached linux/arm64 image required; no image pull is performed')
        record['image'] = {k: image.get(k) for k in ['Id', 'Os', 'Architecture', 'RepoDigests']}
        out.mkdir(mode=0o700)
        cohort = out / 'compile-cohort-input.json'
        cohort.write_text(json.dumps(record, indent=2) + '\n')
        command = ['run', '--name', name, '--pull', 'never', '--label', 'org.prisena.proof=' + name,
                   '--network', 'none', '--read-only', '--tmpfs', '/tmp:rw,nosuid,nodev,size=64m',
                   '--memory', '768m', '--cpus', '2', '--pids-limit', '128',
                   '--log-driver', 'json-file', '--log-opt', 'max-size=1m', '--log-opt', 'max-file=1',
                   '--mount', 'type=bind,source=' + str(source) + ',target=/server,readonly',
                   '--mount', 'type=bind,source=' + str(out) + ',target=/owned-output',
                   '--entrypoint', '/usr/bin/timeout', IMAGE, '--kill-after=10', '120',
                   '/bin/sh', '/server/build.sh', '/owned-output', '/owned-output/compile-cohort-input.json']
        record['commandArguments'] = command
        created = True
        result = run(*command, check=False, timeout=145)
        record['exitCode'] = result.returncode
        record['stdout'] = result.stdout
        record['stderrBytes'] = len(result.stderr.encode())
        record['stderrSha256'] = hashlib.sha256(result.stderr.encode()).hexdigest()
        if result.returncode:
            print(result.stderr[-4096:], file=sys.stderr)
        record['state'] = json.loads(run('inspect', name).stdout)[0]['State']
    finally:
        if created:
            inspected = run('inspect', name, check=False)
            if inspected.returncode == 0:
                obj = json.loads(inspected.stdout)[0]
                if obj['Config']['Labels'].get('org.prisena.proof') != name:
                    raise RuntimeError('refusing cleanup without exact ownership label')
                if obj['State']['Running']:
                    run('kill', name)
                run('rm', name)
            record['ownedContainerAbsent'] = run('inspect', name, check=False).returncode != 0
        (config / 'config.json').unlink(); config.rmdir(); scratch.rmdir()
        record['privateDockerConfigRemoved'] = True
        record['finishedAtUtc'] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        if out.is_dir():
            (out / 'compile-controller.json').write_text(json.dumps(record, indent=2) + '\n')
    print(json.dumps({'output': str(out), 'exitCode': record.get('exitCode'), 'ownedContainerAbsent': record.get('ownedContainerAbsent')}, sort_keys=True))
    if record.get('exitCode') != 0:
        raise SystemExit(1)


if __name__ == '__main__':
    main()
