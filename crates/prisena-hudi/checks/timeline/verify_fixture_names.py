#!/usr/bin/env python3
"""Verify source-coded name oracles against the exact official H1 fixtures.

No extraction, network, Rust invocation, table materialization or source writes.
The caller selects a previously inventoried upstream tree.
"""

import argparse
import hashlib
import json
from pathlib import Path
import re
import zipfile


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream-root", type=Path, required=True)
    args = parser.parse_args()
    here = Path(__file__).resolve().parent
    provenance = json.loads((here / "FIXTURE_PROVENANCE.json").read_text())
    rust = (here.parent.parent / "src" / "timeline_fixture_names.rs").read_text()
    observed = []
    for fixture in provenance["fixtures"]:
        source = args.upstream_root / fixture["upstream_path"]
        source_bytes = source.read_bytes()
        digest = hashlib.sha256(source_bytes).hexdigest()
        if digest != fixture["zip_sha256"]:
            raise SystemExit(f"Official fixture hash mismatch: {source}")
        table = source.stem
        prefix = f"{table}/.hoodie/"
        if fixture["timeline_layout"] == 2:
            prefix += "timeline/"
        with zipfile.ZipFile(source) as archive:
            names = sorted(
                member[len(prefix):]
                for member in archive.namelist()
                if member.startswith(prefix)
                and member[len(prefix):]
                and "/" not in member[len(prefix):]
                and member[len(prefix):] != "hoodie.properties"
                and not member[len(prefix):].startswith("._")
            )
        expected = fixture["active_basename_expectations"]
        if names != expected or len(names) != fixture["count"]:
            raise SystemExit(f"Official filename expectation mismatch: {source}")
        symbol = fixture["symbol"]
        match = re.search(
            rf"pub const {re.escape(symbol)}: \[&str; (\d+)\] = \[(.*?)\];",
            rust,
            flags=re.DOTALL,
        )
        if match is None:
            raise SystemExit(f"Missing Rust filename oracle: {symbol}")
        encoded = re.findall(r'"(?:[^"\\]|\\.)*"', match[2])
        if [json.loads(item) for item in encoded] != expected or int(match[1]) != len(expected):
            raise SystemExit(f"Rust filename oracle drift: {symbol}")
        observed.append({"fixture": fixture["upstream_path"], "sha256": digest, "names": len(names)})
    print(json.dumps({"upstream_commit": provenance["upstream_commit"], "verified": observed}, indent=2))


if __name__ == "__main__":
    main()
