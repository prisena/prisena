#!/usr/bin/env python3
"""Re-freeze the exact complete HTTP candidate; does not run a build."""
import importlib.util
import json
from pathlib import Path
import stat
import tarfile

ROOT = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("http_verify", ROOT / "verify-source.py")
verify = importlib.util.module_from_spec(spec)
spec.loader.exec_module(verify)
originals = {}
with tarfile.open(ROOT / "upstream/http-1.4.2.crate") as archive:
    for member in archive.getmembers():
        assert member.isfile()
        originals["/".join(member.name.split("/")[1:])] = archive.extractfile(member).read()
(ROOT / "native-funding.patch").write_bytes(verify.exact_patch(originals))
maintained = {}
for file in sorted(ROOT.rglob("*")):
    relative = file.relative_to(ROOT)
    if not file.is_file() or file.name == "source-inventory.json" or "target" in relative.parts or "__pycache__" in relative.parts:
        continue
    assert not file.is_symlink()
    maintained[str(relative)] = {
        "bytes": file.stat().st_size,
        "mode": oct(stat.S_IMODE(file.stat().st_mode)),
        "sha256": verify.sha(file.read_bytes()),
    }
(ROOT / "source-inventory.json").write_text(json.dumps({
    "package": "http", "version": "1.4.2",
    "upstreamArchiveSha256": verify.ARCHIVE_SHA,
    "originalInventory": "upstream/inventory.json",
    "patch": "native-funding.patch",
    "maintained": maintained,
}, indent=2) + "\n")
verify.main()
