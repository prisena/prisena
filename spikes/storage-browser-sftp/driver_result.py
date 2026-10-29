"""Merge one formal-Driver harness process into a result JSON (WP10a).

Usage: python3 -I driver_result.py <stdout-log> <stderr-with-time> <exit-code>
Reads the `SFTP-DRIVER-HARNESS ` object the scenario printed (the test
harness may print its own `test … ...` prefix on the same line) and the
process peak from `/usr/bin/time -l` (macOS reports bytes). Writes JSON to
stdout. Reads only files the harness wrote; no network or container access.

Exits 1 (after writing what it found) when the scenario did not pass: a
missing result line, a non-zero process exit, a test runner result other than
`ok`, or a failed semantic check in the scenario's own `checks`.
"""

import json
import re
import sys

MARKER = "SFTP-DRIVER-HARNESS "

log_path, time_path, exit_code = sys.argv[1], sys.argv[2], int(sys.argv[3] or 0)
log = open(log_path, errors="replace").read().splitlines()
stderr = open(time_path, errors="replace").read()

result = None
for line in log:
    at = line.find(MARKER)
    if at >= 0:
        result, _ = json.JSONDecoder().raw_decode(line[at + len(MARKER):])

rss = re.search(r"^\s*(\d+)\s+maximum resident set size", stderr, re.M)
real = re.search(r"^\s*([\d.]+)\s+real", stderr, re.M)
test = "ok" if any("test result: ok" in line for line in log) else "FAILED"
process = {
    "exit": exit_code,
    "testResult": test,
    "maxRssBytes": int(rss.group(1)) if rss else None,
    "wallSeconds": float(real.group(1)) if real else None,
}
if result is None:
    tail = (log + stderr.splitlines())[-40:]
    print(json.dumps({"error": "no harness line", "process": process, "logTail": tail}, indent=2))
    sys.exit(1)

result["process"] = process
failed_checks = [check["check"] for check in result.get("checks", []) if not check.get("ok")]
if failed_checks:
    result["failedChecks"] = failed_checks
print(json.dumps(result, indent=2))
passed = exit_code == 0 and test == "ok" and not failed_checks and result.get("passed", True)
sys.exit(0 if passed else 1)
