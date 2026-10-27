#!/usr/bin/env python3
"""Inspect already-built Mach-O metadata; never execute credential/GSS APIs."""
import hashlib
import json
import pathlib
import subprocess
import sys

LIBRARIES = ('libgssapi_krb5.2.2.dylib', 'libkrb5.3.3.dylib',
             'libk5crypto.3.1.dylib', 'libkrb5support.1.1.dylib', 'libcom_err.3.0.dylib')
FORBIDDEN = ('Kerberos.framework', 'GSS.framework', 'Heimdal.framework')

def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def inspect(prefix):
    result, failures = {}, []
    for name in LIBRARIES:
        path = prefix / 'lib' / name
        links = subprocess.run(['otool', '-L', str(path)], check=True,
                               capture_output=True, text=True).stdout
        symbols = subprocess.run(['nm', '-m', str(path)], check=True,
                                 capture_output=True, text=True).stdout
        native_imports = [line for line in symbols.splitlines()
                          if '(from Kerberos)' in line or 'external _cc_initialize (from ' in line]
        if any(value in links for value in FORBIDDEN) or native_imports:
            failures.append(name + ': native Kerberos/cache dependency retained')
        result[name] = {'sha256': sha(path), 'linkedLibraries': links.splitlines(),
                        'nativeCacheImports': native_imports}
    return {'artifacts': result, 'failures': failures}

def main():
    prefix, output = map(pathlib.Path, sys.argv[1:])
    result = inspect(prefix.resolve())
    output.write_text(json.dumps(result, indent=2) + '\n')
    print(json.dumps({'metadata': str(output), 'failures': result['failures']}))
    return 2 if result['failures'] else 0

if __name__ == '__main__':
    raise SystemExit(main())
