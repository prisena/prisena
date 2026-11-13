#!/usr/bin/env python3
"""Dependency identity only, never source/current/native/caller qualification."""
import argparse,tomllib
from pathlib import Path
def main():
 p=argparse.ArgumentParser();p.add_argument('--application-lock',required=True);a=p.parse_args()
 app=tomllib.loads(Path(a.application_lock).read_text());checks=tomllib.loads((Path(__file__).parent/'Cargo.lock').read_text())
 approved={(x['name'],x['version'],x.get('source'),x.get('checksum')) for x in app['package']}
 tested=0
 for x in checks['package']:
  if x['name']=='prisena-h2-bootstrap-checks':continue
  if x['name']=='h2':assert x['version']=='0.4.15' and 'source' not in x;continue
  assert (x['name'],x['version'],x.get('source'),x.get('checksum')) in approved, f'not exact application dependency: {x["name"]} {x["version"]}'
  tested+=1
 print(f'{tested} independent dependency packages match actual application version/source/checksum; no feature/artifact/caller/native qualification')
if __name__=='__main__':main()
