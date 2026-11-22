#!/usr/bin/env python3
"""Run the stock SIMPLE fixture inside the pinned Hadoop runtime."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import time
import xml.etree.ElementTree as ET


HADOOP = Path("/opt/hadoop/bin")
STATE = Path("/state")
CONF = STATE / "conf"
LOGS = STATE / "logs"
READY = STATE / "ready.json"
ORACLE = Path("/oracle.parquet")
ORACLE_SHA = "78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588"
ROOT = "/browse"
PARQUET = ROOT + "/dir-01/nested/events.parquet"
ALIAS = ROOT + "/dir-01/nested/extensionless"
MUTABLE = ROOT + "/mutable.parquet"
DENIED = ROOT + "/denied"
MIXED = (
    "中文", "仓库", "数据", "日志", "统计", "表格", "订单", "Alpha", "Beta", "Gamma-数据",
    "Zeta", "data-01", "data-02", "data_数据", "data_x", "data_y", "orders",
    "orders-订单", "summary", "zz", "zz-最后",
)


class FixtureError(Exception):
    pass


def check(condition, message):
    if not condition:
        raise FixtureError(message)


def xml(properties):
    root = ET.Element("configuration")
    for name, value in sorted(properties.items()):
        element = ET.SubElement(root, "property")
        ET.SubElement(element, "name").text = name
        ET.SubElement(element, "value").text = str(value)
    return ET.tostring(root, encoding="unicode", xml_declaration=True) + "\n"


def environment(user="root", *, conf=None):
    return {
        **os.environ,
        "HOME": str(STATE),
        "HADOOP_HOME": "/opt/hadoop",
        "HADOOP_CONF_DIR": str(CONF if conf is None else conf),
        "HADOOP_LOG_DIR": str(LOGS),
        "HADOOP_PID_DIR": str(STATE),
        "HADOOP_HEAPSIZE_MAX": "512m",
        "HDFS_NAMENODE_USER": "root",
        "HDFS_DATANODE_USER": "root",
        "HADOOP_USER_NAME": user,
    }


def hdfs(*args, user="root", timeout=60, checked=True, conf=None):
    result = subprocess.run(
        [str(HADOOP / "hdfs"), *args], env=environment(user, conf=conf),
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=timeout,
    )
    if checked and result.returncode:
        raise FixtureError(f"HDFS {args[0]} failed: {result.stderr.decode('utf-8', 'replace').strip()[-600:]}")
    return result


def stop_processes(processes):
    for process in processes:
        if process.poll() is None:
            process.terminate()
    for process in processes:
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def write_configuration(nn_port, dn_port):
    CONF.mkdir()
    LOGS.mkdir()
    (CONF / "core-site.xml").write_text(xml({
        "fs.defaultFS": f"hdfs://127.0.0.1:{nn_port}",
        "hadoop.security.authentication": "simple",
        "ipc.client.connect.max.retries": 1,
    }), encoding="utf-8")
    (CONF / "hdfs-site.xml").write_text(xml({
        "dfs.namenode.rpc-address": f"127.0.0.1:{nn_port}",
        "dfs.namenode.rpc-bind-host": "0.0.0.0",
        "dfs.namenode.name.dir": "file:///state/namenode",
        "dfs.namenode.http-address": "127.0.0.1:0",
        "dfs.namenode.safemode.extension": 0,
        "dfs.namenode.fs-limits.min-block-size": 16_384,
        "dfs.webhdfs.enabled": "false",
        "dfs.permissions.enabled": "true",
        "dfs.blocksize": 65_536,
        "dfs.replication": 1,
        "dfs.ls.limit": 7,
        "dfs.checksum.type": "CRC32C",
        "dfs.bytes-per-checksum": 512,
        "dfs.block.access.token.enable": "false",
        "dfs.encrypt.data.transfer": "false",
        "dfs.datanode.address": f"0.0.0.0:{dn_port}",
        "dfs.datanode.hostname": "127.0.0.1",
        "dfs.datanode.ipc.address": "127.0.0.1:0",
        "dfs.datanode.http.address": "127.0.0.1:0",
        "dfs.datanode.data.dir": "file:///state/datanode",
        "dfs.datanode.round-robin-volume-choosing-policy.additional-available-space": 67_108_864,
    }), encoding="utf-8")


def wait_listening(service, port):
    deadline = time.monotonic() + 60
    while time.monotonic() < deadline:
        check(service.poll() is None, f"Hadoop service exited before port {port} opened")
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=1):
                return
        except OSError:
            time.sleep(0.2)
    raise FixtureError(f"Hadoop port {port} did not open")


def wait_for_datanode():
    deadline = time.monotonic() + 60
    while time.monotonic() < deadline:
        report = hdfs("dfsadmin", "-report", "-live", timeout=10)
        if b"Live datanodes (1)" in report.stdout:
            return
        time.sleep(0.5)
    raise FixtureError("the stock DataNode did not register")


def seed():
    check(hashlib.sha256(ORACLE.read_bytes()).hexdigest() == ORACLE_SHA, "Parquet oracle differs")
    folders = [ROOT + f"/dir-{index:02}" for index in range(1, 21)]
    hdfs("dfs", "-mkdir", "-p", *folders, ROOT + "/dir-01/nested", ROOT + "/mixed", DENIED)
    hdfs("dfs", "-touchz", *(ROOT + "/mixed/" + name for name in MIXED))
    for path in (PARQUET, ALIAS, MUTABLE):
        hdfs("dfs", "-put", str(ORACLE), path)
    hdfs("dfs", "-chmod", "000", DENIED)
    (STATE / "append.dat").write_bytes(b"fixture append\n")


def serve(nn_port, dn_port):
    write_configuration(nn_port, dn_port)
    hdfs("namenode", "-format", "-nonInteractive", timeout=60)
    processes = []
    try:
        for role, port in (("namenode", nn_port), ("datanode", dn_port)):
            with (LOGS / f"{role}.log").open("wb") as log:
                process = subprocess.Popen([str(HADOOP / "hdfs"), role], env=environment(),
                    stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT)
            processes.append(process)
            wait_listening(process, port)
        wait_for_datanode()
        hdfs("dfsadmin", "-safemode", "wait", timeout=30)
        seed()
        READY.write_text(json.dumps({"ready": True, "nameNodePort": nn_port, "dataNodePort": dn_port}))
        print("Stock SIMPLE HDFS ready", flush=True)
        while all(process.poll() is None for process in processes):
            time.sleep(0.5)
        raise FixtureError("a Hadoop service exited")
    except FixtureError:
        for log in LOGS.glob("*.log"):
            print(f"{log.name}\n{log.read_text(errors='replace')[-6_000:]}", flush=True)
        raise
    finally:
        stop_processes(processes)


def verify():
    check(READY.is_file(), "fixture is not ready")
    version = subprocess.run([str(HADOOP / "hadoop"), "version"], env=environment(),
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=10, check=True).stdout
    check(version.splitlines()[0] == b"Hadoop 3.5.0", "unexpected Hadoop version")
    hdfs("dfs", "-test", "-d", ROOT, user="reader")
    denied = hdfs("dfs", "-ls", DENIED, user="reader", checked=False)
    check(denied.returncode != 0 and b"Permission denied" in denied.stderr, "reader can access the denied directory")
    oracle = hdfs("dfs", "-cat", PARQUET, user="reader").stdout
    check(hashlib.sha256(oracle).hexdigest() == ORACLE_SHA, "read oracle differs from the tracked file")
    check(not list(STATE.rglob("*.keytab")), "fixture contains a keytab")
    print(json.dumps({**json.loads(READY.read_text()), "hadoop": "3.5.0", "reader": "reader",
        "oracle": PARQUET, "oracleSha256": ORACLE_SHA, "mutable": MUTABLE, "authentication": "simple"}))


def mutate(action):
    check(READY.is_file(), "fixture is not ready")
    if action == "append":
        hdfs("dfs", "-appendToFile", str(STATE / "append.dat"), MUTABLE)
    elif action == "delete":
        hdfs("dfs", "-rm", MUTABLE)
    else:
        hdfs("dfs", "-put", "-f", str(ORACLE), MUTABLE)
    print(json.dumps({"mutation": action, "path": MUTABLE}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    started = sub.add_parser("serve")
    started.add_argument("nn_port", type=int)
    started.add_argument("dn_port", type=int)
    sub.add_parser("verify")
    altered = sub.add_parser("mutate")
    altered.add_argument("action", choices=("append", "rewrite", "delete"))
    args = parser.parse_args()
    if args.command == "serve":
        signal.signal(signal.SIGTERM, stop)
        serve(args.nn_port, args.dn_port)
    elif args.command == "verify":
        verify()
    else:
        mutate(args.action)


def stop(*_):
    raise SystemExit(0)


if __name__ == "__main__":
    try:
        main()
    except (FixtureError, subprocess.SubprocessError) as error:
        raise SystemExit(str(error)) from error
