#!/usr/bin/env python3
"""Start, verify, test and remove owned stock HDFS acceptance fixtures."""

import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import tempfile
import time
import uuid


HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
IMAGE = "sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775"
NAME = "prisena-hdfs-simple-acceptance"
LABEL = "prisena.hdfs.acceptance"
RUN_LABEL = LABEL + ".run"
PROFILE = "simple"
KERBEROS = "kerberos"
KERBEROS_DATA = "kerberos-data"
HA = "ha"
KERBEROS_PROFILES = (KERBEROS, KERBEROS_DATA)
PROFILES = (PROFILE, *KERBEROS_PROFILES, HA)
KERBEROS_NAME = "prisena-hdfs-kerberos-acceptance"
KERBEROS_DATA_NAME = "prisena-hdfs-kerberos-data-acceptance"
HA_NAME = "prisena-hdfs-ha-acceptance"
HA_DATA_NODES = ("dn1", "dn2", "dn3")
PROTECTIONS = ("authentication", "integrity", "privacy")
DATA_PROFILES = ("token-auth", "token-integrity", "token-privacy", "token-aes", "key-3des", "key-aes")
ENCTYPES = (18, 20)
ORACLE = REPO / "test-data" / "prisena-demo.parquet"
ORACLE_SHA = "78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588"
FIXTURE_PYTHON = ("/usr/bin/python3", "-I", "-B")


class FixtureError(Exception):
    pass


def check(condition, message):
    if not condition:
        raise FixtureError(message)


