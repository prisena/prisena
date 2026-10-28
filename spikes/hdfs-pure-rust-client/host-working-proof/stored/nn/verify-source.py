#!/usr/bin/env python3
"""Hash-only frozen-candidate/input verification; no protocol or credentials."""
import hashlib
import json
import stat
from pathlib import Path

ROOT = Path(__file__).resolve().parent
inventory = json.loads((ROOT / "source-inventory.json").read_text())
expected = {entry["path"]: entry for entry in inventory["files"]}
actual = {str(path.relative_to(ROOT)) for path in ROOT.rglob("*")
          if path.is_file() and path != ROOT / "source-inventory.json"}
if actual != set(expected):
    raise SystemExit("candidate file set changed")
for name, entry in expected.items():
    path = ROOT / name
    if path.is_symlink() or format(stat.S_IMODE(path.stat().st_mode), "04o") != entry["mode"]:
        raise SystemExit("candidate mode/owner changed: " + name)
    raw = path.read_bytes()
    if len(raw) != entry["bytes"] or hashlib.sha256(raw).hexdigest() != entry["sha256"]:
        raise SystemExit("candidate bytes changed: " + name)
provenance = json.loads((ROOT / "source-provenance.json").read_text())
inputs = (provenance["controlledProvider"]["identities"]
          + provenance["contractInputs"]
          + provenance["normalProductionReferences"]
          + provenance["officialHadoop"]["schemas"]
          + provenance["officialHadoop"]["selectedImplementationInputs"])
for entry in inputs:
    raw = Path(entry["path"]).read_bytes()
    if len(raw) != entry["bytes"] or hashlib.sha256(raw).hexdigest() != entry["sha256"]:
        raise SystemExit("frozen input changed: " + entry["path"])
print("frozen NN candidate and selected input hashes verified")
