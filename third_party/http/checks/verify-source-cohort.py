#!/usr/bin/env python3
"""Exact primary HTTP source-test dependencies; never caller/native qualification."""
import argparse,tomllib
from pathlib import Path
EXTRAS={
 ('doc-comment','0.3.4','registry+https://github.com/rust-lang/crates.io-index','780955b8b195a21ab8e4ac6b60dd1dbdcec1dc6c51c0617964b08c81785e12c9'),
 ('quickcheck','1.1.0','registry+https://github.com/rust-lang/crates.io-index','95c589f335db0f6aaa168a7cd27b1fc6920f5e1470c804f814d9cd6e62a0f70b'),
}
def identity(package):return package['name'],package['version'],package.get('source'),package.get('checksum')
def main():
 parser=argparse.ArgumentParser();parser.add_argument('--application-lock',required=True);args=parser.parse_args()
 approved={identity(p) for p in tomllib.loads(Path(args.application_lock).read_text())['package']}
 lock=Path(__file__).parent/'source-tests/Cargo.lock'
 packages=tomllib.loads(lock.read_text())['package'];count=extras=0
 for package in packages:
  if package['name']=='prisena-http-source-checks':continue
  actual=identity(package)
  if actual in EXTRAS:extras+=1;continue
  assert actual in approved,f'not exact application source/version/checksum: {actual}'
  count+=1
 assert extras==2,'both and only the explicit two upstream test additions must be selected'
 print(f'{count} exact application selections plus doc-comment/quickcheck test-only selections; no feature/artifact/caller/native qualification')
if __name__=='__main__':main()
