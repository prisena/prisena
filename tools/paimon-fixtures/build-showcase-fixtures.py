#!/usr/bin/env python3
"""Build small tracked Paimon tables selected specifically for UI inspection.

The reference-written corpus already covers the product's current semantic
surfaces.  The one shape it cannot expose through today's latest-only Open is a
non-empty historical deletion-vector declaration: ``pk_dv`` has one at
Snapshots 4 and 5, while its head Snapshot 8 deliberately declares an empty
range list.

This script derives ``showcase_pk_dv`` from the reviewed ``pk_dv`` table.  It
copies the complete table, removes only later Snapshot JSON files 6 through 8,
and changes the ordinary ``snapshot/LATEST`` hint from 8 to 5.  No Manifest,
Index Manifest, data file, or index payload is rewritten.  The result is a
valid read-only table whose bound Revision makes the already-reference-written
non-empty DV evidence reachable in the current UI.

Regenerate this directory; never hand-edit its copied binary artifacts.
"""

from __future__ import annotations

import json
import shutil
from pathlib import Path


REPOSITORY_ROOT = Path(__file__).resolve().parents[2]
FIXTURE_ROOT = REPOSITORY_ROOT / "test-data" / "paimon"
SOURCE = FIXTURE_ROOT / "pk_dv"
DESTINATION = FIXTURE_ROOT / "showcase_pk_dv"
SELECTED_SNAPSHOT = 5
REMOVED_SNAPSHOTS = range(6, 9)


def main() -> None:
    source_latest = (SOURCE / "snapshot" / "LATEST").read_text(encoding="utf-8")
    if source_latest != "8":
        raise RuntimeError(f"pk_dv LATEST must remain 8, got {source_latest!r}")

    snapshot = json.loads(
        (SOURCE / "snapshot" / f"snapshot-{SELECTED_SNAPSHOT}").read_text(
            encoding="utf-8"
        )
    )
    if snapshot.get("id") != SELECTED_SNAPSHOT:
        raise RuntimeError("pk_dv snapshot-5 does not declare id 5")
    index_manifest = snapshot.get("indexManifest")
    if not isinstance(index_manifest, str) or not index_manifest:
        raise RuntimeError("pk_dv snapshot-5 must reference one Index Manifest")
    if not (SOURCE / "manifest" / index_manifest).is_file():
        raise RuntimeError("pk_dv snapshot-5 Index Manifest is absent")

    if DESTINATION.exists():
        shutil.rmtree(DESTINATION)
    shutil.copytree(SOURCE, DESTINATION)
    for snapshot_id in REMOVED_SNAPSHOTS:
        (DESTINATION / "snapshot" / f"snapshot-{snapshot_id}").unlink()
    (DESTINATION / "snapshot" / "LATEST").write_text(
        str(SELECTED_SNAPSHOT), encoding="utf-8"
    )

    if (DESTINATION / "snapshot" / "LATEST").read_text(encoding="utf-8") != "5":
        raise RuntimeError("showcase_pk_dv did not select Snapshot 5")
    if any(
        (DESTINATION / "snapshot" / f"snapshot-{snapshot_id}").exists()
        for snapshot_id in REMOVED_SNAPSHOTS
    ):
        raise RuntimeError("showcase_pk_dv retained a Snapshot later than 5")

    print(
        "built test-data/paimon/showcase_pk_dv from pk_dv at Snapshot 5",
        flush=True,
    )


if __name__ == "__main__":
    main()
