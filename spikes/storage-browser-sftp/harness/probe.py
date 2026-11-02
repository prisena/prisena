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


def main(argv):
    if "--layout-requests" in argv:
        # DEBUG3 is opt-in for this small cohort. Export counts only, never
        # raw logs, user names, paths, host keys or authentication material.
        with open("/var/log/messages", encoding="utf-8", errors="replace") as stream:
            lines = list(stream)
        requests = sum(bool(re.search(r"request [0-9]+:", line)) for line in lines)
        sessions = sum("session opened for local user" in line for line in lines)
        closed = sum("session closed for local user" in line for line in lines)
        print(json.dumps({"requests": requests, "sessions": sessions, "closedSessions": closed}))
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


main(sys.argv[1:])
