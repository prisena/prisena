#!/usr/bin/env python3
"""Read-only HD-10 source/patch closure check. No Cargo, network or credentials."""
import hashlib
import json
from pathlib import Path
import subprocess

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]


def digest(path):
    data = path.read_bytes()
    return {'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest()}


def verify_files(root, files):
    for relative, expected in files.items():
        actual = digest(root / relative)
        assert actual == expected, f'source inventory mismatch: {root.name}/{relative}'


def verify_patch(root, record):
    path = root / record['path']
    assert hashlib.sha256(path.read_bytes()).hexdigest() == record['sha256'], 'patch digest'
    subprocess.run(['git', 'apply', '--reverse', '--check', str(path)], cwd=REPO, check=True,
                   stdout=subprocess.PIPE, stderr=subprocess.PIPE)


def verify_prior(root, files, base):
    for relative, expected in files.items():
        path = (root / relative).relative_to(REPO)
        data = subprocess.check_output(['git', 'show', f'{base}:{path}'], cwd=REPO)
        assert {'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest()} == expected, 'initial inventory changed'


def main():
    observation = json.loads((HERE / 'SOURCE.prisena.json').read_text())
    verify_files(HERE, observation['installedProductionFiles'])
    verify_files(HERE, observation['hd10']['testSupportFiles'])
    inventoried = set(observation['installedProductionFiles']) | set(observation['hd10']['testSupportFiles'])
    assert inventoried == {str(path.relative_to(HERE)) for path in (HERE / 'src').rglob('*.rs')}, 'leaf source closure'
    assert digest(HERE / 'Cargo.toml') == observation['hd10']['manifest'], 'leaf manifest'
    assert hashlib.sha256((HERE / 'source-provenance.json').read_bytes()).hexdigest() == observation['hd10']['installedProvenanceSha256'], 'installed original provenance'
    assert hashlib.sha256((HERE / 'kernel-adaptation.patch').read_bytes()).hexdigest() == observation['hd10']['initialKernelPatchSha256'], 'initial kernel patch'
    verify_patch(HERE, observation['hd10']['patch'])
    verify_prior(HERE, observation['initialReviewedProductionFiles'], observation['hd10']['patch']['baseCommit'])
    nn_root = HERE.parent / 'prisena-hdfs-nn'
    nn = json.loads((nn_root / 'SOURCE.prisena.json').read_text())
    verify_files(nn_root, {entry['path']: {k: entry[k] for k in ['bytes', 'sha256']}
                           for entry in nn['productionFiles']})
    verify_patch(nn_root, nn['hd10']['patch'])
    verify_prior(nn_root, {entry['path']: {k: entry[k] for k in ['bytes', 'sha256']}
                           for entry in nn['productionFilesBeforeHd10']}, nn['hd10']['patch']['baseCommit'])
    print('HD-10 source inventories and exact patches: passed')


if __name__ == '__main__':
    main()
