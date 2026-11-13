#!/usr/bin/env python3
"""HD-10/HD-12/HD-13/ADR-0250 source closure. Only temporary historical patch-check files are written."""
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]


def digest(path):
    data = path.read_bytes()
    return {'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest()}


def verify_files(root, files):
    for relative, expected in files.items():
        actual = digest(root / relative)
        assert actual == expected, f'source inventory mismatch: {root.name}/{relative}'


def verify_patch(root, record, at_commit=None):
    path = root / record['path']
    assert hashlib.sha256(path.read_bytes()).hexdigest() == record['sha256'], 'patch digest'
    if at_commit is None:
        subprocess.run(['git', 'apply', '--reverse', '--check', str(path)], cwd=REPO, check=True,
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    else:
        # Earlier exact patches are checked against their immutable successor
        # base, not misleadingly applied directly to today's further adaptation.
        with tempfile.TemporaryDirectory(prefix='prisena-hdfs-source-') as scratch:
            scratch = Path(scratch)
            for line in path.read_text().splitlines():
                if line.startswith('+++ b/'):
                    relative = Path(line[6:])
                    assert not relative.is_absolute() and '..' not in relative.parts
                    target = scratch / relative
                    target.parent.mkdir(parents=True, exist_ok=True)
                    target.write_bytes(subprocess.check_output(
                        ['git', 'show', f'{at_commit}:{relative}'], cwd=REPO))
            subprocess.run(['git', 'apply', '--reverse', '--check', str(path)], cwd=scratch,
                           check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)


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
    verify_patch(HERE, observation['hd10']['patch'], observation['hd12']['baseCommit'])
    verify_prior(HERE, observation['initialReviewedProductionFiles'], observation['hd10']['patch']['baseCommit'])
    nn_root = HERE.parent / 'prisena-hdfs-nn'
    nn = json.loads((nn_root / 'SOURCE.prisena.json').read_text())
    verify_files(nn_root, {entry['path']: {k: entry[k] for k in ['bytes', 'sha256']}
                           for entry in nn['productionFiles']})
    verify_patch(nn_root, nn['hd10']['patch'], nn['hd12']['baseCommit'])
    verify_prior(nn_root, {entry['path']: {k: entry[k] for k in ['bytes', 'sha256']}
                           for entry in nn['productionFilesBeforeHd10']}, nn['hd10']['patch']['baseCommit'])
    for name in ['prisena-hdfs-contract', 'prisena-hdfs-auth', 'prisena-hdfs-nn',
                 'prisena-hdfs-dn', 'prisena-hdfs-file-observation']:
        root = HERE.parent / name
        record_path = root / ('SOURCE.prisena.json' if name in [
            'prisena-hdfs-nn', 'prisena-hdfs-file-observation'] else 'HD12.source.json')
        data = json.loads(record_path.read_text())
        record = data.get('hd12', data)
        correction = data.get('applicationReceiveProfile')
        hd13_path = root / 'HD13.source.json'
        if name == 'prisena-hdfs-auth' and hd13_path.exists():
            adaptation = json.loads(hd13_path.read_text())
            assert adaptation['schema'] == 'prisena-hdfs-hd13-source-v1', 'HD-13 auth schema'
            # HD-12 stays immutable at the exact successor base. The new
            # ownership API has its own source/compile-caller closure and patch.
            verify_prior(root, record['installedSource'], adaptation['baseCommit'])
            verify_patch(root, record['patch'], adaptation['baseCommit'])
            verify_prior(root, adaptation['sourceBeforeHd13'], adaptation['baseCommit'])
            verify_prior(root, adaptation['callerChecksBeforeHd13'], adaptation['baseCommit'])
            verify_files(root, adaptation['installedSource'])
            verify_files(root, adaptation['callerChecks'])
            assert set(adaptation['callerChecks']) == {
                str(path.relative_to(root)) for path in (root / 'checks').rglob('*.rs')}, 'HD-13 caller closure'
            verify_files(root, adaptation['preservedEarlierRecords'])
            verify_files(REPO / 'third_party' / 'krb5', adaptation['unchangedControlledProvider'])
            verify_patch(root, adaptation['patch'])
            installed = adaptation['installedSource']
        elif correction is not None:
            # Preserve HD-12's exact source and patch at the successor base.
            verify_prior(root, record['installedSource'], correction['baseCommit'])
            verify_patch(root, record['patch'], correction['baseCommit'])
            verify_prior(root, correction['sourceBefore'], correction['baseCommit'])
            verify_prior(root, {entry['path']: {k: entry[k] for k in ['bytes', 'sha256']}
                                for entry in data['productionFilesBeforeAdr0250']}, correction['baseCommit'])
            verify_files(root, correction['installedSource'])
            verify_patch(root, correction['patch'])
            assert digest(root / 'Cargo.toml') == correction['manifest'], 'receive-profile manifest'
            for relative, expected in correction['externalProbe'].items():
                assert digest(REPO / relative) == expected, 'receive-profile measurement source'
            installed = correction['installedSource']
        else:
            verify_files(root, record['installedSource'])
            verify_patch(root, record['patch'])
            installed = record['installedSource']
        assert set(installed) == {
            str(path.relative_to(root)) for path in (root / 'src').rglob('*.rs')}, 'current source closure'
        assert digest(root / 'Cargo.toml') == record['manifest'], 'HD-12 manifest'
        verify_prior(root, record['sourceBeforeHd12'], record['baseCommit'])
    print('HD-10/HD-12/HD-13/ADR-0250 source inventories and exact patches: passed')


if __name__ == '__main__':
    main()
