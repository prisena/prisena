#!/usr/bin/env python3
from source_policy import *
original=originals()
(ROOT/"native-current.patch").write_text(exact_delta(original))
(ROOT/"source-inventory.json").write_text(json.dumps({"upstreamArchiveSha256":ARCHIVE_SHA,"maintained":maintained()},indent=2)+"\n")
print(f"tokio candidate exactinventory {len(maintained())} files; no Cargo/funding/source/native qualification")
