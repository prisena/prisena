"""Compare two lane-B result directories (one per russh version).

Usage: python3 -I compare_versions.py results/russh-0.64.1 results/russh-0.65.0
Reads only JSON written by this spike; prints one row per observation so a
behavioral difference between the two russh versions is visible at a glance.
"""

import json
import pathlib
import sys


def load(root, name):
    p = pathlib.Path(root) / name
    return json.loads(p.read_text()) if p.exists() else None


def dig(value, *path):
    for key in path:
        if value is None:
            return None
        value = value[key] if isinstance(key, int) else value.get(key)
    return value


def rows(root):
    out = {}
    auth = load(root, "auth.json")
    out["auth first contact"] = dig(auth, "russhFirstContact", "decision")
    out["auth pinned"] = dig(auth, "russhPinned", "decision")
    for cred in dig(auth, "russhCredentials") or []:
        out["auth " + cred["credential"]] = cred["result"]
    out["auth weak endpoint (hardened)"] = dig(auth, "russhWeakServerHardened", "error")
    out["auth decoy agent connections"] = dig(auth, "ambientDecoys", "agentConnectionsDuringRussh")
    host = load(root, "hostkey-change.json")
    out["hostkey after rotation"] = dig(host, "russhAfterRotation", "decision")
    for d in ("d100k", "d1m"):
        for ra in (1, 4, 16):
            listing = load(root, f"list-{d}-mini-ra{ra}.json")
            rep = dig(listing, "engineReport", "report")
            out[f"list {d} ra{ra} entries"] = dig(listing, "tally", "entries")
            out[f"list {d} ra{ra} setHash"] = dig(listing, "tally", "setHash")
            out[f"list {d} ra{ra} wall s"] = round((dig(listing, "wallMs") or 0) / 1000, 2)
            out[f"list {d} ra{ra} maxRSS MiB"] = round((dig(listing, "clientAfter", "maxRssBytes") or 0) / 2**20, 1)
            out[f"list {d} ra{ra} completeness"] = dig(rep, "completenessBasis")
            out[f"list {d} ra{ra} server procs after"] = len(dig(listing, "serverAfterDisconnect", "sftpServers") or [])
    cancel = load(root, "cancel.json")
    out["cancel drained after stop"] = dig(cancel, "explicitCancel", "report", "drainedAfterCancel")
    out["cancel close status"] = dig(cancel, "explicitCancel", "report", "closeStatus")
    out["cancel data fds after"] = dig(cancel, "explicitCancel", "dataFdsAfterCancel")
    out["cancel dropped-future settle"] = dig(cancel, "droppedFuture", "settledHandles")
    out["cancel retire confirmed"] = dig(cancel, "channelRetire", "serverCloseConfirmed")
    channels = load(root, "channels.json")
    out["channels stalled A error"] = dig(channels, "stalledChannelRetire", "channelAError")
    out["channels sibling B lstat"] = dig(channels, "stalledChannelRetire", "siblingBLstatOk")
    out["channels backpressure blocked"] = dig(channels, "sharedSessionBackpressure", "siblingRealpathBlocked")
    out["channels sibling usable after drain"] = dig(channels, "sharedSessionBackpressure", "siblingUsableAfterDrain")
    cleanup = load(root, "cleanup.json")
    out["cleanup EOF-first confirmed"] = dig(cleanup, "retireGracefulEofFirst", "serverCloseConfirmed")
    out["cleanup CLOSE-first confirmed"] = dig(cleanup, "retireClientCloseFirst", "serverCloseConfirmed")
    out["cleanup tasks after disconnect"] = dig(cleanup, "clientAfterDisconnect", "tokioAliveTasks")
    out["cleanup server procs after"] = len(dig(cleanup, "serverAfterDisconnect", "sftpServers") or [])
    for user in ("evilbig", "evilcount", "evilhandle", "evilorder"):
        evil = load(root, f"evil-{user}-mini.json")
        out[f"evil {user} result"] = json.dumps(dig(evil, "outcome", "result"))[:70]
        out[f"evil {user} max alloc KiB"] = round((dig(evil, "rustLargestSingleAllocationBytes") or 0) / 1024)
    return out


left, right = sys.argv[1], sys.argv[2]
a, b = rows(left), rows(right)
width = max(len(k) for k in a)
print(f"{'observation':<{width}} | {pathlib.Path(left).name} | {pathlib.Path(right).name}")
for key in a:
    marker = "" if a[key] == b.get(key) else "  <-- differs"
    print(f"{key:<{width}} | {a[key]} | {b.get(key)}{marker}")
