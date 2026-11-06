#!/usr/bin/env python3
"""Primary Tonic exact dependency cohort only; never native qualification."""
import argparse,tomllib
from pathlib import Path
EXTRAS={('quickcheck','1.1.0','registry+https://github.com/rust-lang/crates.io-index','95c589f335db0f6aaa168a7cd27b1fc6920f5e1470c804f814d9cd6e62a0f70b'),('quickcheck_macros','1.2.0','registry+https://github.com/rust-lang/crates.io-index','a9a28b8493dd664c8b171dd944da82d933f7d456b829bfb236738e1fe06c5ba4')}
def identity(p):return p['name'],p['version'],p.get('source'),p.get('checksum')
def main():
 parser=argparse.ArgumentParser();parser.add_argument('--application-lock',required=True);args=parser.parse_args()
 approved={identity(p) for p in tomllib.loads(Path(args.application_lock).read_text())['package']}
 packages=tomllib.loads((Path(__file__).parent/'source-tests/Cargo.lock').read_text())['package'];extra=0;count=0
 for p in packages:
  if p['name']=='prisena-tonic-source-checks':assert p['version']=='0.14.6';continue
  actual=identity(p)
  if actual in EXTRAS:extra+=1;continue
  assert actual in approved,f'not exact selected application dependency: {actual}'
  count+=1
 assert extra==2,'exactly both original upstream test-only additions required'
 print(f'{count} application source/version/checksum selections plus two original test-only packages; no feature/artifact/caller/native qualification')
if __name__=='__main__':main()
