#!/usr/bin/env python3
"""Run one stock HA nameservice in the disposable Hadoop fixture."""

import argparse
from contextlib import closing
import hashlib
from http.client import HTTPConnection
import json
from pathlib import Path
import re
import signal
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlencode

if __package__:
    from . import fixture, ha_layouts
else:
    # The controller runs this script with -I from its read-only /fixture mount.
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import fixture
    import ha_layouts


NAMESERVICE = "prisena-ha"
NAME_NODES = ("nn1", "nn2")
DATA_NODES = ("dn1", "dn2", "dn3")
JOURNAL_PORTS = (24_845, 24_846, 24_847)
NAME_NODE_HTTP_PORTS = (24_870, 24_871)
JOURNAL_HTTP_PORTS = (24_880, 24_881, 24_882)
DATA_NODE_HTTP_PORTS = (24_890, 24_891, 24_892)
DATA_NODE_IPC_PORTS = (24_900, 24_901, 24_902)
ORACLE = f"{fixture.ROOT}/oracle.parquet"


def write_configuration(name_ports, data_ports, *, layout_samples=False):
    all_ports = (*name_ports, *data_ports, *JOURNAL_PORTS, *NAME_NODE_HTTP_PORTS,
                 *JOURNAL_HTTP_PORTS, *DATA_NODE_HTTP_PORTS, *DATA_NODE_IPC_PORTS)
    fixture.check(len(set(all_ports)) == len(all_ports), "HA RPC, transfer and internal ports must differ")
    fixture.CONF.mkdir()
    fixture.LOGS.mkdir()
    core_settings = {
        "fs.defaultFS": f"hdfs://{NAMESERVICE}",
        "hadoop.security.authentication": "simple",
        "ipc.client.connect.max.retries": 1,
    }
    if layout_samples:
        core_settings["hadoop.security.key.provider.path"] = ha_layouts.KEY_PROVIDER
    core = fixture.xml(core_settings)
    journals = ";".join(f"127.0.0.1:{port}" for port in JOURNAL_PORTS)
    shared = {
        "dfs.nameservices": NAMESERVICE,
        f"dfs.ha.namenodes.{NAMESERVICE}": ",".join(NAME_NODES),
        f"dfs.client.failover.proxy.provider.{NAMESERVICE}":
            "org.apache.hadoop.hdfs.server.namenode.ha.ConfiguredFailoverProxyProvider",
        "dfs.namenode.shared.edits.dir": f"qjournal://{journals}/{NAMESERVICE}",
        "dfs.ha.automatic-failover.enabled": "false",
        "dfs.namenode.rpc-bind-host": "0.0.0.0",
        "dfs.namenode.safemode.extension": 0,
        "dfs.namenode.fs-limits.min-block-size": 16_384,
        "dfs.heartbeat.interval": 1,
        "dfs.namenode.heartbeat.recheck-interval": 1_000,
        "dfs.blocksize": 65_536,
        "dfs.replication": len(DATA_NODES),
        "dfs.webhdfs.enabled": "false",
        "dfs.client.use.datanode.hostname": "true",
    }
    for name, rpc, http in zip(NAME_NODES, name_ports, NAME_NODE_HTTP_PORTS, strict=True):
        shared[f"dfs.namenode.rpc-address.{NAMESERVICE}.{name}"] = f"127.0.0.1:{rpc}"
        shared[f"dfs.namenode.http-address.{NAMESERVICE}.{name}"] = f"127.0.0.1:{http}"

    def write(directory, properties):
        directory.mkdir(exist_ok=True)
        (directory / "core-site.xml").write_text(core, encoding="utf-8")
        (directory / "hdfs-site.xml").write_text(fixture.xml({**shared, **properties}), encoding="utf-8")

    write(fixture.CONF, {})
    for name in NAME_NODES:
        write(fixture.CONF / name, {
            "dfs.nameservice.id": NAMESERVICE,
            "dfs.ha.namenode.id": name,
            "dfs.namenode.name.dir": (fixture.STATE / name).as_uri(),
        })
    for number, (port, http) in enumerate(zip(JOURNAL_PORTS, JOURNAL_HTTP_PORTS, strict=True), 1):
        name = f"jn{number}"
        write(fixture.CONF / name, {
            "dfs.journalnode.rpc-address": f"127.0.0.1:{port}",
            "dfs.journalnode.http-address": f"127.0.0.1:{http}",
            "dfs.journalnode.edits.dir": fixture.STATE / name,
        })
    for name, port, http, ipc in zip(DATA_NODES, data_ports, DATA_NODE_HTTP_PORTS, DATA_NODE_IPC_PORTS, strict=True):
        write(fixture.CONF / name, {
            "dfs.datanode.address": f"0.0.0.0:{port}",
            "dfs.datanode.hostname": "localhost",
            "dfs.datanode.http.address": f"127.0.0.1:{http}",
            "dfs.datanode.ipc.address": f"127.0.0.1:{ipc}",
            "dfs.datanode.data.dir": (fixture.STATE / name).as_uri(),
            "dfs.datanode.round-robin-volume-choosing-policy.additional-available-space": 67_108_864,
        })


