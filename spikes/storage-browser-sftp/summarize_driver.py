"""Print the formal Driver harness results (WP10a) compactly.

Usage: python3 -I summarize_driver.py [results/driver]
Reads only the JSON this harness wrote; no network or container access.
Exits 1 when any scenario's result records a failed semantic check.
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
        f"refused={stats.get('cleanupRefused')} short={stats.get('cleanupShort')}"
    )


def cost_line(outcome):
    cost = (outcome.get("settlement") or {}).get("cost") or {}
    engine = (outcome.get("stats") or {}).get("engine") or {}
    return (
        f"cost: logical={cost.get('logicalRequests')} readAhead={cost.get('readAhead')} "
        f"late={cost.get('lateBytes')} cleanupCalls={cost.get('cleanupCalls')} "
        f"cleanupBytes={cost.get('cleanupBytes')} sourceBytes={cost.get('sourceBytes')}; "
        f"engine requests={engine.get('requests')} replies={engine.get('replies')} "
        f"stderr={engine.get('stderrBytes')}"
    )


failed = []
for path in sorted(root.glob("*.json")):
    data = json.loads(path.read_text())
    if not isinstance(data, dict):
        continue
    # A scenario result: written by driver_result.py, with its process record.
    if "process" in data or "scenario" in data or "error" in data:
        process = data.get("process") or {}
        reasons = []
        if data.get("error"):
            reasons.append(data["error"])
        if process.get("exit") != 0:
            reasons.append(f"process exit {process.get('exit')}")
        if process.get("testResult") != "ok":
            reasons.append(f"test result {process.get('testResult')}")
        if data.get("passed") is not True:
            reasons.append("not passed")
        if data.get("failedChecks"):
            reasons.append(f"failed checks {data['failedChecks']}")
        if any(not check.get("ok") for check in data.get("checks", [])):
            reasons.append("a check failed")
        if reasons:
            failed.append((path.stem, reasons))
    checks = data.get("checks")
    if checks:
        print(f"{path.stem}: {sum(1 for c in checks if c['ok'])}/{len(checks)} checks passed")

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
    decode = result.get("stoppedKeyDecryption")
    if decode:
        print(f"  stopped key decryption (128 rounds): {decode['terminal']} {decode['settlement']['resources']} "
              f"settle={round(decode['settleMs'])}ms remainder={decode['remainder']}")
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

print("list: dir | ra | entries | setHash | pass s | first ms | maxRSS MiB | maxWindow | srv procs/fds after | tasks after")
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
            f"{mib(listing['process']['maxRssBytes'])} | {outcome['stats']['maxWindow']} | "
            f"{server['sftpServerProcesses']}/{server['dataFds']} | {result['clientAfter']['tokioAliveTasks']}"
        )
        print(f"    {cost_line(outcome)}")

for user in ("evilbig", "evilcount", "evilhandle", "evilorder", "evilskew"):
    evil = load(f"evil-{user}")
    if evil and "result" in evil:
        outcome = evil["result"]["outcome"]
        stats = outcome["stats"]
        print(f"evil {user}: {outcome_line(outcome)} eofBeforeEarlier={stats['eofBeforeEarlierReply']} "
              f"maxWindow={stats['maxWindow']} maxOutOfOrder={stats['maxOutOfOrder']} maxHeld={stats['maxHeldBytes']} "
              f"networkIn={stats['networkBytesIn']} elapsed={round(evil['result']['elapsedMs'])}ms "
              f"names={[n['name'] for n in (outcome.get('names') or [])][:6]} maxRSS={mib(evil['process']['maxRssBytes'])} MiB")

for mode in ("slow", "exhausted", "stalled", "tight-bytes", "tight-deadline"):
    cancel = load(f"cancel-{mode}")
    if cancel and "result" in cancel:
        result = cancel["result"]
        outcome = result["outcome"]
        stats = outcome["stats"]
        print(f"cancel {mode}: {outcome_line(outcome)}")
        print(f"   stopAt={outcome['stopRequestedMs'] and round(outcome['stopRequestedMs'])}ms settle={round(outcome['settleMs'])}ms "
              f"stoppedWithInflight={stats['stoppedWithInflight']} late={stats['lateReplies']} abandoned={stats['abandonedRequests']} "
              f"retired={stats['retired']} disconnect={stats['disconnectSent']} remainder={outcome['remainder']}")
        print(f"   {cost_line(outcome)} authorityCleanup={outcome['authorityCleanupCost']}")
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

if failed:
    print("FAILED:", failed)
    sys.exit(1)
