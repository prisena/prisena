#!/usr/bin/env python3
import argparse,tomllib
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument("--application-lock",required=True);a=p.parse_args()
root=Path(__file__).resolve().parent
application=tomllib.loads(Path(a.application_lock).read_text())["package"]
allowed={(x["name"],x["version"],x.get("checksum")) for x in application if x.get("source","").startswith("registry+")}
actual=tomllib.loads((root/"Cargo.lock").read_text())["package"]
checked=0
for package in actual:
 if not package.get("source","").startswith("registry+"):continue
 assert (package["name"],package["version"],package.get("checksum")) in allowed,package
 checked+=1
print(f"{checked} exact application registry packages; no native/source qualification")
