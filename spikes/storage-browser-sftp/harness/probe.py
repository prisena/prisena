"""Server-side observations inside the container (run as root).

Default: sftp-server processes with their open descriptors (all, under /data,
and directories under /data), hostile fixture processes and sshd-session
process count. `--readdir PATH`: readdir(3)-only entry count (no lstat).
"""

import json
import os
import re
import sys


def processes():
    for pid in os.listdir("/proc"):
        if not pid.isdigit():
            continue
        try:
            with open(f"/proc/{pid}/cmdline", "rb") as f:
                cmd = [c.decode(errors="replace") for c in f.read().split(b"\0") if c]
        except OSError:
            continue
        yield int(pid), cmd


def descriptors(pid):
    res = {"fds": 0, "dataFds": 0, "dataDirFds": 0, "unreadableFds": 0, "otherTargets": []}
    try:
        names = os.listdir(f"/proc/{pid}/fd")
    except OSError:
        return res
    for fd in names:
        res["fds"] += 1
        try:
            target = os.readlink(f"/proc/{pid}/fd/{fd}")
        except OSError:
            res["unreadableFds"] += 1
            continue
        if not target.startswith(("/data", "pipe:", "socket:", "/dev/null")):
            res["otherTargets"].append(target[:60])
        if target.startswith("/data"):
            res["dataFds"] += 1
            if os.path.isdir(target):
                res["dataDirFds"] += 1
    return res


def layout_counts(lines):
    # OpenSSH emits both a dispatch and a reply with "request <id>:".
    # Count request identities within their server process/session, not lines.
    generations = {}
    requests = set()
    opened = closed = 0
    for line in lines:
        request = re.search(r"request ([0-9]+):", line)
        process = re.search(r"sftp-server\[([0-9]+)\]", line)
        if process is None:
            if request is not None:
                raise ValueError("request log has no server identity")
            continue
        pid = process.group(1)
        if "session opened for local user" in line:
            opened += 1
            generations[pid] = generations.get(pid, 0) + 1
        if "session closed for local user" in line:
            closed += 1
        if request is not None:
            requests.add((pid, generations.get(pid, 0), request.group(1)))
    return {"requests": len(requests), "sessions": opened, "closedSessions": closed}


def main(argv):
    if "--layout-requests" in argv:
        # DEBUG3 is opt-in for this small cohort. Export counts only, never
        # raw logs, user names, paths, host keys or authentication material.
        with open("/var/log/messages", encoding="utf-8", errors="replace") as stream:
            lines = list(stream)
        print(json.dumps(layout_counts(lines)))
        return
    if "--readdir" in argv:
        path = argv[argv.index("--readdir") + 1]
        print(json.dumps({"path": path, "readdirEntries": len(os.listdir(path.encode()))}))
        return
    servers, evil, sessions = [], [], 0
    for pid, cmd in processes():
        joined = " ".join(cmd)
        if "evil_sftp.py" in joined:
            evil.append({"pid": pid, **descriptors(pid)})
        elif "sftp-server" in joined:
            servers.append({"pid": pid, **descriptors(pid)})
        elif cmd and "sshd-session" in cmd[0]:
            sessions += 1
    print(json.dumps({"sftpServers": servers, "evilServers": evil, "sshdSessionProcesses": sessions}))


if __name__ == "__main__":
    main(sys.argv[1:])
