"""Print the formal Driver harness results (WP10a) compactly.

Usage: python3 -I summarize_driver.py [results/driver]
Reads only the JSON this harness wrote; no network or container access.
"""

import json
import pathlib
import sys

root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else pathlib.Path(__file__).parent / "results" / "driver")


def load(name):
    path = root / f"{name}.json"
    return json.loads(path.read_text()) if path.exists() else None


def mib(value):
    return f"{(value or 0) / (1 << 20):.1f}"


def code(failure):
    return None if not failure else failure["code"] + (f"/{failure['limitingAxis']}" if failure.get("limitingAxis") else "")


def outcome_line(outcome):
    stats = outcome.get("stats") or {}
    settlement = outcome.get("settlement") or {}
    end = outcome.get("end") or {}
    return (
        f"terminal={outcome.get('terminal')} failure={code(outcome.get('failure'))} "
        f"entries={(outcome.get('tally') or {}).get('entries')} basis={end.get('basis')} "
        f"completed={end.get('completedBasis')} resources={settlement.get('resources')} "
        f"live={settlement.get('live')} close={stats.get('closeStatus')} "
        f"refused={stats.get('cleanupRefused')}"
    )


baseline = load("baseline")
if baseline:
    print("baseline: same test binary, no SFTP work, maxRSS", mib(baseline["process"]["maxRssBytes"]), "MiB")

auth = load("auth")
if auth and "result" in auth:
    result = auth["result"]
    first = result["firstContact"]
    print("auth: first contact", first["decision"], first["observedAlgorithm"],
          "out-of-band match", first["observedFingerprintMatchesOutOfBand"])
    for case in result["credentials"]:
        print(f"  {case['credential']:<42} {case['terminal']:<14} {code(case['failure'])} connections={case['connections']}")
    for name, endpoint in result["endpoints"].items():
        print(f"  endpoint {name:<34} {endpoint['terminal']:<14} {code(endpoint['failure'])} hostKeyObserved={endpoint['hostKeyObserved']}")
    print("  decoys", result["ambientDecoys"])

behaviors = load("behaviors")
if behaviors and "result" in behaviors:
    result = behaviors["result"]
    for name, listing in result["listings"].items():
        truth = (listing["groundTruthReaddirOnly"] or {}).get("readdirEntries")
        print(f"behaviors {name}: readdir(3)={truth}", outcome_line(listing["outcome"]))
    for case in result["lookups"]:
        findings = case["findings"][0] if case["findings"] else None
        print(f"  probe {case['case']:<32} {json.dumps(findings['finding']) if findings else case['summary']} provesAbsence={findings and findings['provesNameAbsence']}")
    print("  raw-name probes", [f["finding"] for f in result["rawNameProbes"]["findings"]])

print("list: dir | ra | entries | setHash | pass s | first ms | maxRSS MiB | srv procs/fds after | tasks after")
for directory in ("d100k", "d1m"):
    for readahead in (1, 4, 8):
        listing = load(f"list-{directory}-ra{readahead}")
        if not listing or "result" not in listing:
            continue
        result = listing["result"]
        outcome = result["outcome"]
        server = result["serverAfter"]
        print(
            f"  {directory} | {readahead} | {outcome['tally']['entries']} | {outcome['tally']['setHash']} | "
            f"{(outcome['terminalMs'] or 0) / 1000:.2f} | {outcome['firstBatchMs'] and round(outcome['firstBatchMs'], 1)} | "
            f"{mib(listing['process']['maxRssBytes'])} | {server['sftpServerProcesses']}/{server['dataFds']} | "
            f"{result['clientAfter']['tokioAliveTasks']}"
        )

for user in ("evilbig", "evilcount", "evilhandle", "evilorder"):
    evil = load(f"evil-{user}")
    if evil and "result" in evil:
        outcome = evil["result"]["outcome"]
        print(f"evil {user}: {outcome_line(outcome)} eofBeforeEarlier={outcome['stats']['eofBeforeEarlierReply']} "
              f"names={[n['name'] for n in (outcome.get('names') or [])]} maxRSS={mib(evil['process']['maxRssBytes'])} MiB")

for mode in ("slow", "exhausted", "stalled"):
    cancel = load(f"cancel-{mode}")
    if cancel and "result" in cancel:
        result = cancel["result"]
        outcome = result["outcome"]
        stats = outcome["stats"]
        print(f"cancel {mode}: {outcome_line(outcome)}")
        print(f"   stopAt={outcome['stopRequestedMs'] and round(outcome['stopRequestedMs'])}ms settle={round(outcome['settleMs'])}ms "
              f"stoppedWithInflight={stats['stoppedWithInflight']} late={stats['lateReplies']} abandoned={stats['abandonedRequests']} "
              f"retired={stats['retired']} lateBytes={outcome['settlement']['cost']['lateBytes']}")
        print(f"   server afterFinish={result['serverAfterFinish']} afterContinue={result['serverAfterContinue']} afterDisconnect={result['serverAfterDisconnect']}")

cleanup = load("cleanup")
if cleanup and "result" in cleanup:
    result = cleanup["result"]
    print("cleanup: before", result["clientBefore"], result["serverBefore"])
    print("  mid-pass", result["outcome"]["midPass"])
    print("  after", result["clientAfterFinish"], result["serverAfterFinish"], outcome_line(result["outcome"]))

channels = load("channels")
if channels and "result" in channels:
    print("channels:", json.dumps(channels["result"], indent=1)[:2500])

hostkey = load("hostkey-change")
if hostkey and "result" in hostkey:
    print("hostkey-change:", hostkey["result"])
