#!/usr/bin/env python3
"""Compare locked package identities and selected provider features; no builds/run."""
import argparse
import difflib
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tomllib


def sha(body):
    return hashlib.sha256(body).hexdigest()


def provider_tree(raw):
    lines = raw.splitlines()
    for ordinal, line in enumerate(lines):
        match = re.fullmatch(r'(\d+)krb5 v1\.0\.0(?: \([^\n]*\))? \[(.*)\](?: \(\*\))?', line)
        if match:
            depth = int(match[1])
            selected = [line]
            for child in lines[ordinal+1:]:
                node = re.match(r'(\d+)', child)
                if not node or int(node[1]) <= depth:
                    break
                selected.append(child)
            return '\n'.join(re.sub(r'^\d+', lambda m: str(int(m[0])-depth),
                                    re.sub(r' \(/[^)]*\)', '', value))
                             for value in selected)+'\n'
    raise RuntimeError('provider-subtree-not-found')


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repository',required=True,type=Path)
    parser.add_argument('--source',required=True,type=Path)
    parser.add_argument('--cargo-home',required=True,type=Path)
    parser.add_argument('--output',required=True,type=Path)
    parser.add_argument('--production-commit',required=True)
    args=parser.parse_args()
    repo=args.repository.resolve(strict=True)
    assert re.fullmatch('[a-f0-9]{40}',args.production_commit)
    assert subprocess.check_output(['git','rev-parse','HEAD'],cwd=repo).decode('ascii').strip()==args.production_commit
    source=args.source.resolve(strict=True)
    output=args.output
    output.mkdir(mode=0o700,exist_ok=False)
    root_before=(repo/'Cargo.lock').read_bytes()
    normal_before=(source/'Cargo.lock').read_bytes()
    actual=tomllib.loads(root_before.decode())['package']
    normal=tomllib.loads(normal_before.decode())['package']
    identity=lambda p:(p['name'],p['version'],p.get('source'),p.get('checksum'))
    root_ids={identity(p) for p in actual}
    external=[p for p in normal if p.get('source')]
    missing=[identity(p) for p in external if identity(p) not in root_ids]
    assert not missing
    compared={'schema':'prisena-app-auth-nn-directory-normal-lock-comparison-v1',
              'applicationProductionCommit':args.production_commit,
              'callerClassificationRevision':'b',
              'priorMacosCompleteWorkingProofInherited':False,
              'applicationLockSha256':sha(root_before),'normalLockSha256':sha(normal_before),
              'providerInventorySha256':sha((repo/'third_party/krb5/source-inventory.json').read_bytes()),
              'accountSourceSha256':sha((repo/'crates/prisena-core/src/hdfs_account.rs').read_bytes()),
              'applicationManifestSha256':sha((repo/'Cargo.toml').read_bytes()),
              'normalManifestSha256':sha((source/'Cargo.toml').read_bytes()),
              'normalAdapterManifestSha256':sha((source/'adapter/Cargo.toml').read_bytes()),
              'normalPackages':len(normal),'normalRegistryPackages':len(external),
              'allNormalRegistryIdentitiesAndChecksumsInApplication':True,
              'missing':[], 'applicationPackages':len(actual),
              'notFullApplicationFeatureOrBuildCohort':True}
    (output/'lock-comparison.json').write_text(json.dumps(compared,indent=2,sort_keys=True)+'\n')
    env={'PATH':'/Users/xunixhuang/.rustup/toolchains/1.98.1-aarch64-apple-darwin/bin:/usr/bin:/bin',
         'LANG':'C','CARGO_HOME':str(args.cargo_home),'CARGO_NET_OFFLINE':'true',
         'CARGO_INCREMENTAL':'0'}
    results={}
    commands=[]
    for name,target in [('macos','aarch64-apple-darwin'),('linux','aarch64-unknown-linux-gnu')]:
        provider={}
        for side,where,packages in [('application',repo,['prisena-core','prisena-hdfs-auth','prisena-hdfs-nn','prisena-hdfs-file-observation','prisena-hdfs-mapped-storage']),
                                    ('normal',source,['prisena-hdfs-nn-normal-adapter-draft'])]:
            command=['cargo','tree','--locked','--offline','--target',target,'--edges','normal','--prefix','depth','--format','{p} [{f}]','--no-dedupe']
            for package in packages:
                command.extend(['-p',package])
            proc=subprocess.run(command,cwd=where,env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=False)
            assert proc.returncode==0 and len(proc.stdout)<=1024*1024 and len(proc.stderr)<=65536
            raw=proc.stdout.decode()
            (output/f'{side}-{name}-tree.txt').write_text(raw)
            provider[side]=provider_tree(raw)
            (output/f'{side}-{name}-provider-tree.txt').write_text(provider[side])
            commands.append({'side':side,'target':target,'argv':command,'exit':proc.returncode,
                             'treeSha256':sha(proc.stdout)})
        diff=''.join(difflib.unified_diff(provider['application'].splitlines(True),provider['normal'].splitlines(True),
                                        fromfile='application-selected-leaves',tofile='finite-normal-adapter'))
        results[name]={'target':target,'providerPackageFeatureTreeIdentical':not diff,
                       'applicationProviderTreeSha256':sha(provider['application'].encode()),
                       'normalProviderTreeSha256':sha(provider['normal'].encode()),'diff':diff}
    assert root_before==(repo/'Cargo.lock').read_bytes() and normal_before==(source/'Cargo.lock').read_bytes()
    assert subprocess.check_output(['git','rev-parse','HEAD'],cwd=repo).decode('ascii').strip()==args.production_commit
    report={'schema':'prisena-app-auth-nn-directory-normal-selected-tree-v1',
            'scope':'Selected actual application Core account funding edges, NN, auth and mapped-storage leaves versus the finite adapter; not full app/Worker/native artifact qualification.',
            'targets':results,'commands':commands,'buildOrClientExecuted':False,'lockBeforeAfterEqual':True}
    (output/'selected-tree-comparison.json').write_text(json.dumps(report,indent=2,sort_keys=True)+'\n')
    all_identical = all(value['providerPackageFeatureTreeIdentical'] for value in results.values())
    print(json.dumps({'registryPackagesMatched':len(external),'normalPackages':len(normal),
                      'providerFeaturesIdentical':{name:v['providerPackageFeatureTreeIdentical'] for name,v in results.items()},
                      'buildOrClientExecuted':False},sort_keys=True))
    if not all_identical:
        raise SystemExit(2)


if __name__=='__main__':
    main()
