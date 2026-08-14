#!/usr/bin/env python3
"""Run the Open-time Structure Snapshot fixture matrix sequentially."""

from __future__ import annotations

import argparse
import json
import subprocess
from pathlib import Path


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("--fixtures", type=Path, required=True)
    parser.add_argument("--binary", type=Path)
    return parser.parse_args()


def main() -> None:
    args = parse_args()
    repo = Path(__file__).resolve().parents[2]
    binary = args.binary or (
        repo
        / "spikes/open-time-snapshot-measure/target/release/open-time-snapshot-measure"
    )
    fixtures = args.fixtures.resolve()
    cases = [
        ("measure-parquet", "demo", repo / "test-data/prisena-demo.parquet", 10),
        ("measure-parquet", "rows-1", fixtures / "parquet/rows-1.parquet", 20),
        (
            "measure-parquet",
            "row-groups-64",
            fixtures / "parquet/row-groups-64.parquet",
            10,
        ),
        (
            "measure-parquet",
            "row-groups-512",
            fixtures / "parquet/row-groups-512.parquet",
            3,
        ),
        (
            "measure-parquet",
            "columns-64",
            fixtures / "parquet/columns-64.parquet",
            10,
        ),
        (
            "measure-parquet",
            "columns-512",
            fixtures / "parquet/columns-512.parquet",
            3,
        ),
        (
            "measure-parquet",
            "pages-1000",
            fixtures / "parquet/pages-1000.parquet",
            10,
        ),
        (
            "measure-parquet",
            "pages-100000",
            fixtures / "parquet/pages-100000.parquet",
            1,
        ),
        (
            "measure-parquet",
            "malformed-page",
            fixtures / "parquet/malformed-page.parquet",
            10,
        ),
        (
            "measure-paimon",
            "append-only",
            repo / "test-data/paimon/append_only",
            10,
        ),
        ("measure-paimon", "pk-dv", repo / "test-data/paimon/pk_dv", 10),
        (
            "measure-paimon",
            "files-1",
            fixtures / "paimon/files-1",
            20,
        ),
        (
            "measure-paimon",
            "files-100",
            fixtures / "paimon/files-100",
            10,
        ),
        (
            "measure-paimon",
            "files-1000",
            fixtures / "paimon/files-1000",
            3,
        ),
        (
            "measure-paimon",
            "files-5000",
            fixtures / "paimon/files-5000",
            1,
        ),
        (
            "measure-paimon",
            "files-20000",
            fixtures / "paimon/files-20000",
            1,
        ),
        (
            "measure-paimon",
            "missing-child",
            fixtures / "paimon/missing-child",
            10,
        ),
        (
            "measure-paimon",
            "corrupt-child",
            fixtures / "paimon/corrupt-child",
            10,
        ),
        (
            "measure-paimon",
            "manifest-payload-60mib",
            fixtures / "paimon/manifest-payload-60mib",
            1,
        ),
    ]

    reports: list[dict] = []
    for mode, label, path, repeats in cases:
        completed = subprocess.run(
            [str(binary), mode, label, str(path), str(repeats)],
            check=True,
            text=True,
            capture_output=True,
        )
        report = json.loads(completed.stdout)
        reports.append(report)
        print(json.dumps(report, separators=(",", ":")), flush=True)

    print()
    print(
        "| case | total ms | live heap / snapshot | sampled heap peak (whole run) | "
        "Row Groups | chunks | Pages | active files | metadata bytes | logical opens |"
    )
    print("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |")
    for report in reports:
        facts = report["facts"]
        total_ms = report["meanCaptureMs"] + report["meanMaterializeMs"]
        print(
            f"| {report['label']} | {total_ms:.2f} | "
            f"{report['heapRetainedPerSnapshotBytes'] / 1_048_576:.2f} MiB | "
            f"{report['sampledHeapPeakIncrementBytes'] / 1_048_576:.2f} MiB | "
            f"{facts['rowGroups']} | {facts['columnChunks']} | {facts['physicalPages']} | "
            f"{facts['activeDataFiles']} | {facts['metadataEvidenceBytes']} | "
            f"{facts['logicalFileOpens']} |"
        )


if __name__ == "__main__":
    main()
