#!/usr/bin/env python3
"""Compile/run actual behavioral mutants with persistent source/artifact provenance.
Coordinator only: invokes Cargo serially, then executes that exact JSON-reported binary.
No source-verifier failure or unrelated compiler failure counts as behavioral RED.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
KINDS = ('before-normal-frame-flush', 'early-transient-retirement')

def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def mutate(dest, kind):
    if kind == KINDS[0]:
        file = dest / 'src/codec/framed_write.rs'
        value = file.read_text()
        start = value.index('    pub(crate) fn poll_native_bootstrap(')
        stop = value.index('    /// Returns `Ready`', start)
        method = value[start:stop]
        assert method.count('        ready!(self.flush(cx))?;') == 1
        changed = method.replace('        ready!(self.flush(cx))?;', '        // mutant: omit prior frame flush', 1)
        value = value[:start] + changed + value[stop:]
        snippet = changed
    else:
        file = dest / 'src/native_bootstrap.rs'
        value = file.read_text()
        start = value.index('    pub unsafe fn from_prepaid_owner')
        stop = value.index('    /// Actual transient value layout', start)
        method = value[start:stop]
        method = method.replace('        Self {', '        let mut wake = Self {', 1)
        old = '            owner: Some(owner),\n            physical_scope: None,\n        }\n    }\n'
        new = '            owner: Some(owner),\n            physical_scope: None,\n        };\n        if let Some(owner) = wake.owner.take() { owner.destroy(); }\n        wake\n    }\n'
        assert old in method
        snippet = method.replace(old, new, 1)
        value = value[:start] + snippet + value[stop:]
    before = sha(file)
    file.write_text(value)
    assert sha(file) != before
    return file, {'mutation': kind, 'sourceFile': str(file), 'beforeSha256': before,
                  'mutatedSha256': sha(file), 'mutatedFunction': snippet}

def run_one(work_root, kind, args):
    area = Path(tempfile.mkdtemp(prefix=kind + '-', dir=work_root))
    dest = area / 'h2'
    shutil.copytree(ROOT, dest, ignore=shutil.ignore_patterns('target', '__pycache__'))
    # The independent harness preserves relative root patches. Its copied
    # source must carry the SAME complete inventoried dependency siblings.
    dependencies = []
    for dependency in ('bytes', 'http', 'tokio', 'tokio-util'):
        original = ROOT.parent / dependency
        copied = area / dependency
        shutil.copytree(original, copied, ignore=shutil.ignore_patterns('target', '__pycache__'))
        inventory = copied / 'source-inventory.json'
        dependencies.append({'name': dependency, 'sourceDirectory': str(original),
                             'copiedDirectory': str(copied),
                             'inventorySha256': sha(inventory)})
        for source in copied.rglob('*'):
            if source.is_file() and (source.suffix == '.rs' or source.name == 'Cargo.toml'):
                os.utime(source, None)
    if kind == 'positive':
        file = dest / 'src/codec/framed_write.rs'
        value = file.read_text()
        start = value.index('    pub(crate) fn poll_native_bootstrap(')
        stop = value.index('    /// Returns `Ready`', start)
        report = {'mutation': 'positive-unmodified-source', 'sourceFile': str(file),
                  'beforeSha256': sha(file), 'mutatedSha256': sha(file),
                  'mutatedFunction': value[start:stop]}
    else:
        file, report = mutate(dest, kind)
    manifest = dest / 'checks/source-tests/Cargo.toml'
    # An outside-package [lib] path with a shared target was observed to reuse
    # a fresh:true binary from a different copied tree. Isolate this PRIMARY
    # crate by case + actual source hash + run identity; dependencies/lock stay
    # byte-identical and are not needlessly rebuilt.
    digest = hashlib.sha256()
    for source in sorted((dest / 'src').rglob('*.rs')):
        digest.update(str(source.relative_to(dest)).encode())
        digest.update(source.read_bytes())
    source_digest = digest.hexdigest()
    run_digest = hashlib.sha256(str(area).encode()).hexdigest()[:8]
    name = 'prisena_h2_' + kind.replace('-', '_') + '_' + source_digest[:12] + '_' + run_digest
    value = manifest.read_text()
    assert '[lib]\n' in value
    prefix, lib = value.split('[lib]\n', 1)
    section, separator, suffix = lib.partition('\n[')
    lines = section.splitlines(keepends=True)
    existing = [i for i, line in enumerate(lines) if line.partition('=')[0].strip() == 'name']
    assert len(existing) <= 1
    if existing:
        lines[existing[0]] = 'name = "' + name + '"\n'
    else:
        lines.insert(0, 'name = "' + name + '"\n')
    manifest.write_text(prefix + '[lib]\n' + ''.join(lines) + separator + suffix)
    report['copiedDependencySources'] = dependencies
    report['uniqueCopiedLibTarget'] = name
    report['entirePrimarySourceSha256'] = source_digest
    # Same-target cross-tree reuse must not trust old copied source mtimes.
    for source in dest.rglob('*'):
        if source.is_file() and (source.suffix == '.rs' or source.name == 'Cargo.toml'):
            os.utime(source, None)
    report['manifest'] = str(manifest)
    report['manifestSha256'] = sha(manifest)
    report_path = area / 'mutant-provenance.json'
    report_path.write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({'mutant': kind, 'retainedDirectory': str(area),
                      'mutatedFile': str(file), 'sha256': sha(file),
                      'function': report['mutatedFunction']}, indent=2), flush=True)
    env = dict(os.environ, CARGO_BUILD_JOBS='2', CARGO_INCREMENTAL='0',
               CARGO_TARGET_DIR=args.target_dir)
    command = ['cargo', '+1.98.1', 'test', '--manifest-path', str(manifest),
               '--offline', '--locked', '--no-run', '--message-format=json-render-diagnostics']
    compiled = subprocess.run(command, env=env, text=True, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, check=False)
    (area / 'compile.jsonl').write_text(compiled.stdout)
    (area / 'compile-stderr.log').write_text(compiled.stderr)
    print(compiled.stderr, end='', flush=True)
    report['compileExitCode'] = compiled.returncode
    report['sourceUnchangedAfterCompile'] = sha(file) == report['mutatedSha256']
    artifacts = []
    for line in compiled.stdout.splitlines():
        try:
            item = json.loads(line)
        except json.JSONDecodeError:
            continue
        if item.get('reason') == 'compiler-artifact' and item.get('executable'):
            artifacts.append(item)
    expected = (dest / 'src/lib.rs').resolve()
    selected = [a for a in artifacts
                if Path(a['target']['src_path']).resolve() == expected
                and a.get('profile', {}).get('test')]
    report['artifacts'] = artifacts
    report_path.write_text(json.dumps(report, indent=2) + '\n')
    assert compiled.returncode == 0, f'{kind}: compile failure is NOT behavioral RED; see {area}'
    assert len(selected) == 1, f'{kind}: no unique exact-source test binary; see {report_path}'
    assert report['sourceUnchangedAfterCompile'], f'{kind}: source changed during compilation'
    assert not selected[0].get('fresh'), f'{kind}: fresh:true is NOT proof of compiling this exact source; see {report_path}' 
    artifact = selected[0]
    executable = Path(artifact['executable'])
    report['selectedSource'] = str(expected)
    report['packageId'] = artifact.get('package_id')
    report['executable'] = str(executable)
    report['executableSha256'] = sha(executable)
    dep_info = executable.with_suffix('.d')
    if dep_info.exists():
        report['depInfo'] = str(dep_info)
        (area / 'rustc-dep-info.txt').write_bytes(dep_info.read_bytes())
    # Execute EXACTLY the no-run JSON artifact. A second Cargo invocation cannot
    # silently choose another package/source executable from the shared target.
    tested = subprocess.run([str(executable), 'native_bootstrap_tests', '--test-threads=1'],
                            env=env, text=True, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE, check=False, timeout=30)
    (area / 'test-stdout.log').write_text(tested.stdout)
    (area / 'test-stderr.log').write_text(tested.stderr)
    print(tested.stdout, end='', flush=True)
    print(tested.stderr, end='', flush=True)
    report['testExitCode'] = tested.returncode
    report['sourceUnchangedAfterRun'] = sha(file) == report['mutatedSha256']
    report['executableUnchangedAfterRun'] = sha(executable) == report['executableSha256']
    report['behaviorallyRejected'] = tested.returncode != 0
    report['expectedBehavior'] = 'GREEN' if kind == 'positive' else 'RED' 
    report_path.write_text(json.dumps(report, indent=2) + '\n')
    assert report['sourceUnchangedAfterRun'] and report['executableUnchangedAfterRun'], f'{kind}: source/artifact race'
    if kind == 'positive':
        assert tested.returncode == 0, f'positive exact-source behavior failed; see {report_path}'
        strict = subprocess.run(['cargo', '+1.98.1', 'clippy', '--manifest-path', str(manifest), '--offline', '--locked', '--lib', '--tests', '--', '-D', 'warnings'],
                                env=dict(env, CLIPPY_CONF_DIR=str(manifest.parent)), text=True,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False)
        (area / 'strict-stdout.log').write_text(strict.stdout)
        (area / 'strict-stderr.log').write_text(strict.stderr)
        print(strict.stderr, end='', flush=True)
        report['strictExitCode'] = strict.returncode
        report_path.write_text(json.dumps(report, indent=2) + '\n')
        assert strict.returncode == 0, f'positive exact-source strict failed; see {report_path}'
    else:
        assert tested.returncode != 0, f'{kind}: actual compiled behavior stayed GREEN; provenance retained at {report_path}'
    return report_path

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--target-dir', required=True)
    parser.add_argument('--work-root', type=Path)
    parser.add_argument('--mutation', choices=KINDS, action='append')
    parser.add_argument('--skip-positive', action='store_true', help='Diagnostic only; full gate includes the fresh positive source control.')
    args = parser.parse_args()
    work_root = args.work_root or Path(tempfile.mkdtemp(prefix='prisena-h2-mutant-origins-'))
    work_root.mkdir(parents=True, exist_ok=True)
    kinds = ([] if args.skip_positive else ['positive']) + list(args.mutation or KINDS)
    result = [str(run_one(work_root, kind, args)) for kind in kinds]
    print(json.dumps({'persistentProvenance': result}, indent=2))

if __name__ == '__main__':
    main()
