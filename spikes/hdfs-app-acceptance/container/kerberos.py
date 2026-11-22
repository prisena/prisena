#!/usr/bin/env python3
"""Run a disposable MIT KDC and a stock Kerberos Hadoop fixture."""

import argparse
import hashlib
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
DATA_SERVICE = f"dn/{HOST}@{REALM}"
SPNEGO = f"HTTP/{HOST}@{REALM}"
CLIENT_KEYTAB = STATE / "client.keytab"
SERVER_KEYTAB = STATE / "server.keytab"
ROOT = "/browse"
DIRECTORIES = tuple(f"{ROOT}/dir-{index:02d}/nested" for index in range(1, 21))
PROTECTIONS = ("authentication", "integrity", "privacy")
DATA_PROFILES = {
    "token-auth": ("authentication", False, False),
    "token-integrity": ("integrity", False, False),
    "token-privacy": ("privacy", False, False),
    "token-aes": ("privacy", False, True),
    "key-3des": ("privacy", True, False),
    "key-aes": ("privacy", True, True),
}
DATA_ORACLE = f"{ROOT}/oracle.parquet"
DATA_MUTABLE = f"{ROOT}/mutable.parquet"
LOCAL_ORACLE = Path("/oracle.parquet")
TLS_KEYSTORE = STATE / "fixture-tls.p12"
TLS_PASSWORD = "fixture-only"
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


def write_configuration(nn_port, kdc_port, protection, enctype, dn_port=None, data_protection=None):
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
    hdfs_site = {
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
    }
    if data_protection is not None:
        qop, key_mode, aes = DATA_PROFILES[data_protection]
        hdfs_site.update({
            "dfs.http.policy": "HTTPS_ONLY",
            "dfs.namenode.https-address": "127.0.0.1:0",
            "dfs.datanode.https.address": "127.0.0.1:0",
            "dfs.datanode.address": f"0.0.0.0:{dn_port}",
            "dfs.datanode.hostname": "127.0.0.1",
            "dfs.datanode.ipc.address": "127.0.0.1:0",
            "dfs.datanode.data.dir": f"file://{STATE}/datanode",
            "dfs.datanode.kerberos.principal": DATA_SERVICE,
            "dfs.datanode.keytab.file": SERVER_KEYTAB,
            "dfs.datanode.round-robin-volume-choosing-policy.additional-available-space": 67_108_864,
            "dfs.data.transfer.protection": qop,
            "dfs.encrypt.data.transfer": "true" if key_mode else "false",
            "dfs.namenode.fs-limits.min-block-size": 16_384,
            "dfs.blocksize": 65_536,
            "dfs.replication": 1,
            "dfs.checksum.type": "CRC32C",
            "dfs.bytes-per-checksum": 512,
        })
        if key_mode:
            hdfs_site["dfs.encrypt.data.transfer.algorithm"] = "3des"
        if aes:
            hdfs_site["dfs.encrypt.data.transfer.cipher.suites"] = "AES/CTR/NoPadding"
        write_xml("ssl-server.xml", {
            "ssl.server.keystore.location": TLS_KEYSTORE,
            "ssl.server.keystore.type": "PKCS12",
            "ssl.server.keystore.password": TLS_PASSWORD,
            "ssl.server.keystore.keypassword": TLS_PASSWORD,
        })
    write_xml("hdfs-site.xml", hdfs_site)


