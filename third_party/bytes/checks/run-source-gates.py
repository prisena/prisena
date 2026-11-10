#!/usr/bin/env python3
"""Root-owned, serial offline behavioral source and ordinary compatibility gates."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]

def run(package, target, extra=(), expect_fail=False):
    if shutil.disk_usage(target.parent).free < 15 * 1024**3:
        raise SystemExit('15 GiB free-disk floor: gate refused before Cargo')
    command = ['cargo', '+1.98.1', 'test', '--manifest-path', str(package / 'Cargo.toml'), '--offline', '--locked', '--jobs', '2', '--target-dir', str(target), *extra, '--', '--test-threads=1']
    result = subprocess.run(command, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    print(result.stdout, end='')
    if expect_fail:
        if result.returncode == 0 or 'test result: FAILED' not in result.stdout:
            raise SystemExit('mutation must compile and fail its behavioral test (compile/inventory rejection is insufficient)')
    elif result.returncode:
        raise SystemExit(result.returncode)

def main():
    p = argparse.ArgumentParser()
    p.add_argument('--target-dir', required=True, type=Path)
    p.add_argument('--upstream', action='store_true')
    p.add_argument('--mutations', action='store_true')
    a = p.parse_args()
    if not (a.upstream or a.mutations):
        p.error('select --upstream and/or --mutations')
    target = a.target_dir.resolve()
    target.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='prisena-bytes-source-gates-') as temporary:
        package = Path(temporary) / 'bytes'
        shutil.copytree(ROOT, package, ignore=shutil.ignore_patterns('target', '__pycache__'))
        if a.upstream:
            run(package, target)
            run(package, target, ('--no-default-features',))
        if a.mutations:
            path = package / 'src/bytes_mut.rs'
            original = path.read_text()
            # Move BOTH actual callers' same payer into a closure, invoked by
            # their shared helper only after its real Invoice/Shared/backing.
            before = (
                '        let charge = scope.reserve_optional(&layouts, ipc)?;\n'
                '        Self::native_construct_after_charge(capacity, scope, layouts, charge)'
            )
            after = (
                '        Self::native_construct_after_charge(capacity, scope, layouts, || {\n'
                '            scope.reserve_optional(&layouts, ipc)\n'
                '        })'
            )
            assert original.count(before) == 1
            first = original.replace(before, after, 1)
            before = (
                '        let charge = scope.reserve_source_request(source)?;\n'
                '        Self::native_construct_after_charge(capacity, scope, layouts, charge)'
            )
            after = (
                '        Self::native_construct_after_charge(capacity, scope, layouts, || {\n'
                '            scope.reserve_source_request(source)\n'
                '        })'
            )
            assert first.count(before) == 1
            first = first.replace(before, after, 1)
            before = (
                '        charge: Charge,\n'
                '    ) -> Result<Self, NativeError> {\n'
                '        unsafe {\n'
                '            let invoice = native_alloc::<NativeInvoice>()?;'
            )
            after = before.replace('charge: Charge', 'charge: impl FnOnce() -> Result<Charge, NativeError>')
            assert first.count(before) == 1
            first = first.replace(before, after, 1)
            start = first.index('    fn native_construct_after_charge(')
            end = first.index('    /// Make a separately prepaid copy', start)
            helper = first[start:end]
            anchor = '            invoice.write(NativeInvoice {\n'
            assert helper.count(anchor) == 1
            late = (
                '            // Deliberate behavioral mutant: the SAME actual payer runs only\n'
                '            // AFTER the real Invoice, Shared and complete byte backing exist.\n'
                '            let charge = match charge() {\n'
                '                Ok(charge) => charge,\n'
                '                Err(error) => {\n'
                '                    if capacity != 0 {\n'
                '                        dealloc(backing, layouts[0].layout);\n'
                '                    }\n'
                '                    dealloc(shared.cast(), Layout::new::<Shared>());\n'
                '                    dealloc(invoice.cast(), Layout::new::<NativeInvoice>());\n'
                '                    return Err(error);\n'
                '                }\n'
                '            };\n'
            )
            first = first[:start] + helper.replace(anchor, late + anchor, 1) + first[end:]
            path.write_text(first)
            run(package / 'checks', target, expect_fail=True)
            # Return debt while the real byte backing remains physically live.
            anchor = '    drop(vec); // Frees the actual byte backing before invoice retirement.\n    native_destroy_invoices(native.load(Ordering::Relaxed));'
            assert anchor in original
            second = original.replace(anchor, '    native_destroy_invoices(native.load(Ordering::Relaxed));\n    drop(vec); // Deliberate behavioral mutation: early refund.')
            path.write_text(second)
            run(package / 'checks', target, expect_fail=True)
            path.write_text(original)
    print('requested bytes source gates passed')

if __name__ == '__main__':
    main()