def start_service(role, name, port, services):
    conf = fixture.CONF / name
    environment = {**fixture.environment(conf=conf), "HADOOP_PID_DIR": str(conf)}
    with (fixture.LOGS / f"{name}.log").open("wb") as log:
        services[name] = subprocess.Popen([str(fixture.HADOOP / "hdfs"), role],
            env=environment, stdin=subprocess.DEVNULL,
            stdout=log, stderr=subprocess.STDOUT)
    fixture.wait_listening(services[name], port)


def active_namenode():
    states = {name: fixture.hdfs("haadmin", "-getServiceState", name, timeout=10).stdout.strip()
              for name in NAME_NODES}
    fixture.check(set(states.values()) == {b"active", b"standby"}, "expected one Active and one Standby NameNode")
    return next(name for name, state in states.items() if state == b"active")


def transfer_ports():
    report = fixture.hdfs("dfsadmin", "-report", "-live", timeout=10, checked=False)
    if report.returncode:
        return []
    return sorted(int(port) for port in re.findall(rb"(?m)^Name: \S+:(\d+)", report.stdout))


def wait_for_replicas(expected):
    deadline = time.monotonic() + 45
    while time.monotonic() < deadline:
        if transfer_ports() == sorted(expected):
            return
        time.sleep(0.5)
    raise fixture.FixtureError(f"the expected live DataNodes did not register: {expected}")


def stop_request(name):
    return fixture.STATE / f"stop-{name}"


def stopped(name):
    return fixture.STATE / f"stopped-{name}"


def supervise(services):
    terminating = set()
    while True:
        for name, process in services.items():
            if name in DATA_NODES and name not in terminating and stop_request(name).exists():
                fixture.check(process.poll() is None, f"{name} exited before its stop request")
                process.terminate()
                terminating.add(name)
            if process.poll() is not None:
                fixture.check(name in terminating, f"stock Hadoop service {name} exited")
                observed = stopped(name)
                if not observed.exists():
                    observed.touch()
        time.sleep(0.25)


def serve(name_ports, data_ports, *, layout_samples=False):
    fixture.check(hashlib.sha256(fixture.ORACLE.read_bytes()).hexdigest() == fixture.ORACLE_SHA,
                  "Parquet oracle differs")
    write_configuration(name_ports, data_ports, layout_samples=layout_samples)
    services = {}
    try:
        if layout_samples:
            ha_layouts.create_key()
        for number, port in enumerate(JOURNAL_PORTS, 1):
            start_service("journalnode", f"jn{number}", port, services)
        first, second = NAME_NODES
        fixture.hdfs("namenode", "-format", "-nonInteractive", conf=fixture.CONF / first)
        start_service("namenode", first, name_ports[0], services)
        fixture.hdfs("namenode", "-bootstrapStandby", "-nonInteractive", conf=fixture.CONF / second)
        start_service("namenode", second, name_ports[1], services)
        fixture.hdfs("haadmin", "-transitionToActive", first)
        fixture.check(active_namenode() == first, "the initial active NameNode differs")
        for name, port in zip(DATA_NODES, data_ports, strict=True):
            start_service("datanode", name, port, services)
        wait_for_replicas(data_ports)
        fixture.hdfs("dfsadmin", "-safemode", "wait", timeout=30)
        fixture.hdfs("dfs", "-mkdir", "-p", f"{fixture.ROOT}/dir-01/nested")
        fixture.hdfs("dfs", "-put", str(fixture.ORACLE), ORACLE)
        fixture.hdfs("dfs", "-setrep", "-w", str(len(DATA_NODES)), ORACLE)
        pending = fixture.READY.with_suffix(".tmp")
        pending.write_text(json.dumps({"nameservice": NAMESERVICE,
            "nameNodePorts": name_ports, "dataNodePorts": data_ports, "layoutSamples": layout_samples}), encoding="utf-8")
        pending.replace(fixture.READY)
        print("Stock HDFS HA ready", flush=True)
        supervise(services)
    except (fixture.FixtureError, subprocess.SubprocessError):
        for log in sorted(fixture.LOGS.glob("*.log")):
            print(f"{log.name}\n{log.read_text(errors='replace')[-3_000:]}", flush=True)
        raise
    finally:
        fixture.stop_processes(services.values())


def ready():
    fixture.check(fixture.READY.is_file(), "fixture is not ready")
    return json.loads(fixture.READY.read_text())


