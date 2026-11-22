#!/usr/bin/env python3
"""Run a disposable MIT KDC and a stock Kerberos Hadoop NameNode."""

import argparse
import json
import os
from pathlib import Path
import secrets
import signal
import socket
import subprocess
import tempfile
import time
import xml.etree.ElementTree as ET


STATE = Path("/state")
CONF = STATE / "conf"
LOGS = STATE / "logs"
READY = STATE / "ready.json"
HADOOP = Path("/opt/hadoop/bin")
REALM = "PRISENA.TEST"
HOST = "namenode.prisena.test"
CLIENT = f"client@{REALM}"
SERVICE = f"hdfs/{HOST}@{REALM}"
SPNEGO = f"HTTP/{HOST}@{REALM}"
CLIENT_KEYTAB = STATE / "client.keytab"
SERVER_KEYTAB = STATE / "server.keytab"
ROOT = "/browse"
DIRECTORIES = tuple(f"{ROOT}/dir-{index:02d}/nested" for index in range(1, 21))
PROTECTIONS = ("authentication", "integrity", "privacy")
ALGORITHMS = {18: "aes256-cts-hmac-sha1-96", 20: "aes256-cts-hmac-sha384-192"}


class FixtureError(Exception):
    pass


def write_xml(filename, properties):
    root = ET.Element("configuration")
    for name, value in sorted(properties.items()):
        item = ET.SubElement(root, "property")
        ET.SubElement(item, "name").text = name
        ET.SubElement(item, "value").text = str(value)
    ET.ElementTree(root).write(CONF / filename, encoding="utf-8", xml_declaration=True)


def write_configuration(nn_port, kdc_port, protection, enctype):
    CONF.mkdir(mode=0o700)
    LOGS.mkdir(mode=0o700)
    algorithm = ALGORITHMS[enctype]
    (CONF / "krb5.conf").write_text(f"""[libdefaults]
 default_realm = {REALM}
 dns_lookup_kdc = false
 dns_lookup_realm = false
 rdns = false
 default_tkt_enctypes = {algorithm}
 default_tgs_enctypes = {algorithm}
 permitted_enctypes = {algorithm}
[realms]
 {REALM} = {{
  kdc = 127.0.0.1:{kdc_port}
 }}
[logging]
 kdc = FILE:{LOGS}/kdc.log
""")
    supported = " ".join(f"{name}:normal" for name in ALGORITHMS.values())
    (CONF / "kdc.conf").write_text(f"""[kdcdefaults]
 kdc_listen = 0.0.0.0:{kdc_port}
 kdc_tcp_listen = 0.0.0.0:{kdc_port}
[realms]
 {REALM} = {{
  database_name = {STATE}/principals
  key_stash_file = {STATE}/stash
  acl_file = {STATE}/kadm5.acl
  max_life = 1h
  max_renewable_life = 0
  supported_enctypes = {supported}
 }}
""")
    write_xml("core-site.xml", {
        "fs.defaultFS": f"hdfs://127.0.0.1:{nn_port}",
        "hadoop.security.authentication": "kerberos",
        "hadoop.security.authorization": "true",
        "hadoop.security.auth_to_local": "DEFAULT",
        "hadoop.rpc.protection": protection,
        "ipc.client.connect.max.retries": 1,
    })
    write_xml("hdfs-site.xml", {
        "dfs.namenode.rpc-address": f"127.0.0.1:{nn_port}",
        "dfs.namenode.rpc-bind-host": "0.0.0.0",
        "dfs.namenode.name.dir": f"file://{STATE}/namenode",
        "dfs.namenode.http-address": "127.0.0.1:0",
        "dfs.namenode.kerberos.principal": SERVICE,
        "dfs.namenode.keytab.file": SERVER_KEYTAB,
        "dfs.namenode.kerberos.internal.spnego.principal": SPNEGO,
        "dfs.web.authentication.kerberos.principal": SPNEGO,
        "dfs.web.authentication.kerberos.keytab": SERVER_KEYTAB,
        "dfs.permissions.enabled": "true",
        "dfs.webhdfs.enabled": "false",
        "dfs.block.access.token.enable": "true",
        "dfs.encrypt.data.transfer": "false",
        "dfs.namenode.safemode.extension": 0,
    })


def environment():
    env = {**os.environ, "HOME": str(STATE),
        "KRB5_CONFIG": str(CONF / "krb5.conf"), "KRB5_KDC_PROFILE": str(CONF / "kdc.conf"),
        "KRB5CCNAME": f"FILE:{STATE}/service.ccache", "HADOOP_HOME": "/opt/hadoop",
        "HADOOP_CONF_DIR": str(CONF), "HADOOP_LOG_DIR": str(LOGS), "HADOOP_PID_DIR": str(STATE),
        "HADOOP_HEAPSIZE_MAX": "512m", "HDFS_NAMENODE_USER": "root",
        "HADOOP_OPTS": f"-Djava.security.krb5.conf={CONF}/krb5.conf -Djava.net.preferIPv4Stack=true"}
    env.pop("HADOOP_USER_NAME", None)
    return env


def run(*command, env=None, input_data=None):
    name = Path(command[0]).name
    try:
        result = subprocess.run(command, env=environment() if env is None else env,
            stdin=subprocess.DEVNULL if input_data is None else None, input=input_data,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60)
    except subprocess.TimeoutExpired:
        raise FixtureError(f"{name} timed out") from None
    if result.returncode:
        if input_data is not None:
            raise FixtureError(f"{name} failed while creating the fixture database")
        raise FixtureError(f"{name} failed: {result.stderr.decode('utf-8', 'replace')[-600:]}")
    return result.stdout


