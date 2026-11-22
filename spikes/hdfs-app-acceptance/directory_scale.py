#!/usr/bin/env python3
"""Measure each stock HDFS directory in a fresh Core process."""

import argparse
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import time
import uuid

sys.path.insert(0, str(Path(__file__).resolve().parent))
from acceptance import (
    Docker, FixtureError, HERE, IMAGE, LABEL, RUN_LABEL, REPO, check, down,
    interrupted, port, require_running,
)

TEST_COMMAND = (
    "cargo", "test", "--quiet", "-p", "prisena-core", "--locked",
    "--features", "hdfs,storage-browser-measurements",
)


class DirectoryScaleDocker(Docker):
    def __init__(self):
        super().__init__("docker", "directory-scale")
        self.name = "prisena-hdfs-directory-scale"
        self.program = ["/usr/bin/python3", "-I", "-B", "/fixture/directory_scale.py"]


def start(docker, args, run_id):
    check(docker.owned() is None, f"{docker.name} already exists")
    image = json.loads(docker.run("image", "inspect", IMAGE).stdout)[0]
    check(image["Id"] == IMAGE and image["Os"] == "linux" and image["Architecture"] == "arm64",
          "the cached Hadoop image differs from the pinned ARM64 runtime")
    return docker.run(
        "run", "--detach", "--name", docker.name,
        "--label", f"{LABEL}={docker.profile}", "--label", f"{RUN_LABEL}={run_id}",
        "--pull", "never", "--init", "--network", "bridge", "--read-only",
        "--cap-drop", "ALL", "--security-opt", "no-new-privileges", "--memory", "4g",
        "--tmpfs", "/state:rw,nosuid,nodev,noexec,size=536870912,mode=0700",
        "--tmpfs", "/tmp:rw,nosuid,nodev,size=134217728",
        "--mount", f"type=bind,src={HERE / 'container'},dst=/fixture,readonly",
        "--publish", f"127.0.0.1:{args.port}:{args.port}/tcp", "--entrypoint", docker.program[0],
        IMAGE, *docker.program[1:], str(args.port), str(args.listing_batch),
    ).stdout.strip()


def wait_ready(docker, container, run_id, args):
    deadline = time.monotonic() + 180
    while time.monotonic() < deadline:
        state = require_running(docker, container, run_id)
        ready = docker.run("exec", container, "cat", "/state/ready.json", checked=False)
        if ready.returncode == 0:
            published = {key: value for key, value in state["NetworkSettings"]["Ports"].items() if value}
            check(published == {f"{args.port}/tcp": [{"HostIp": "127.0.0.1", "HostPort": str(args.port)}]},
                  "expected only the fixture NameNode port on loopback")
            return json.loads(ready.stdout)
        time.sleep(1)
    raise FixtureError("stock directory fixture setup timed out")


def sample(args, entries):
    result = subprocess.run(
        [*TEST_COMMAND, "stock_hdfs_directory_scale", "--", "--ignored", "--nocapture"],
        cwd=REPO, env={**os.environ, "PRISENA_HDFS_SCALE_PORT": str(args.port),
                       "PRISENA_HDFS_SCALE_ENTRIES": str(entries)},
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=180,
    )
    records = [json.loads(line.removeprefix("HDFS_DIRECTORY_SCALE ")) for line in
               result.stdout.splitlines() if line.startswith("HDFS_DIRECTORY_SCALE ")]
    check(result.returncode == 0 and len(records) == 1, result.stdout)
    return records[0]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=port, default=18037)
    parser.add_argument("--listing-batch", type=int, choices=(256, 1000), default=1000)
    parser.add_argument("--samples", type=int, choices=range(1, 11), default=5)
    args = parser.parse_args()
    subprocess.run([*TEST_COMMAND, "--no-run"], cwd=REPO, stdin=subprocess.DEVNULL, check=True)
    docker = DirectoryScaleDocker()
    run_id = uuid.uuid4().hex
    container = None
    try:
        container = start(docker, args, run_id)
        ready = wait_ready(docker, container, run_id, args)
        print(json.dumps(ready), flush=True)
        previous = docker.fixture(container, "counts")
        for iteration in range(1, args.samples + 1):
            for entries in ready["directoryEntries"]:
                record = sample(args, entries)
                require_running(docker, container, run_id)
                current = docker.fixture(container, "counts")
                requests = {method: current.get(f"{entries}:{method}", 0)
                            - previous.get(f"{entries}:{method}", 0)
                            for method in ("getfileinfo", "listStatus")}
                check(requests["getfileinfo"] > 0 and requests["listStatus"] > 0,
                      f"stock NameNode audit counts are missing: {requests}")
                print(json.dumps({**record, "run": iteration, "listing_batch": args.listing_batch,
                                  "namenode_requests": requests}), flush=True)
                previous = current
    except BaseException:
        if container is not None:
            logs = docker.run("logs", "--tail", "40", container, checked=False)
            print(logs.stdout + logs.stderr, file=sys.stderr)
        raise
    finally:
        exit_code = down(docker, run_id, container)
    check(exit_code == 0, f"stock directory fixture exit {exit_code}")


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, interrupted)
    try:
        main()
    except KeyboardInterrupt:
        raise SystemExit(130) from None
    except (FixtureError, OSError, subprocess.SubprocessError) as error:
        raise SystemExit(str(error)) from error