def verify():
    configuration = ready()
    live = [port for name, port in zip(DATA_NODES, configuration["dataNodePorts"], strict=True)
            if not stopped(name).exists()]
    fixture.check(len(live) >= 2, "expected at least two live DataNodes after a replica loss")
    wait_for_replicas(live)
    version = subprocess.run([str(fixture.HADOOP / "hadoop"), "version"], env=fixture.environment(),
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=10, check=True).stdout
    fixture.check(version.splitlines()[0] == b"Hadoop 3.5.0", "unexpected Hadoop version")
    listing = fixture.hdfs("dfs", "-ls", fixture.ROOT, user="reader").stdout
    fixture.check(ORACLE.encode() in listing and f"{fixture.ROOT}/dir-01".encode() in listing,
                  "the stock client did not list the seeded directory")
    with tempfile.TemporaryDirectory(prefix="ha-oracle-", dir=fixture.STATE) as directory:
        downloaded = Path(directory) / "oracle.parquet"
        fixture.hdfs("dfs", "-get", ORACLE, str(downloaded), user="reader")
        fixture.check(hashlib.sha256(downloaded.read_bytes()).hexdigest() == fixture.ORACLE_SHA,
                      "read oracle differs from the tracked file")
    blocks = fixture.hdfs("fsck", ORACLE, "-files", "-blocks", "-locations").stdout
    replicas = [int(count) for count in re.findall(rb"\bLive_repl=(\d+)\b", blocks)]
    fixture.check(replicas and all(count == len(live) for count in replicas),
                  f"each oracle block must have {len(live)} live replicas: {replicas}")
    return {**configuration, "hadoop": "3.5.0", "authentication": "simple", "reader": "reader",
            "activeNameNode": active_namenode(), "liveDataNodePorts": live, "replicasPerBlock": replicas,
            "oracle": ORACLE, "oracleSha256": fixture.ORACLE_SHA}


def failover():
    ready()
    before = active_namenode()
    after = next(name for name in NAME_NODES if name != before)
    fixture.hdfs("haadmin", "-transitionToStandby", before, timeout=10)
    fixture.hdfs("haadmin", "-transitionToActive", after, timeout=20)
    fixture.check(active_namenode() == after, "the Standby did not become Active")
    return {"previousActiveNameNode": before, "activeNameNode": after}


def stop_datanode(name):
    configuration = ready()
    stop_request(name).touch()
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline:
        if stopped(name).exists():
            return {"stoppedDataNode": name, "dataNodePort": configuration["dataNodePorts"][DATA_NODES.index(name)]}
        time.sleep(0.25)
    raise fixture.FixtureError(f"{name} did not stop")


def replica_reads():
    configuration = ready()
    query = urlencode({"qry": "Hadoop:service=DataNode,name=DataNodeActivity-*"})
    counters = {}
    for name, transfer, http in zip(DATA_NODES, configuration["dataNodePorts"], DATA_NODE_HTTP_PORTS, strict=True):
        if stopped(name).exists():
            continue
        with closing(HTTPConnection("127.0.0.1", http, timeout=3)) as connection:
            connection.request("GET", f"/jmx?{query}")
            with connection.getresponse() as reply:
                fixture.check(reply.status == 200, f"DataNode metrics returned HTTP {reply.status} for {name}")
                data = reply.read(65_537)
        fixture.check(len(data) <= 65_536, "DataNode metrics exceed the fixture limit")
        beans = json.loads(data)["beans"]
        fixture.check(len(beans) == 1, f"expected one DataNode activity bean for {name}")
        metrics = beans[0]
        reads = metrics["ReadsFromLocalClient"] + metrics["ReadsFromRemoteClient"]
        counters[name] = {"endpoint": f"localhost:{transfer}", "clientReads": reads}
    return counters


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    started = commands.add_parser("serve")
    started.add_argument("--name-nodes", type=int, nargs=len(NAME_NODES), required=True)
    started.add_argument("--data-nodes", type=int, nargs=len(DATA_NODES), required=True)
    started.add_argument("--layout-samples", action="store_true")
    commands.add_parser("verify")
    commands.add_parser("failover")
    commands.add_parser("replica-reads")
    layout_commands = {
        "seed-layouts": ha_layouts.seed,
        "replace-live-layouts": ha_layouts.replace_live,
        "verify-layouts": lambda: ha_layouts.verify(
            (ha_layouts.STRIPED, ha_layouts.LIVE_STRIPED),
            (ha_layouts.ENCRYPTED, ha_layouts.LIVE_ENCRYPTED),
        ),
    }
    for command in layout_commands:
        commands.add_parser(command)
    stop = commands.add_parser("stop-datanode")
    stop.add_argument("name", choices=DATA_NODES)
    args = parser.parse_args()
    if args.command == "serve":
        signal.signal(signal.SIGTERM, fixture.stop)
        serve(args.name_nodes, args.data_nodes, layout_samples=args.layout_samples)
    elif args.command in layout_commands:
        fixture.check(ready().get("layoutSamples") is True, "this HA fixture does not own layout samples")
        print(json.dumps(layout_commands[args.command]()))
    else:
        action = {"verify": verify, "failover": failover, "stop-datanode": stop_datanode,
                  "replica-reads": replica_reads}[args.command]
        print(json.dumps(action(args.name) if args.command == "stop-datanode" else action()))


if __name__ == "__main__":
    try:
        main()
    except (fixture.FixtureError, OSError, subprocess.SubprocessError) as error:
        raise SystemExit(str(error)) from error
