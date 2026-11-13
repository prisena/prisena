#!/usr/bin/env python3
from source_policy import *
original=originals();assert len(original)==96
assert sha((ROOT/"upstream/tokio-util-0.7.19.crate").read_bytes())==ARCHIVE_SHA
recorded=json.loads((ROOT/"upstream/inventory.json").read_text());assert recorded["archiveSha256"]==ARCHIVE_SHA
entries={e["path"]:e for e in recorded["inventory"]};assert set(entries)==set(original)
for path,(mode,data)in original.items():
 e=entries[path];p=ROOT/path;assert mode==int(e["mode"],8)and len(data)==e["bytes"]and sha(data)==e["sha256"]
 assert stat.S_IMODE(p.stat().st_mode)==mode and not p.is_symlink()
 if path not in PATCHED:assert p.read_bytes()==data,path
assert(ROOT/"native-cancellation.patch").read_text()==exact_delta(original)
assert json.loads((ROOT/"source-inventory.json").read_text())=={"upstreamArchiveSha256":ARCHIVE_SHA,"maintained":maintained()}
print("tokio-util0.7.19 complete96 originalfiles/modes/archive +exact3filepatch+maintainedinventory; no qualification")
