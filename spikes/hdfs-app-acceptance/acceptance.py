#!/usr/bin/env python3
"""Start, verify, test and remove the owned stock SIMPLE HDFS fixture."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import time
import uuid


HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
IMAGE = "sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775"
NAME = "prisena-hdfs-simple-acceptance"
LABEL = "prisena.hdfs.acceptance"
RUN_LABEL = LABEL + ".run"
PROFILE = "simple"
ORACLE = REPO / "test-data" / "prisena-demo.parquet"
ORACLE_SHA = "78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588"
FIXTURE = ["/usr/bin/python3", "-I", "-B", "/fixture/fixture.py"]


class FixtureError(Exception):
    pass


def check(condition, message):
    if not condition:
        raise FixtureError(message)


class Docker:
    def __init__(self, cli):
        self.cli = cli

    def run(self, *command, timeout=45, checked=True):
        result = subprocess.run([self.cli, *command], stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=timeout)
        if checked and result.returncode:
            raise FixtureError(f"docker {command[0]} failed: {result.stderr.strip()[-1_000:]}")
        return result

    def owned(self, reference=NAME):
        result = self.run("container", "inspect", reference, checked=False)
        if result.returncode:
            if "No such container" in result.stderr or "No such object" in result.stderr:
                return None
            raise FixtureError(f"cannot inspect Docker fixture: {result.stderr.strip()[-500:]}")
        state = json.loads(result.stdout)[0]
        check(state.get("Name") == "/" + NAME and state["Image"] == IMAGE
            and (state["Config"].get("Labels") or {}).get(LABEL) == PROFILE,
            f"{NAME} is owned by another workload")
        return state

    def fixture(self, container, *args):
        output = self.run("exec", container, *FIXTURE, *args, timeout=60).stdout
        return json.loads(output)


def port(value):
    n = int(value)
    if not 1_024 <= n <= 65_535:
        raise argparse.ArgumentTypeError("expected a non-privileged TCP port")
    return n


def check_ports(nn_port, dn_port):
    check(nn_port != dn_port, "NameNode and DataNode ports must differ")
    for number in (nn_port, dn_port):
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
            try:
                listener.bind(("127.0.0.1", number))
            except OSError as error:
                raise FixtureError(f"loopback port {number} is unavailable: {error.strerror}") from error


def verify_publication(state, nn_port, dn_port):
    published = {key: value for key, value in state["NetworkSettings"]["Ports"].items() if value}
    expected = {f"{number}/tcp": [{"HostIp": "127.0.0.1", "HostPort": str(number)}]
        for number in (nn_port, dn_port)}
    check(published == expected, "expected only the two SIMPLE ports on loopback")


def up(docker, args, run_id):
    check(docker.owned() is None, f"{NAME} already exists; use down before up")
    image = json.loads(docker.run("image", "inspect", IMAGE).stdout)[0]
    check(image["Id"] == IMAGE and image["Os"] == "linux" and image["Architecture"] == "arm64",
        "the cached Hadoop image differs from the pinned ARM64 runtime")
    check(hashlib.sha256(ORACLE.read_bytes()).hexdigest() == ORACLE_SHA,
        "the tracked Parquet oracle differs")
    check_ports(args.nn_port, args.dn_port)
    print(f"Starting stock SIMPLE HDFS on 127.0.0.1:{args.nn_port}", flush=True)
    result = docker.run("run", "--detach", "--name", NAME,
        "--label", f"{LABEL}={PROFILE}", "--label", f"{RUN_LABEL}={run_id}",
        "--pull", "never", "--init", "--network", "bridge", "--read-only",
        "--cap-drop", "ALL", "--security-opt", "no-new-privileges", "--memory", "3g",
        "--tmpfs", "/state:rw,nosuid,nodev,noexec,size=402653184,mode=0700",
        "--tmpfs", "/tmp:rw,nosuid,nodev,size=134217728",
        "--mount", f"type=bind,src={HERE / 'container'},dst=/fixture,readonly",
        "--mount", f"type=bind,src={ORACLE},dst=/oracle.parquet,readonly",
        "--publish", f"127.0.0.1:{args.nn_port}:{args.nn_port}/tcp",
        "--publish", f"127.0.0.1:{args.dn_port}:{args.dn_port}/tcp",
        "--entrypoint", FIXTURE[0], IMAGE, *FIXTURE[1:], "serve", str(args.nn_port), str(args.dn_port))
    container = result.stdout.strip()
    deadline = time.monotonic() + 150
    while time.monotonic() < deadline:
        state = docker.owned(container)
        if not state or not state["State"]["Running"]:
            log = docker.run("logs", "--tail", "100", container, checked=False)
            raise FixtureError(f"stock fixture exited during setup\n{(log.stdout + log.stderr)[-14_000:]}")
        if docker.run("exec", container, "test", "-f", "/state/ready.json", checked=False).returncode == 0:
            verify_publication(state, args.nn_port, args.dn_port)
            return container
        time.sleep(1)
    raise FixtureError("stock fixture setup timed out")


def require_running(docker, container=None, run_id=None):
    state = docker.owned(container or NAME)
    check(state and state["State"]["Running"], "the SIMPLE fixture is unavailable; run up")
    if container is not None or run_id is not None:
        check(state["Id"] == container and state["Config"]["Labels"].get(RUN_LABEL) == run_id,
            "the SIMPLE fixture run changed")
    return state


def verify(docker, container=None, run_id=None):
    state = require_running(docker, container, run_id)
    proof = docker.fixture(state["Id"], "verify")
    verify_publication(state, proof["nameNodePort"], proof["dataNodePort"])
    print(json.dumps(proof, indent=2), flush=True)
    return proof


def down(docker, run_id=None, container=None):
    state = docker.owned(container or NAME)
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
    check(docker.owned(container) is None, "SIMPLE fixture container was not removed")
    print(f"Removed {NAME}; container exit {exit_code}", flush=True)
    return exit_code


def tests(docker, proof, container, run_id):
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


def run_all(docker, args):
    run_id = uuid.uuid4().hex
    container = None
    try:
        container = up(docker, args, run_id)
        tests(docker, verify(docker, container, run_id), container, run_id)
    finally:
        exit_code = down(docker, run_id, container)
    check(exit_code == 0, "fixture service exited with an error")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--docker", default="docker")
    parser.add_argument("--nn-port", type=port, default=18_020)
    parser.add_argument("--dn-port", type=port, default=19_866)
    sub = parser.add_subparsers(dest="command", required=True)
    for name in ("up", "run"):
        sub.add_parser(name).add_argument("--profile", choices=(PROFILE,), default=PROFILE)
    for name in ("verify", "status", "down"):
        sub.add_parser(name)
    mutation = sub.add_parser("mutate")
    mutation.add_argument("action", choices=("append", "rewrite", "delete"))
    mutation.add_argument("--container-id", help=argparse.SUPPRESS)
    mutation.add_argument("--run-id", help=argparse.SUPPRESS)
    args = parser.parse_args()
    docker = Docker(args.docker)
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
        print(json.dumps({"profile": PROFILE, "running": bool(state and state["State"]["Running"])}))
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
