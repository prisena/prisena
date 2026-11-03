"""Read-only numeric counters for WP14's disposable, fixed FTP cohort.

No raw logs, command arguments, user names or passwords leave this helper.
Unknown/unreadable logs fail rather than being reported as zero requests.
"""
import json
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
    result = subprocess.run(["docker","exec",f"prisena-ftp-spike-{server}","cat",SERVERS[server]],
                            capture_output=True, text=True, timeout=10)
    if result.returncode:
        raise SystemExit("layout counter unavailable")
    print(json.dumps(count(server,result.stdout)))

if __name__ == "__main__":
    main()