def create_principals(enctype):
    password = secrets.token_hex(24).encode("ascii")
    run("/usr/sbin/kdb5_util", "-r", REALM, "create", "-s", input_data=(password + b"\n") * 2)
    algorithm = ALGORITHMS[enctype]
    for principal, keytab in ((CLIENT, CLIENT_KEYTAB), (SERVICE, SERVER_KEYTAB), (SPNEGO, SERVER_KEYTAB)):
        run("/usr/sbin/kadmin.local", "-r", REALM, "-q", f"addprinc -randkey +requires_preauth -e {algorithm}:normal {principal}")
        run("/usr/sbin/kadmin.local", "-r", REALM, "-q", f"ktadd -norandkey -k {keytab} {principal}")
        if not keytab.is_file() or keytab.stat().st_size == 0:
            raise FixtureError("the fixture generated no keytab")
        keytab.chmod(0o600)


def start(name, *command):
    with (LOGS / f"{name}.log").open("wb") as log:
        return subprocess.Popen(command, env=environment(), stdin=subprocess.DEVNULL,
            stdout=log, stderr=subprocess.STDOUT)


def wait_listening(process, port):
    deadline = time.monotonic() + 45
    while time.monotonic() < deadline and process.poll() is None:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=.5):
                return
        except OSError:
            time.sleep(.1)
    raise FixtureError(f"fixture service did not listen on {port}")


def hdfs_as_server(*args):
    with tempfile.TemporaryDirectory(prefix="administration-", dir=STATE) as directory:
        env = {**environment(), "KRB5CCNAME": f"FILE:{directory}/tickets"}
        run("/usr/bin/kinit", "-k", "-t", str(SERVER_KEYTAB), SERVICE, env=env)
        return run(str(HADOOP / "hdfs"), "dfs", *args, env=env)


def serve(nn_port, kdc_port, protection, enctype):
    if not (1024 <= nn_port <= 65535 and 1024 <= kdc_port <= 65535 and nn_port != kdc_port):
        raise FixtureError("expected two distinct non-privileged fixture ports")
    write_configuration(nn_port, kdc_port, protection, enctype)
    create_principals(enctype)
    processes = []
    try:
        kdc = start("kdc-process", "/usr/sbin/krb5kdc", "-n", "-r", REALM, "-P", str(STATE / "kdc.pid"))
        processes.append(kdc)
        wait_listening(kdc, kdc_port)
        run(str(HADOOP / "hdfs"), "namenode", "-format", "-nonInteractive")
        node = start("namenode", str(HADOOP / "hdfs"), "namenode")
        processes.append(node)
        wait_listening(node, nn_port)
        hdfs_as_server("-mkdir", "-p", *DIRECTORIES)
        readiness = STATE / "ready.tmp"
        readiness.write_text(json.dumps({"ready": True, "authentication": "kerberos", "protection": protection,
            "ticketEnctype": enctype, "nameNodePort": nn_port, "kdcPort": kdc_port,
            "clientPrincipal": CLIENT, "servicePrincipal": SERVICE, "root": ROOT, "directories": len(DIRECTORIES)}))
        readiness.replace(READY)
        print("Stock Kerberos NameNode and KDC ready", flush=True)
        while all(process.poll() is None for process in processes):
            time.sleep(.5)
        raise FixtureError("a Kerberos fixture service exited")
    finally:
        for process in reversed(processes):
            if process.poll() is None:
                process.terminate()
        for process in reversed(processes):
            try:
                process.wait(timeout=8)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


def verify():
    if not READY.is_file():
        raise FixtureError("Kerberos fixture is not ready")
    version = run(str(HADOOP / "hadoop"), "version")
    if version.splitlines()[0] != b"Hadoop 3.5.0":
        raise FixtureError("unexpected Hadoop version")
    hdfs_as_server("-test", "-d", DIRECTORIES[-1])
    if not CLIENT_KEYTAB.is_file() or CLIENT_KEYTAB.stat().st_mode & 0o077:
        raise FixtureError("expected a private fixture keytab")
    print(json.dumps({**json.loads(READY.read_text()), "hadoop": "3.5.0"}))


def counts():
    as_issued = 0
    tgs_issued = 0
    with (LOGS / "kdc.log").open(encoding="utf-8", errors="replace") as log:
        for line in log:
            if CLIENT in line and "ISSUE" in line:
                as_issued += "AS_REQ" in line
                tgs_issued += "TGS_REQ" in line
    directories = {f"src={Path(path).parent}" for path in DIRECTORIES}
    listed = set()
    with (LOGS / "namenode.log").open(encoding="utf-8", errors="replace") as log:
        for line in log:
            if CLIENT in line and "cmd=listStatus" in line:
                listed.update(directories.intersection(line.split()))
    print(json.dumps({"asIssued": as_issued, "tgsIssued": tgs_issued, "directoriesListed": len(listed)}))


def stop(*_):
    raise SystemExit(0)


def main():
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    startup = sub.add_parser("serve")
    startup.add_argument("name_node_port", type=int)
    startup.add_argument("kdc_port", type=int)
    startup.add_argument("protection", choices=PROTECTIONS)
    startup.add_argument("enctype", choices=tuple(ALGORITHMS), type=int)
    sub.add_parser("verify")
    sub.add_parser("counts")
    args = parser.parse_args()
    if args.command == "serve":
        signal.signal(signal.SIGTERM, stop)
        serve(args.name_node_port, args.kdc_port, args.protection, args.enctype)
    elif args.command == "verify":
        verify()
    else:
        counts()


if __name__ == "__main__":
    try:
        main()
    except (FixtureError, OSError, subprocess.SubprocessError) as error:
        raise SystemExit(str(error)) from error
