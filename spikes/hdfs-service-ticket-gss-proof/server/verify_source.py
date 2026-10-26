"""Verify this excluded two-file proof inventory and exact source patch."""
from pathlib import Path
import difflib
import hashlib
import json

root = Path(__file__).resolve().parent
record = json.loads((root / "source-inventory.json").read_text())
patch = ""
expected = set()
for item in record["files"]:
    relative = Path(item["path"])
    expected.add(relative)
    original = (root / "upstream" / relative).read_bytes()
    checked = (root / "src" / relative).read_bytes()
    assert hashlib.sha256(original).hexdigest() == item["upstreamSha256"], relative
    assert hashlib.sha256(checked).hexdigest() == item["checkedSha256"], relative
    patch += "".join(difflib.unified_diff(original.decode().splitlines(True),
                                       checked.decode().splitlines(True),
                                       fromfile="a/" + str(relative), tofile="b/" + str(relative)))
for folder in ["upstream", "src"]:
    assert {p.relative_to(root / folder) for p in (root / folder).rglob("*.java")} == expected
assert patch == (root / "hadoop-3.5.0-gss.patch").read_text()
assert hashlib.sha256(patch.encode()).hexdigest() == record["patchSha256"]
print("Exact two-file source inventory/patch verified; not whole Hadoop adoption.")
