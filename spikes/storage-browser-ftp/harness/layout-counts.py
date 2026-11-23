"""Read-only numeric counters for WP14's disposable, fixed FTP cohort.

No raw logs, command arguments, user names or passwords leave this helper.
Unknown/unreadable logs fail rather than being reported as zero requests.
"""
import json
import os
import re
import subprocess
import sys

SERVERS = {"proftpd": "/var/log/proftpd/commands.log",
           "pure-ftpd": "/var/log/layout.log", "pure-ftpd-raised": "/var/log/layout.log"}

def count(server, text):
    if server == "proftpd":
        commands = [parts[3].lower() for line in text.splitlines()
                    if len(parts := line.split()) >= 5 and re.fullmatch(r"[A-Z]+", parts[3])]
    else:
        commands = re.findall(r"\[([a-z][a-z0-9@]*)\] \[", text)
    return {"requests":len(commands), **{verb:commands.count(verb) for verb in ("user","pass","mlst","mlsd","quit")}}

def main():
    server = sys.argv[1]
    if server not in SERVERS:
        raise SystemExit("unsupported layout counter server")
    prefix = os.environ.get("PRISENA_FTP_HARNESS_PREFIX", "")
    owner = os.environ.get("PRISENA_FTP_HARNESS_OWNER", "")
    if (not re.fullmatch(r"prisena-ftp-spike(?:-[a-z0-9][a-z0-9-]{0,23})?", prefix)
            or not re.fullmatch(r"[0-9a-f]{32}", owner)):
        raise SystemExit("layout fixture identity unavailable")
    inspected = subprocess.run([
        "docker", "inspect", "--format", '{{.Id}} {{index .Config.Labels "org.prisena.ftps-fixture.owner"}}',
        f"{prefix}-{server}",
    ], capture_output=True, text=True, timeout=10)
    fields = inspected.stdout.split()
    if (inspected.returncode or len(fields) != 2 or fields[1] != owner
            or not re.fullmatch(r"[0-9a-f]{64}", fields[0])):
        raise SystemExit("layout fixture belongs to a different run")
    result = subprocess.run(["docker","exec",fields[0],"cat",SERVERS[server]],
                            capture_output=True, text=True, timeout=10)
    if result.returncode:
        raise SystemExit("layout counter unavailable")
    print(json.dumps(count(server,result.stdout)))

if __name__ == "__main__":
    main()