class Docker:
    def __init__(self, cli, profile=PROFILE):
        self.cli = cli
        self.profile = profile
        self.name, script = {
            KERBEROS: (KERBEROS_NAME, "kerberos"),
            KERBEROS_DATA: (KERBEROS_DATA_NAME, "kerberos"),
            HA: (HA_NAME, "ha"),
        }.get(profile, (NAME, "fixture"))
        self.program = [*FIXTURE_PYTHON, f"/fixture/{script}.py"]

    def run(self, *command, timeout=45, checked=True):
        result = subprocess.run([self.cli, *command], stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=timeout)
        if checked and result.returncode:
            raise FixtureError(f"docker {command[0]} failed: {result.stderr.strip()[-1_000:]}")
        return result

    def owned(self, reference=None):
        result = self.run("container", "inspect", reference or self.name, checked=False)
        if result.returncode:
            if "No such container" in result.stderr or "No such object" in result.stderr:
                return None
            raise FixtureError(f"cannot inspect Docker fixture: {result.stderr.strip()[-500:]}")
        state = json.loads(result.stdout)[0]
        check(state.get("Name") == "/" + self.name and state["Image"] == IMAGE
            and (state["Config"].get("Labels") or {}).get(LABEL) == self.profile,
            f"{self.name} is owned by another workload")
        return state

    def fixture(self, container, *args):
        output = self.run("exec", container, *self.program, *args, timeout=60).stdout
        return json.loads(output)

    def export_client_keytab(self, container, destination):
        check(self.profile in KERBEROS_PROFILES, "the Kerberos fixture owns the client keytab")
        descriptor = os.open(destination, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(descriptor, "wb") as output:
            subprocess.run([self.cli, "exec", container, "/bin/cat", "/state/client.keytab"],
                stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.PIPE, timeout=20, check=True)
        check(2 <= destination.stat().st_size <= 46_080, "fixture keytab length is outside its bound")


def port(value):
    n = int(value)
    if not 1_024 <= n <= 65_535:
        raise argparse.ArgumentTypeError("expected a non-privileged TCP port")
    return n


def check_ports(*ports):
    check(all(1_024 <= number <= 65_535 for number in ports), "fixture ports must be non-privileged TCP ports")
    check(len(ports) == len(set(ports)), "fixture ports must differ")
    for number in ports:
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
            try:
                listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
                listener.bind(("127.0.0.1", number))
                listener.listen(1)
            except OSError as error:
                raise FixtureError(f"loopback port {number} is unavailable: {error.strerror}") from error


def verify_publication(state, *ports):
    published = {key: value for key, value in state["NetworkSettings"]["Ports"].items() if value}
    expected = {f"{number}/tcp": [{"HostIp": "127.0.0.1", "HostPort": str(number)}]
        for number in ports}
    check(published == expected, "expected only the fixture ports on loopback")


def kerberos_settings(args, secure_data):
    settings = {"protection": args.protection or "privacy", "ticketEnctype": args.enctype or 20}
    if secure_data:
        settings["dataProfile"] = args.data_protection or "token-privacy"
    return settings


def up(docker, args, run_id):
    check(docker.owned() is None, f"{docker.name} already exists; use down before up")
    image = json.loads(docker.run("image", "inspect", IMAGE).stdout)[0]
    check(image["Id"] == IMAGE and image["Os"] == "linux" and image["Architecture"] == "arm64",
        "the cached Hadoop image differs from the pinned ARM64 runtime")
    secure_data = docker.profile == KERBEROS_DATA
    layout_samples = getattr(args, "layout_samples", False) or getattr(args, "prisena_transfer", None) == "ha-layouts"
    check(args.data_protection is None or secure_data,
          "data protection selects the kerberos-data profile")
    check(not layout_samples or docker.profile == HA, "layout samples require the HA profile")
    options = ()
    if docker.profile in KERBEROS_PROFILES:
        service_port = args.kdc_port
        settings = kerberos_settings(args, secure_data)
        profile_args = (settings["protection"], str(settings["ticketEnctype"]))
        options = ("--hostname", "namenode.prisena.test")
    else:
        check(args.protection is None and args.enctype is None, "protection and enctype select a Kerberos fixture")
        service_port = args.dn_port
        profile_args = ()
    ports = (args.nn_port, service_port)
    if secure_data:
        ports += (args.dn_port,)
        profile_args += ("--data-node-port", str(args.dn_port),
                         "--data-protection", settings["dataProfile"])
    serve_args = (str(args.nn_port), str(service_port), *profile_args)
    memory = "3g"
    if docker.profile == HA:
        name_ports = (args.nn_port, args.nn_port + 1)
        data_ports = tuple(args.dn_port + index for index in range(len(HA_DATA_NODES)))
        ports = (*name_ports, *data_ports)
        serve_args = ("--name-nodes", *map(str, name_ports), "--data-nodes", *map(str, data_ports))
        if layout_samples:
            serve_args += ("--layout-samples",)
        memory = "8g"
    if docker.profile != KERBEROS:
        check(hashlib.sha256(ORACLE.read_bytes()).hexdigest() == ORACLE_SHA,
            "the tracked Parquet oracle differs")
        options += ("--mount", f"type=bind,src={ORACLE},dst=/oracle.parquet,readonly")
    check_ports(*ports)
    publication = [item for number in ports for item in
                   ("--publish", f"127.0.0.1:{number}:{number}/tcp")]
    print(f"Starting stock HDFS {docker.profile} on 127.0.0.1:{args.nn_port}", flush=True)
    result = docker.run("run", "--detach", "--name", docker.name,
        "--label", f"{LABEL}={docker.profile}", "--label", f"{RUN_LABEL}={run_id}",
        "--pull", "never", "--init", "--network", "bridge", "--read-only",
        "--cap-drop", "ALL", "--security-opt", "no-new-privileges", "--memory", memory,
        "--tmpfs", "/state:rw,nosuid,nodev,noexec,size=402653184,mode=0700",
        "--tmpfs", "/tmp:rw,nosuid,nodev,size=134217728",
        "--mount", f"type=bind,src={HERE / 'container'},dst=/fixture,readonly",
        *options, *publication,
        "--entrypoint", docker.program[0], IMAGE, *docker.program[1:], "serve", *serve_args)
    container = result.stdout.strip()
    deadline = time.monotonic() + 150
    while time.monotonic() < deadline:
        state = docker.owned(container)
        if not state or not state["State"]["Running"]:
            log = docker.run("logs", "--tail", "100", container, checked=False)
            raise FixtureError(f"stock fixture exited during setup\n{(log.stdout + log.stderr)[-14_000:]}")
        if docker.run("exec", container, "test", "-f", "/state/ready.json", checked=False).returncode == 0:
            verify_publication(state, *ports)
            return container
        time.sleep(1)
    raise FixtureError("stock fixture setup timed out")


def require_running(docker, container=None, run_id=None):
    state = docker.owned(container or docker.name)
    check(state and state["State"]["Running"], "the fixture is unavailable; run up")
    if container is not None or run_id is not None:
        check(state["Id"] == container and state["Config"]["Labels"].get(RUN_LABEL) == run_id,
            "the fixture run changed")
    return state


def verify(docker, container=None, run_id=None):
    state = require_running(docker, container, run_id)
    proof = docker.fixture(state["Id"], "verify")
    kerberos = docker.profile in KERBEROS_PROFILES
    check(proof["authentication"] == (KERBEROS if kerberos else PROFILE), "the fixture authentication differs")
    if docker.profile == HA:
        name_ports, data_ports = proof["nameNodePorts"], proof["dataNodePorts"]
        ports = (*name_ports, *data_ports)
        check(len(name_ports) == 2 and len(data_ports) == len(HA_DATA_NODES)
              and len(set(ports)) == len(ports) and proof.get("oracleSha256") == ORACLE_SHA,
              "the HA topology or oracle proof differs")
    else:
        ports = (proof["nameNodePort"], proof["kdcPort"]) if kerberos else (proof["nameNodePort"], proof["dataNodePort"])
        if docker.profile == KERBEROS_DATA:
            check(proof.get("dataProfile") in DATA_PROFILES and proof.get("oracleSha256") == ORACLE_SHA,
                  "the secure DataNode oracle proof differs")
            ports += (proof["dataNodePort"],)
    verify_publication(state, *ports)
    print(json.dumps(proof, indent=2), flush=True)
    return proof


def down(docker, run_id=None, container=None):
    state = docker.owned(container or docker.name)
    if state is None:
        return
    if run_id is not None and state["Config"]["Labels"].get(RUN_LABEL) != run_id:
        return
    container = state["Id"]
    try:
        if state["State"]["Running"]:
            docker.run("stop", "--time", "25", container, timeout=35)
        exit_code = docker.owned(container)["State"]["ExitCode"]
    finally:
        docker.run("rm", "--force", "--volumes", container)
    check(docker.owned(container) is None, "fixture container was not removed")
    print(f"Removed {docker.name}, container exit {exit_code}", flush=True)
    return exit_code


def tests(docker, proof, container, run_id):
    if docker.profile == KERBEROS_DATA:
        return
    if docker.profile == KERBEROS:
        require_running(docker, container, run_id)
        with tempfile.TemporaryDirectory(prefix="prisena-stock-kerberos-") as directory:
            runtime = Path(directory)
            keytab = runtime / "client.keytab"
            docker.export_client_keytab(container, keytab)
            environment = {**os.environ, "PRISENA_TEST_KDC_ADDRESS": f"127.0.0.1:{proof['kdcPort']}",
                "PRISENA_TEST_NAMENODE_ADDRESS": f"127.0.0.1:{proof['nameNodePort']}",
                "PRISENA_TEST_NAMENODE_PROTECTION": proof["protection"],
                "PRISENA_TEST_NAMENODE_TICKET_ENCTYPE": str(proof["ticketEnctype"]),
                "PRISENA_TEST_KDC_KEYTABS": directory, "KRB5CCNAME": f"FILE:{runtime}/runtime.ccache"}
            keytab_bytes = keytab.read_bytes()
            run_kerberos_test("prisena-core", "hdfs-kerberos",
                "stock_fixture_kerberos_browser_checks_reuses_and_locks_the_bound_session", environment, keytab_bytes)
            require_running(docker, container, run_id)
            counts = docker.fixture(container, "counts")
            check(counts == {"asIssued": 2, "tgsIssued": 2, "directoriesListed": 20},
                f"unexpected Kerberos application fixture counters: {counts}")
            print(json.dumps({"applicationCounters": counts}), flush=True)
            run_kerberos_test("prisena-storage-access", "hdfs-kerberos,loopback",
                "stock_kerberos_sessions_reuse_refresh_and_drain_at_the_host_boundary", environment, keytab_bytes)
            check(set(runtime.iterdir()) == {keytab} and keytab.read_bytes() == keytab_bytes,
                "Kerberos runtime wrote an unexpected fixture file")
        return
    environment = {**os.environ, "PRISENA_HDFS_FIXTURE_HOST": "127.0.0.1",
        "PRISENA_HDFS_FIXTURE_PORT": str(proof["nameNodePort"]), "PRISENA_HDFS_FIXTURE_USER": proof["reader"],
        "PRISENA_HDFS_FIXTURE_PATH": proof["oracle"], "PRISENA_HDFS_FIXTURE_MUTABLE_PATH": proof["mutable"],
        "PRISENA_HDFS_FIXTURE_DOCKER": docker.cli, "PRISENA_HDFS_FIXTURE_CONTAINER": container,
        "PRISENA_HDFS_FIXTURE_RUN_ID": run_id, "PRISENA_HDFS_FIXTURE_DN_PORT": str(proof["dataNodePort"])}
    subprocess.run(["cargo", "test", "--locked", "-p", "prisena-storage-access", "-p", "prisena-core",
        "--features", "prisena-core/hdfs", "stock_fixture_hdfs", "--", "--ignored"], cwd=REPO, env=environment, check=True)
    subprocess.run(["cargo", "test", "--locked", "-p", "prisena-default-worker", "--lib", "--no-default-features",
        "--features", "plugin-parquet,query,remote-sources", "stock_fixture_hdfs", "--", "--ignored"],
        cwd=REPO, env=environment, check=True)


def check_test_output(output, keytab):
    # The fixture's sole AES key occupies one contiguous 32-byte window.
    markers = (keytab, *(keytab[offset:offset + 32] for offset in range(len(keytab) - 31)))
    for marker in markers:
        numbers = [str(byte).encode("ascii") for byte in marker]
        encoded_markers = (marker, marker.hex().encode("ascii"), base64.b64encode(marker),
            b",".join(numbers), b", ".join(numbers))
        check(all(encoded not in output for encoded in encoded_markers),
            "fixture key material appeared in application test output")


def run_kerberos_test(package, features, name, environment, keytab, cargo_flags=()):
    result = subprocess.run(["cargo", "test", "--locked", "-p", package, *cargo_flags, "--features", features,
        name, "--", "--ignored", "--nocapture"], cwd=REPO, env=environment, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    check_test_output(result.stdout, keytab)
    sys.stdout.buffer.write(result.stdout)
    sys.stdout.buffer.flush()
    check(result.returncode == 0, "stock Kerberos fixture tests failed")


def test_data_transfer(docker, proof, container, run_id, scope):
    require_running(docker, container, run_id)
    with tempfile.TemporaryDirectory(prefix="prisena-stock-token-") as directory:
        keytab = Path(directory) / "client.keytab"
        docker.export_client_keytab(container, keytab)
        environment = {
            **os.environ,
            "PRISENA_TEST_KDC_ADDRESS": f"127.0.0.1:{proof['kdcPort']}",
            "PRISENA_TEST_NAMENODE_ADDRESS": f"127.0.0.1:{proof['nameNodePort']}",
            "PRISENA_TEST_NAMENODE_PROTECTION": proof["protection"],
            "PRISENA_TEST_NAMENODE_TICKET_ENCTYPE": str(proof["ticketEnctype"]),
            "PRISENA_TEST_KDC_KEYTABS": directory,
            "PRISENA_TEST_DATANODE_MODE": proof["dataProfile"],
            "PRISENA_HDFS_FIXTURE_DN_PORT": str(proof["dataNodePort"]),
            "PRISENA_HDFS_FIXTURE_PATH": proof["oracle"],
            "PRISENA_HDFS_FIXTURE_MUTABLE_PATH": proof["mutable"],
            "PRISENA_HDFS_FIXTURE_DOCKER": docker.cli,
            "PRISENA_HDFS_FIXTURE_CONTAINER": container,
            "PRISENA_HDFS_FIXTURE_RUN_ID": run_id,
        }
        keytab_bytes = keytab.read_bytes()
        if scope == "leaf":
            run_kerberos_test("prisena-hdfs-dn", "kerberos", "stock_transfer_ranges_match_the_local_oracle",
                              environment, keytab_bytes)
        else:
            run_kerberos_test("prisena-storage-access", "hdfs-kerberos,loopback",
                              "stock_protected_storage_ranges_keep_the_original_witness_and_links",
                              environment, keytab_bytes)
        if scope == "host":
            require_running(docker, container, run_id)
            run_kerberos_test("prisena-default-worker",
                              "plugin-parquet,query,generate,query-test-controls,remote-sources",
                              "stock_protected_hdfs_through_confined_range_worker",
                              environment, keytab_bytes, ("--lib", "--no-default-features"))
        check(set(Path(directory).iterdir()) == {keytab} and keytab.read_bytes() == keytab_bytes,
              "stock DataNode test changed the fixture credential directory")


def test_ha(docker, before, container, run_id):
    check(before["activeNameNode"] == "nn1" and before["liveDataNodePorts"] == before["dataNodePorts"],
          "the HA proof must start with the first NameNode and all replicas")
    require_running(docker, container, run_id)
    transition = docker.fixture(container, "failover")
    check(transition == {"previousActiveNameNode": "nn1", "activeNameNode": "nn2"}, "unexpected HA transition")
    switched = verify(docker, container, run_id)
    check(switched["activeNameNode"] == "nn2" and switched["replicasPerBlock"] == before["replicasPerBlock"],
          "NameNode failover changed the oracle replicas")
    require_running(docker, container, run_id)
    stopped = docker.fixture(container, "stop-datanode", HA_DATA_NODES[0])
    check(stopped == {"stoppedDataNode": HA_DATA_NODES[0], "dataNodePort": before["dataNodePorts"][0]},
          "HA fixture stopped a different DataNode")
    degraded = verify(docker, container, run_id)
    check(degraded["activeNameNode"] == "nn2" and degraded["liveDataNodePorts"] == before["dataNodePorts"][1:]
          and degraded["replicasPerBlock"] == [2] * len(before["replicasPerBlock"]),
          "the surviving replicas differ from the verified topology")


def ha_environment(docker, before, container, run_id):
    return {**os.environ,
        "PRISENA_TEST_HA_NAME_NODES": ",".join(f"127.0.0.1:{port}" for port in before["nameNodePorts"]),
        "PRISENA_TEST_HA_DATA_PORTS": ",".join(map(str, before["dataNodePorts"])),
        "PRISENA_HDFS_FIXTURE_PATH": before["oracle"], "PRISENA_HDFS_FIXTURE_DOCKER": docker.cli,
        "PRISENA_HDFS_FIXTURE_CONTAINER": container, "PRISENA_HDFS_FIXTURE_RUN_ID": run_id}


def test_ha_replicas(docker, before, container, run_id):
    require_running(docker, container, run_id)
    transition = docker.fixture(container, "failover")
    check(transition == {"previousActiveNameNode": "nn1", "activeNameNode": "nn2"}, "unexpected HA transition")
    environment = ha_environment(docker, before, container, run_id)

    def paired_reads():
        require_running(docker, container, run_id)
        subprocess.run(["cargo", "test", "--locked", "-p", "prisena-core", "--features", "hdfs",
            "stock_ha_explorer_finds_the_replicated_oracle", "--", "--ignored"],
            cwd=REPO, env=environment, check=True)
        features = "plugin-parquet,query,generate,query-test-controls,remote-sources"
        subprocess.run(["cargo", "test", "--locked", "-p", "prisena-default-worker", "--lib",
            "--no-default-features", "--features", features,
            "stock_ha_parquet_matches_local_through_a_confined_worker", "--", "--ignored"],
            cwd=REPO, env=environment, check=True)

    paired_reads()
    counters_before = docker.fixture(container, "replica-reads")
    subprocess.run(["cargo", "test", "--locked", "-p", "prisena-storage-access", "--features", "hdfs",
        "stock_ha_reads_from_a_live_replica_after_the_retained_first_peer_stops", "--", "--ignored", "--nocapture"],
        cwd=REPO, env=environment, check=True)
    deadline = time.monotonic() + 15
    while True:
        require_running(docker, container, run_id)
        counters_after = docker.fixture(container, "replica-reads")
        stopped = counters_before.keys() - counters_after.keys()
        deltas = {name: item["clientReads"] - counters_before[name]["clientReads"]
                  for name, item in counters_after.items()}
        if any(deltas.values()):
            break
        check(time.monotonic() < deadline, "the surviving DataNodes did not record the range read")
        time.sleep(0.5)
    check(len(stopped) == 1 and sorted(deltas.values()) == [0, 1], "expected one failed DataNode and one surviving read endpoint")
    failed = next(iter(stopped))
    served = next(name for name, delta in deltas.items() if delta == 1)
    print(json.dumps({"failedDataNode": failed, "failedEndpoint": counters_before[failed]["endpoint"],
                      "servingDataNode": served, "servingEndpoint": counters_after[served]["endpoint"],
                      "clientReadDeltas": deltas}), flush=True)
    degraded = verify(docker, container, run_id)
    check(degraded["activeNameNode"] == "nn2" and len(degraded["liveDataNodePorts"]) == 2
          and degraded["replicasPerBlock"] == [2] * len(before["replicasPerBlock"]),
          "expected two live replicas for every block after the Prisena range test")
    paired_reads()


def test_ha_layouts(docker, before, container, run_id):
    check(before["layoutSamples"], "the stock HA fixture did not enable layout samples")
    require_running(docker, container, run_id)
    seeded = docker.fixture(container, "seed-layouts")
    check(seeded["counts"] == {"erasureCoded": 1, "encryptionZone": 1}
          and seeded["oracleSha256"] == ORACLE_SHA, "the initial unsupported sample counts differ")
    print(json.dumps(seeded), flush=True)
    environment = ha_environment(docker, before, container, run_id)
    subprocess.run(["cargo", "test", "--locked", "-p", "prisena-core", "--features", "hdfs",
        "stock_ha_explorer_preserves_unreadable_layout_evidence", "--", "--ignored", "--nocapture"],
        cwd=REPO, env=environment, check=True)
    subprocess.run(["cargo", "test", "--locked", "-p", "prisena-default-worker", "--lib",
        "--no-default-features", "--features", "plugin-parquet,query,generate,query-test-controls,remote-sources",
        "stock_ha_refuses_both_unsupported_layouts_on_open_and_live_read", "--", "--ignored", "--nocapture"],
        cwd=REPO, env=environment, check=True)
    require_running(docker, container, run_id)
    final = docker.fixture(container, "verify-layouts")
    check(final["counts"] == {"erasureCoded": 2, "encryptionZone": 2}
          and final["oracleSha256"] == ORACLE_SHA, "the final unsupported sample counts differ")
    print(json.dumps(final), flush=True)


def run_all(docker, args):
    run_id = uuid.uuid4().hex
    container = None
    try:
        transfer = getattr(args, "prisena_transfer", None)
        if transfer:
            profile = HA if transfer in ("ha-replicas", "ha-layouts") else KERBEROS_DATA
            check(docker.profile == profile, f"this Prisena test requires the {profile} profile")
        container = up(docker, args, run_id)
        proof = verify(docker, container, run_id)
        if docker.profile in KERBEROS_PROFILES:
            expected = kerberos_settings(args, docker.profile == KERBEROS_DATA)
            check(all(proof.get(key) == value for key, value in expected.items()),
                  f"fixture proof differs from the requested settings {expected}")
        if transfer == "ha-replicas":
            test_ha_replicas(docker, proof, container, run_id)
        elif transfer == "ha-layouts":
            test_ha_layouts(docker, proof, container, run_id)
        elif docker.profile == HA:
            test_ha(docker, proof, container, run_id)
        elif transfer:
            test_data_transfer(docker, proof, container, run_id, transfer)
        else:
            tests(docker, proof, container, run_id)
    finally:
        exit_code = down(docker, run_id, container)
    check(exit_code == 0, "fixture service exited with an error")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--docker", default="docker")
    parser.add_argument("--nn-port", type=port, default=18_020)
    parser.add_argument("--dn-port", type=port, default=19_866)
    parser.add_argument("--kdc-port", type=port, default=18_088)
    sub = parser.add_subparsers(dest="command", required=True)
    for name in ("up", "run"):
        profile = sub.add_parser(name)
        profile.add_argument("--profile", choices=PROFILES, default=PROFILE)
        profile.add_argument("--protection", choices=PROTECTIONS)
        profile.add_argument("--enctype", choices=ENCTYPES, type=int)
        profile.add_argument("--data-protection", choices=DATA_PROFILES)
        profile.add_argument("--layout-samples", action="store_true")
        if name == "run":
            checks = profile.add_mutually_exclusive_group()
            checks.add_argument("--prisena-transfer", "--prisena-token-transfer",
                                dest="prisena_transfer", action="store_const", const="leaf")
            checks.add_argument("--prisena-storage-range",
                                dest="prisena_transfer", action="store_const", const="storage")
            checks.add_argument("--prisena-host-range",
                                dest="prisena_transfer", action="store_const", const="host")
            checks.add_argument("--prisena-ha-replicas",
                                dest="prisena_transfer", action="store_const", const="ha-replicas")
            checks.add_argument("--prisena-ha-layouts",
                                dest="prisena_transfer", action="store_const", const="ha-layouts")
    for name in ("verify", "status", "down"):
        sub.add_parser(name).add_argument("--profile", choices=PROFILES, default=PROFILE)
    for name in ("failover", "stop-datanode", "replica-reads", "replace-live-layouts"):
        control = sub.add_parser(name)
        control.set_defaults(profile=HA)
        control.add_argument("--container-id", help=argparse.SUPPRESS)
        control.add_argument("--run-id", help=argparse.SUPPRESS)
        if name == "stop-datanode":
            control.add_argument("node", choices=HA_DATA_NODES)
    mutation = sub.add_parser("mutate")
    mutation.add_argument("action", choices=("append", "rewrite", "delete"))
    mutation.add_argument("--profile", choices=(PROFILE, KERBEROS_DATA), default=PROFILE)
    mutation.add_argument("--container-id", help=argparse.SUPPRESS)
    mutation.add_argument("--run-id", help=argparse.SUPPRESS)
    args = parser.parse_args()
    docker = Docker(args.docker, getattr(args, "profile", PROFILE))
    if args.command == "run":
        run_all(docker, args)
    elif args.command == "up":
        run_id = uuid.uuid4().hex
        try:
            up(docker, args, run_id)
        except BaseException:
            down(docker, run_id)
            raise
    elif args.command == "verify":
        verify(docker)
    elif args.command == "down":
        down(docker)
    elif args.command == "status":
        state = docker.owned()
        print(json.dumps({"profile": docker.profile, "running": bool(state and state["State"]["Running"])}))
    elif args.command in ("failover", "stop-datanode", "replica-reads", "replace-live-layouts"):
        if args.command == "replace-live-layouts":
            check(args.container_id and args.run_id, "layout replacement requires the owned run identity")
        state = require_running(docker, args.container_id, args.run_id)
        node = (args.node,) if args.command == "stop-datanode" else ()
        print(json.dumps(docker.fixture(state["Id"], args.command, *node)))
    else:
        state = require_running(docker, args.container_id, args.run_id)
        print(json.dumps(docker.fixture(state["Id"], "mutate", args.action)))


def interrupted(*_):
    raise KeyboardInterrupt


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, interrupted)
    try:
        main()
    except KeyboardInterrupt:
        raise SystemExit(130) from None
    except (FixtureError, OSError, subprocess.SubprocessError) as error:
        raise SystemExit(str(error)) from error
