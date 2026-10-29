"""Print a compact table of the listing measurements in results/.

Usage: python3 -I summarize.py [results-dir]
Reads only the JSON files this spike wrote; no network or container access.
"""

import json
import pathlib
import sys

root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).parent / "results")


def mib(n):
    return f"{(n or 0) / (1 << 20):.1f}"


rows = []
for p in sorted(root.glob("list-*.json")):
    d = json.loads(p.read_text())
    rep = d["engineReport"].get("report", {})
    first = rep.get("firstBatchMs") or rep.get("firstEntryMs")
    srv = d["serverAfterDisconnect"]
    rows.append(
        (
            d["dir"].rsplit("/", 1)[-1],
            d["engine"],
            d["readahead"] if d["engine"] in ("mini", "russh-sftp") else 1,
            d["tally"]["entries"],
            d["tally"]["setHash"],
            f"{d['wallMs'] / 1000:.2f}",
            f"{first:.1f}" if first else "-",
            mib(d["clientAfter"]["maxRssBytes"]),
            mib(d["clientAfter"]["rustAlloc"]["peakLiveBytes"]),
            mib(d["clientAfter"]["rustAlloc"]["maxSingleRequestBytes"]),
            len(srv["sftpServers"]),
            sum(s["dataFds"] for s in srv["sftpServers"]),
            d["clientAfter"]["tokioAliveTasks"],
        )
    )
hdr = ("dir", "engine", "ra", "entries", "setHash", "wall s", "first ms", "maxRSS MiB", "rust peak MiB", "max alloc MiB", "srv procs", "srv data fds", "tasks")
print(" | ".join(hdr))
for r in rows:
    print(" | ".join(str(x) for x in r))
