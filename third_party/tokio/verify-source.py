#!/usr/bin/env python3
from source_policy import *
assert sha((ROOT/"upstream/tokio-1.53.1.crate").read_bytes())==ARCHIVE_SHA
original=originals();inventory=json.loads((ROOT/"upstream/inventory.json").read_text());assert len(original)==563
assert inventory["archiveSha256"]==ARCHIVE_SHA
expected={item["path"]:item for item in inventory["inventory"]};assert set(original)==set(expected)
for path,(mode,data) in original.items():
 item=expected[path];assert mode==int(item["mode"],8) and len(data)==item["bytes"] and sha(data)==item["sha256"],path
 target=ROOT/path;assert not target.is_symlink() and stat.S_IMODE(target.stat().st_mode)==mode,path
 if path not in PATCHED:assert target.read_bytes()==data,path
assert (ROOT/"native-current.patch").read_text()==exact_delta(original)
record=json.loads((ROOT/"source-inventory.json").read_text());assert record["upstreamArchiveSha256"]==ARCHIVE_SHA
assert maintained()==record["maintained"],"maintained inventory drift/unexpected files"
print("tokio1.53.1 complete563-file archive/modes/exactpatch/inventory verified; no source/caller/nativequalification")
