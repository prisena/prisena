"""Local-only Docker and private runtime validation shared by this excluded spike."""
import argparse
import json
import os
from pathlib import Path
import re
import stat
import subprocess

IMAGE = 'sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775'
SCHEMA = 'prisena-owned-service-ticket-proof-v2'


def local_docker_host(value):
    if not value.startswith('unix:///'):
        raise argparse.ArgumentTypeError('explicit local unix:///absolute/socket required')
    path = value[len('unix://'):]
    if len(path.encode('utf-8')) > 103 or any(ord(c) < 32 or ord(c) == 127 for c in path) or any(c in path for c in '%?#'):
        raise argparse.ArgumentTypeError('invalid or overlong local Unix socket path')
    if not Path(path).is_socket():
        raise argparse.ArgumentTypeError('local Docker socket does not exist or is not a socket')
    return value


def docker_environment():
    return {k: v for k, v in os.environ.items() if not k.startswith('DOCKER_')}


def owned_runtime(value):
    raw = Path(value).absolute()
    root = raw.resolve(strict=True)
    if raw != root or not root.name.startswith('prisena-hdfs-service-ticket-proof-'):
        raise ValueError('direct owned runtime directory required; symlink roots refused')
    if root.stat().st_uid != os.getuid() or stat.S_IMODE(root.stat().st_mode) != 0o700:
        raise ValueError('runtime must be owned by this user with mode 0700')
    meta = json.loads((root / 'runtime.json').read_text())
    if meta.get('schema') != SCHEMA or meta.get('runtimeRoot') != str(root) or meta.get('image') != IMAGE:
        raise ValueError('unexpected runtime metadata; historical v1 roots are read-only evidence')
    if not re.fullmatch(r'prisena-hdfs-service-ticket-[a-z0-9-]{4,40}', meta.get('name', '')):
        raise ValueError('invalid owned Docker name')
    return root, meta


def docker_cli(root, host):
    config = root / 'docker-config'
    if config.is_symlink() or not config.is_dir() or stat.S_IMODE(config.stat().st_mode) != 0o700:
        raise ValueError('private Docker configuration directory required')
    p = config / 'config.json'
    if p.is_symlink() or json.loads(p.read_text()) != {}:
        raise ValueError('only a private empty Docker config is allowed')
    return ['docker', '--config', str(config), '--host', host]


def docker_run(cli, *parts, check=True, timeout=30):
    return subprocess.run(cli + list(parts), env=docker_environment(), text=True,
                          capture_output=True, check=check, timeout=timeout)
