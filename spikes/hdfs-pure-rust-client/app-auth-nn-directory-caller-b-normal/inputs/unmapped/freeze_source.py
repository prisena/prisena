#!/usr/bin/env python3
"""Freeze exact current non-secret production source; never Cargo/Docker/client IO.

This writes a fresh publishable inputs/assembler package and reconstructs no output.
Without an explicit approved provider inventory SHA, controllers remain PENDING.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess


def fact(path):
    a = path.lstat()
    assert stat.S_ISREG(a.st_mode) and not path.is_symlink()
    body = path.read_bytes()
    b = path.lstat()
    assert (a.st_dev, a.st_ino, a.st_size, a.st_mtime_ns, a.st_ctime_ns, a.st_mode) == (
        b.st_dev, b.st_ino, b.st_size, b.st_mtime_ns, b.st_ctime_ns, b.st_mode)
    return body, {'sha256': hashlib.sha256(body).hexdigest(), 'bytes': len(body),
                  'mode': oct(stat.S_IMODE(a.st_mode))}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repository', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    parser.add_argument('--provider-inventory-sha')
    parser.add_argument('--account-source-sha')
    parser.add_argument('--references', type=Path)
    parser.add_argument('--production-commit', required=True)
    args = parser.parse_args()
    root = args.repository.resolve(strict=True)
    assert re.fullmatch('[a-f0-9]{40}', args.production_commit)
    current_head = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=root).decode('ascii').strip()
    assert current_head == args.production_commit, 'freeze requires exact committed production checkout'
    local = Path(__file__).resolve().parent
    package = args.output
    assert package.parent == Path('/private/tmp') and re.fullmatch(
        'prisena-app-nn-package-[a-z0-9-]{1,48}', package.name)
    os.umask(0o077)
    package.mkdir(mode=0o700)
    historical = root/'spikes/hdfs-pure-rust-client/app-auth-file-normal'
    baseline = json.loads((historical/'inputs/unmapped/application-reference/source-bindings.json').read_text())
    bindings = dict(baseline['bindings'])
    # Every provider input is inventoried. Tests/data are copied as opaque bytes;
    # their semantic contents are never searched, compiled as test targets or run.
    bindings = {a: p for a, p in bindings.items() if not a.startswith('third_party/krb5/')}
    provider_inventory_body, provider_inventory_fact = fact(root/'third_party/krb5/source-inventory.json')
    inventory = json.loads(provider_inventory_body)
    provider_names = set(inventory['published']) | set(inventory['added']) | {
        'source-inventory.json', 'checked-client.patch'}
    for name in sorted(provider_names):
        assert not name.startswith('/') and '..' not in Path(name).parts
        bindings['third_party/krb5/'+name] = 'third_party/krb5/'+name
    for alias in ('adapter/src/wire.rs', 'adapter/src/error.rs', 'mechanism/src/lib.rs'):
        del bindings[alias]
    bindings['adapter/src/account.rs'] = 'crates/prisena-core/src/hdfs_account.rs'
    for crate in ('prisena-hdfs-file-observation', 'prisena-hdfs-mapped-storage', 'prisena-hdfs-nn'):
        for path in sorted((root/'crates'/crate).rglob('*')):
            if path.is_file() and path.name != 'tests.rs':
                assert 'target' not in path.parts and not path.is_symlink()
                original = path.relative_to(root).as_posix()
                bindings[original] = original
    unmapped = {}
    for name in ('main.rs', 'lib.rs', 'owned.rs'):
        unmapped['adapter/src/'+name] = (local/'adapter/src'/name).read_bytes()
    for name in ('Cargo.toml', 'Cargo.lock'):
        unmapped[name] = (local/name).read_bytes()
    unmapped['adapter/Cargo.toml'] = (local/'adapter/Cargo.toml').read_bytes()
    unmapped['adapter/build.rs'] = (local/'adapter/build.rs').read_bytes()
    # Freeze the exact producer input scripts too; no output/index self hash.
    for name in ('freeze_source.py', 'cohort_metadata.py'):
        unmapped[name] = (local/name).read_bytes()
    for name in ('build_client.py', 'fixture.py', 'run_fixture.py'):
        body = (local/'control'/name).read_bytes()
        if args.provider_inventory_sha is not None:
            assert re.fullmatch('[a-f0-9]{64}', args.provider_inventory_sha)
            assert args.provider_inventory_sha == provider_inventory_fact['sha256']
            body = body.replace(b'PENDING_FINAL_PROVIDER_SOURCE', args.provider_inventory_sha.encode())
            assert args.account_source_sha == fact(root/'crates/prisena-core/src/hdfs_account.rs')[1]['sha256']
            body = body.replace(b'PENDING_FINAL_ACCOUNT_SOURCE', args.account_source_sha.encode())
        unmapped['control/'+name] = body
    if args.provider_inventory_sha is not None:
        assert args.references is not None, 'approved freeze needs fresh selected metadata'
        selected_report = json.loads((args.references/'selected-tree-comparison.json').read_text())
        assert all(value['providerPackageFeatureTreeIdentical'] is True for value in selected_report['targets'].values()), 'provider selected feature difference is not approved'
    if args.references is not None:
        metadata = json.loads((args.references/'lock-comparison.json').read_text())
        assert metadata['applicationProductionCommit'] == args.production_commit
        assert metadata['applicationLockSha256'] == fact(root/'Cargo.lock')[1]['sha256']
        assert metadata['normalLockSha256'] == fact(local/'Cargo.lock')[1]['sha256']
        assert metadata['providerInventorySha256'] == provider_inventory_fact['sha256']
        assert metadata['accountSourceSha256'] == fact(root/'crates/prisena-core/src/hdfs_account.rs')[1]['sha256']
        assert metadata['applicationManifestSha256'] == fact(root/'Cargo.toml')[1]['sha256']
        assert metadata['normalManifestSha256'] == fact(local/'Cargo.toml')[1]['sha256']
        assert metadata['normalAdapterManifestSha256'] == fact(local/'adapter/Cargo.toml')[1]['sha256']
        for path in sorted(args.references.iterdir()):
            assert path.is_file() and not path.is_symlink() and path.suffix in ('.txt', '.json')
            unmapped['application-reference/'+path.name] = path.read_bytes()
    for name in ('pre-alignment-selected-tree-comparison.json', 'pre-alignment-observation.json'):
        unmapped['application-reference/'+name] = (local/'history'/name).read_bytes()
    bindings_document = {'schema': 'prisena-app-auth-nn-directory-normal-root-bindings-v1',
                         'bindings': dict(sorted(bindings.items()))}
    unmapped['application-reference/source-bindings.json'] = (
        json.dumps(bindings_document, indent=2, sort_keys=True)+'\n').encode()
    app_lock_body, app_lock_fact = fact(root/'Cargo.lock')
    provenance = {
        'schema': 'prisena-app-auth-nn-directory-normal-provenance-v1',
        'applicationProductionCommit': args.production_commit,
        'callerClassificationRevision': 'b',
        'selectedCallerKerberosOwnedCharged': True,
        'completeNativeKerberosClassificationAcceptance': False,
        'priorMacosCompleteWorkingProofInherited': False,
        'classificationScope': 'Selected Rust config/control/IO/keytab/reply owners, socket Rust owner, whole mixed root future and dedicated KdcAllowance; wider NN control/frame/scratch and native backing remain separate qualification gates',
        'unchangedPolicyCaps': {'kerberosBytes': 16*1024*1024, 'operationBytes': 128*1024*1024, 'aggregateBytes': 256*1024*1024},
        'preservedHistoricalDirectorySourceIndexSha256': '295b6e305e7910b0788ea5d533d8cd372ec1521e85e6808783b58079da9391c3',
        'sourceOnlyNoRuntime': True, 'newControlsExecuted': False,
        'producerInputs': {name: fact(local/name)[1] for name in ('freeze_source.py', 'cohort_metadata.py')},
        'selectedScope': 'Core account funding edges + NN + auth + mapped storage, not full app or Worker artifact',
        'hostProcMacroAlignment': {
            'existingRootRegistryPackage': 'syn 2.0.119',
            'buildFeatures': ['fold', 'visit'],
            'purpose': 'Match existing Core host proc-macro cohort only; no crypto runtime feature or full app linkage claim',
            'emptyBuildScript': fact(local/'adapter/build.rs')[1],
            'rootManifestOrLockChanged': False,
            'firstCoreComparisonExitCode': 2,
            'firstCoreComparison': fact(local/'history/pre-alignment-selected-tree-comparison.json')[1],
            'comparisonNowStoresCompleteNoDedupeSelectedTreesAndProviderBranches': True,
            'sourceByteLimitRaised': False,
        },
        'providerInventorySha256': provider_inventory_fact['sha256'],
        'providerControllersBound': args.provider_inventory_sha is not None,
        'freshSelectedMetadataIncluded': args.references is not None,
        'applicationRootLockSha256': app_lock_fact['sha256'],
        'upstreamTestsPreservedOpaqueOnly': True,
        'methodPair': ['getFileInfo', 'getListing'],
        'checkMakesApplicationRpc': False,
        'actualNnAndCoreAccountBound': True,
        'actualMappedStorageForKeytabAndKdcReplies': True,
        'accountSourceSha256': fact(root/'crates/prisena-core/src/hdfs_account.rs')[1]['sha256'],
        'singleNnDirectoryComponentOnly': True,
        'historicalSourceIndexSha256': fact(historical/'source-index.json')[1]['sha256'],
        'excludedScope': ['native vault import GUI', 'full app build identity/cohort',
            'Host/Reader confinement', 'macOS HDFS runtime', 'application Open Preview SQL',
            'production account-zero', 'allocator/RSS bound',
            'abnormal/fault/replay/tamper/stress/sanitizer'],
    }
    unmapped['application-reference/provenance.json'] = (
        json.dumps(provenance, indent=2, sort_keys=True)+'\n').encode()
    files = {}
    for alias, original in sorted(bindings.items()):
        body, files[alias] = fact(root/original)
        committed = subprocess.check_output(['git', 'cat-file', 'blob', args.production_commit + ':' + original], cwd=root)
        assert body == committed, 'selected root source must equal committed production bytes'
    for alias, body in sorted(unmapped.items()):
        dest = package/'inputs/unmapped'/alias
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(body)
        dest.chmod(0o644)
        files[alias] = fact(dest)[1]
    total = sum(f['bytes'] for f in files.values())
    assert 180 <= len(files) <= 256 and total <= 8*1024*1024
    index = {'schema':'prisena-app-auth-nn-directory-normal-source-v1',
             'sourceOnlyNoRuntime':True, 'files':dict(sorted(files.items()))}
    (package/'source-index.json').write_text(json.dumps(index,indent=2,sort_keys=True)+'\n')
    (package/'source-index.json').chmod(0o644)
    index_hash = fact(package/'source-index.json')[1]['sha256']
    assembler=(historical/'assemble.py').read_text()
    assembler=assembler.replace('eb79e5ba4ad496b4204f00edbc87e541cba76731b629fedd18c78cd1dfff410c',index_hash)
    assembler=assembler.replace('prisena-app-auth-file-normal','prisena-app-auth-nn-directory-normal')
    assembler=assembler.replace('prisena-app-file-source-','prisena-app-nn-source-')
    assembler=assembler.replace('len(files) == 227',f'len(files) == {len(files)}')
    assembler=assembler.replace('len(bindings) == 202',f'len(bindings) == {len(bindings)}')
    assembler=assembler.replace('len(unmapped) == 25',f'len(unmapped) == {len(unmapped)}')
    assembler=assembler.replace("'inputFiles': 227",f"'inputFiles': {len(files)}")
    assembler=assembler.replace("'repositoryBindings': 202",f"'repositoryBindings': {len(bindings)}")
    assembler=assembler.replace("'storedUnmappedInputs': 25",f"'storedUnmappedInputs': {len(unmapped)}")
    (package/'assemble.py').write_text(assembler)
    (package/'assemble.py').chmod(0o644)
    result={'schema':'prisena-app-auth-nn-directory-normal-source-freeze-v1',
            'sourceIndexSha256':index_hash, 'inputFiles':len(files),
            'repositoryBindings':len(bindings),'storedUnmappedInputs':len(unmapped),
            'inputBytes':total,'sourceOnlyNoRuntime':True,
            'applicationProductionCommit':args.production_commit,
            'callerClassificationRevision':'b',
            'completeNativeKerberosClassificationAcceptance':False,
            'priorMacosCompleteWorkingProofInherited':False,
            'providerControllersBound':args.provider_inventory_sha is not None,
            'providerInventorySha256':provider_inventory_fact['sha256']}
    (package/'freeze-result.json').write_text(json.dumps(result,indent=2,sort_keys=True)+'\n')
    print(json.dumps(result,sort_keys=True))


if __name__=='__main__':
    main()
