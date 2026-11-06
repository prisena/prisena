from source_policy import *
(ROOT/"native-cancellation.patch").write_text(exact_delta(originals()))
(ROOT/"source-inventory.json").write_text(json.dumps({"upstreamArchiveSha256":ARCHIVE_SHA,"maintained":maintained()},indent=2)+"\n")