def environment():
    env = {**os.environ, "HOME": str(STATE),
        "KRB5_CONFIG": str(CONF / "krb5.conf"), "KRB5_KDC_PROFILE": str(CONF / "kdc.conf"),
        "KRB5CCNAME": f"FILE:{STATE}/service.ccache", "HADOOP_HOME": "/opt/hadoop",
        "HADOOP_CONF_DIR": str(CONF), "HADOOP_LOG_DIR": str(LOGS), "HADOOP_PID_DIR": str(STATE),
        "HADOOP_HEAPSIZE_MAX": "512m", "HDFS_NAMENODE_USER": "root",
        "HDFS_DATANODE_USER": "root",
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


def create_principals(enctype, datanode=False):
    password = secrets.token_hex(24).encode("ascii")
    run("/usr/sbin/kdb5_util", "-r", REALM, "create", "-s", input_data=(password + b"\n") * 2)
    algorithm = ALGORITHMS[enctype]
    principals = ((CLIENT, CLIENT_KEYTAB), (SERVICE, SERVER_KEYTAB), (SPNEGO, SERVER_KEYTAB))
    if datanode:
        principals += ((DATA_SERVICE, SERVER_KEYTAB),)
    for principal, keytab in principals:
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


def hdfs_with_keytab(principal, keytab, *args):
    with tempfile.TemporaryDirectory(prefix="administration-", dir=STATE) as directory:
        env = {**environment(), "KRB5CCNAME": f"FILE:{directory}/tickets"}
        run("/usr/bin/kinit", "-k", "-t", str(keytab), principal, env=env)
        return run(str(HADOOP / "hdfs"), *args, env=env)


def hdfs_as_server(*args):
    return hdfs_with_keytab(SERVICE, SERVER_KEYTAB, "dfs", *args)


def serve(nn_port, kdc_port, protection, enctype, dn_port=None, data_protection=None):
    ports = (nn_port, kdc_port) if dn_port is None else (nn_port, kdc_port, dn_port)
    if len(ports) != len(set(ports)) or any(not 1024 <= port <= 65535 for port in ports):
        raise FixtureError("expected distinct non-privileged fixture ports")
    if (dn_port is None) != (data_protection is None):
        raise FixtureError("the DataNode port and data protection mode must be specified together")
    write_configuration(nn_port, kdc_port, protection, enctype, dn_port, data_protection)
    create_principals(enctype, datanode=dn_port is not None)
    if dn_port is not None:
        run("keytool", "-genkeypair", "-alias", "hdfs", "-keyalg", "RSA", "-keysize", "2048",
            "-dname", f"CN={HOST}", "-validity", "1", "-storetype", "PKCS12",
            "-keystore", str(TLS_KEYSTORE), "-storepass", TLS_PASSWORD)
    processes = []
    try:
        kdc = start("kdc-process", "/usr/sbin/krb5kdc", "-n", "-r", REALM, "-P", str(STATE / "kdc.pid"))
        processes.append(kdc)
        wait_listening(kdc, kdc_port)
        run(str(HADOOP / "hdfs"), "namenode", "-format", "-nonInteractive")
        node = start("namenode", str(HADOOP / "hdfs"), "namenode")
        processes.append(node)
        wait_listening(node, nn_port)
        if dn_port is not None:
            datanode = start("datanode", str(HADOOP / "hdfs"), "datanode")
            processes.append(datanode)
            wait_listening(datanode, dn_port)
            hdfs_with_keytab(SERVICE, SERVER_KEYTAB, "dfsadmin", "-safemode", "wait")
        hdfs_as_server("-mkdir", "-p", *DIRECTORIES)
        proof = {"ready": True, "authentication": "kerberos", "protection": protection,
                 "ticketEnctype": enctype, "nameNodePort": nn_port, "kdcPort": kdc_port,
                 "clientPrincipal": CLIENT, "servicePrincipal": SERVICE, "root": ROOT,
                 "directories": len(DIRECTORIES)}
        if dn_port is not None:
            hdfs_as_server("-put", str(LOCAL_ORACLE), DATA_ORACLE)
            hdfs_as_server("-cp", DATA_ORACLE, DATA_MUTABLE)
            proof.update({"dataProfile": data_protection, "dataNodePort": dn_port,
                          "oracle": DATA_ORACLE, "mutable": DATA_MUTABLE})
        readiness = STATE / "ready.tmp"
        readiness.write_text(json.dumps(proof))
        readiness.replace(READY)
        print("Stock Kerberos HDFS fixture ready", flush=True)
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
    proof = json.loads(READY.read_text())
    if "dataProfile" in proof:
        with tempfile.TemporaryDirectory(prefix="oracle-readback-", dir=STATE) as directory:
            local_copy = Path(directory) / "oracle.parquet"
            hdfs_with_keytab(CLIENT, CLIENT_KEYTAB, "dfs", "-get", DATA_ORACLE, str(local_copy))
            digest = hashlib.sha256(local_copy.read_bytes()).hexdigest()
        if digest != hashlib.sha256(LOCAL_ORACLE.read_bytes()).hexdigest():
            raise FixtureError("the stock Hadoop client read a different Parquet oracle")
        proof["oracleSha256"] = digest
    print(json.dumps({**proof, "hadoop": "3.5.0"}))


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


def mutate(action):
    if not READY.is_file() or "dataProfile" not in json.loads(READY.read_text()):
        raise FixtureError("expected the owned secure DataNode fixture")
    if action == "rewrite":
        # Replacing identical bytes gives the original witness a new File ID.
        hdfs_as_server("-put", "-f", str(LOCAL_ORACLE), DATA_MUTABLE)
    elif action == "delete":
        hdfs_as_server("-rm", DATA_MUTABLE)
    else:
        append = STATE / "append.dat"
        append.write_bytes(b"fixture append\n")
        hdfs_as_server("-appendToFile", str(append), DATA_MUTABLE)
    print(json.dumps({"mutation": action, "path": DATA_MUTABLE}))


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
    startup.add_argument("--data-node-port", type=int)
    startup.add_argument("--data-protection", choices=tuple(DATA_PROFILES))
    sub.add_parser("verify")
    sub.add_parser("counts")
    mutation = sub.add_parser("mutate")
    mutation.add_argument("action", choices=("append", "rewrite", "delete"))
    args = parser.parse_args()
    if args.command == "serve":
        signal.signal(signal.SIGTERM, stop)
        serve(args.name_node_port, args.kdc_port, args.protection, args.enctype,
              args.data_node_port, args.data_protection)
    elif args.command == "verify":
        verify()
    elif args.command == "mutate":
        mutate(args.action)
    else:
        counts()


if __name__ == "__main__":
    try:
        main()
    except (FixtureError, OSError, subprocess.SubprocessError) as error:
        raise SystemExit(str(error)) from error
