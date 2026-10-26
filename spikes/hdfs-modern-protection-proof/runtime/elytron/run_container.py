#!/usr/bin/env python3
"""Run the stock Java/Hadoop SASL probe in one owned, networkless container."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time

IMAGE = "sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775"
BASE = "sha256:2e8664b532760cc77bd0d4686b691b567a46f8347c0d5c83e4ffbf60f80f5727"
MAX_LOG = 2 * 1024 * 1024
MAX_SECONDS = 120

def local_docker_host(value):
    """Accept only an explicit existing local Unix socket within sockaddr bounds."""
    if not value.startswith("unix:///"):
        raise argparse.ArgumentTypeError("docker host must be unix:///absolute/path/to/docker.sock")
    socket_path = value[len("unix://"):]
    try:
        path_bytes = socket_path.encode("utf-8")
    except UnicodeError as error:
        raise argparse.ArgumentTypeError("docker socket path must be valid UTF-8") from error
    if (len(path_bytes) > 103
            or any(ord(char) < 32 or ord(char) == 127 for char in socket_path)
            or any(char in socket_path for char in "%?#")):
        raise argparse.ArgumentTypeError("docker socket path must be unescaped, at most 103 UTF-8 bytes, without control/query/fragment characters")
    if not Path(socket_path).is_socket():
        raise argparse.ArgumentTypeError("docker host must name an existing local Unix socket")
    return value

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--docker-host", required=True, type=local_docker_host,
                        help="explicit existing local Unix socket: unix:///absolute/path/to/docker.sock")
    parser.add_argument("--runtime-root", required=True)
    parser.add_argument("--source", required=True)
    parser.add_argument("--dependencies", required=True)
    parser.add_argument("--dependency-manifest", required=True)
    args = parser.parse_args()
    runtime = Path(args.runtime_root).resolve()
    source = Path(args.source).resolve()
    if not runtime.name.startswith("prisena-hdfs-modern-proof-") or runtime.parent != Path("/private/tmp"):
        raise SystemExit("runtime must be an owned /private/tmp/prisena-hdfs-modern-proof-* root")
    if not (runtime / "docker-config" / "config.json").is_file() or not (runtime / "dummy-krb5.conf").is_file():
        raise SystemExit("private config/dummy realm must already exist")
    if not (source / "run.sh").is_file():
        raise SystemExit("probe source run.sh is absent")
    output = runtime / "output"
    output.mkdir(mode=0o700, exist_ok=True)
    if any(output.iterdir()):
        raise SystemExit("refusing nonempty output directory")
    name = "prisena-hdfs-elytron-" + runtime.name.rsplit(".", 1)[-1]
    docker = ["docker", "--config", str(runtime / "docker-config"), "--host", args.docker_host]
    docker_env = {key: value for key, value in os.environ.items() if not key.startswith("DOCKER_")}
    def call(*parts, **kwargs):
        return subprocess.run(docker + list(parts), check=True, text=True, capture_output=True, env=docker_env, **kwargs)
    images = {}
    for identity in [IMAGE, BASE]:
        raw = json.loads(call("image", "inspect", identity).stdout)[0]
        images[identity] = {key: raw.get(key) for key in ["Id", "Os", "Architecture", "Size", "RepoDigests"]}
    source_hashes = {str(p.relative_to(source)): hashlib.sha256(p.read_bytes()).hexdigest()
                     for p in sorted(source.rglob("*")) if p.is_file()}
    java_opts = "-Xmx256m -XX:MaxMetaspaceSize=128m -XX:ActiveProcessorCount=2 -Djava.io.tmpdir=/tmp -Duser.home=/tmp -Djava.security.krb5.conf=/probe-krb5.conf -Djava.security.krb5.realm=PRISENA.PROBE -Djava.security.krb5.kdc=127.0.0.1:9"
    dependencies = Path(args.dependencies).resolve()
    dependency_manifest = json.loads(Path(args.dependency_manifest).read_text())
    for row in dependency_manifest["entries"]:
        file = dependencies / row["file"]
        if not file.is_file() or hashlib.sha256(file.read_bytes()).hexdigest() != row["sha256"]:
            raise SystemExit("public classpath artifact hash mismatch: " + row["file"])
    if len(list(dependencies.glob("*.jar"))) != dependency_manifest["selectedJarCount"]:
        raise SystemExit("unexpected classpath JAR count")
    create = [
        "create", "--name", name, "--label", "org.prisena.proof=" + name,
        "--network", "none", "--read-only", "--cap-drop", "ALL",
        "--security-opt", "no-new-privileges", "--memory", "768m", "--cpus", "2",
        "--pids-limit", "128", "--ulimit", "fsize=8388608:8388608", "--user", f"{os.getuid()}:{os.getgid()}",
        "--tmpfs", "/tmp:rw,nosuid,nodev,size=64m,mode=1777",
        "--log-driver", "json-file", "--log-opt", "max-size=1m", "--log-opt", "max-file=1",
        "--env", "JAVA_TOOL_OPTIONS=" + java_opts,
        "--env", "KRB5_CONFIG=/probe-krb5.conf",
        "--mount", f"type=bind,source={source},target=/probe,readonly",
        "--mount", f"type=bind,source={output},target=/owned-output",
        "--mount", f"type=bind,source={dependencies},target=/probe-deps,readonly",
        "--mount", f"type=bind,source={Path(__file__).resolve().parent},target=/probe-runtime,readonly",
        "--mount", f"type=bind,source={runtime / 'dummy-krb5.conf'},target=/probe-krb5.conf,readonly",
        "--entrypoint", "/usr/bin/timeout", IMAGE,
        "90", "/bin/bash", "/probe-runtime/run-in-container.sh",
    ]
    record = {
        "startedAtUtc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "scope": "added Elytron SCRAM 2.6.0.Final synthetic in-memory provider experiment on exact cached Hadoop/Temurin base; no TLS, HDFS, GSS authentication or application acceptance",
        "dockerHost": args.docker_host,
        "containerName": name, "images": images, "sourceSha256": source_hashes,
        "dummyKrb5Sha256": hashlib.sha256((runtime / "dummy-krb5.conf").read_bytes()).hexdigest(),
        "dockerCreateArguments": create,
        "publicDependencyArtifacts": dependency_manifest,
        "dependencyManifestSha256": hashlib.sha256(Path(args.dependency_manifest).read_bytes()).hexdigest(),
        "runtimeSourceSha256": {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(Path(__file__).resolve().parent.glob("*.py"))} | {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(Path(__file__).resolve().parent.glob("*.sh"))},
        "limits": {"hostSeconds": MAX_SECONDS, "containerSeconds": 90, "logBytes": MAX_LOG, "memoryBytes": 805306368, "cpus": 2, "pids": 128, "tmpfsBytes": 67108864, "maxRegularFileBytes": 8388608},
    }
    created = False
    try:
        container_id = call(*create).stdout.strip()
        created = True
        record["containerId"] = container_id
        inspect = json.loads(call("inspect", name).stdout)[0]
        assert inspect["Image"] == IMAGE
        assert inspect["HostConfig"]["NetworkMode"] == "none"
        assert inspect["HostConfig"]["ReadonlyRootfs"] is True
        assert inspect["Config"]["Entrypoint"] == ["/usr/bin/timeout"]
        assert inspect["Config"]["Labels"]["org.prisena.proof"] == name
        record["creationAssertions"] = "passed"
        log_path = runtime / "container-console.log"
        with log_path.open("wb") as log:
            process = subprocess.Popen(docker + ["start", "--attach", name], stdout=log, stderr=subprocess.STDOUT, env=docker_env)
            started = time.monotonic()
            while process.poll() is None:
                if time.monotonic() - started > MAX_SECONDS or log_path.stat().st_size > MAX_LOG:
                    record["hostBudgetExceeded"] = True
                    subprocess.run(docker + ["kill", name], capture_output=True, check=False, env=docker_env)
                    process.wait(timeout=10)
                    break
                time.sleep(0.1)
            record["attachExitCode"] = process.wait()
        inspect = json.loads(call("inspect", name).stdout)[0]
        record["state"] = {key: inspect["State"].get(key) for key in ["Status", "ExitCode", "OOMKilled", "Error", "StartedAt", "FinishedAt"]}
        record["outputSha256"] = {str(p.relative_to(output)): hashlib.sha256(p.read_bytes()).hexdigest()
                                 for p in sorted(output.rglob("*")) if p.is_file()}
        record["outputBytes"] = sum(p.stat().st_size for p in output.rglob("*") if p.is_file())
        record["consoleSha256"] = hashlib.sha256(log_path.read_bytes()).hexdigest()
        record["consoleBytes"] = log_path.stat().st_size
        if record["outputBytes"] > 32 * 1024 * 1024:
            raise RuntimeError("probe exceeded recorded output-file budget")
    finally:
        if created:
            inspect = json.loads(call("inspect", name).stdout)[0]
            assert inspect["Config"]["Labels"]["org.prisena.proof"] == name
            if inspect["State"]["Running"]:
                subprocess.run(docker + ["kill", name], capture_output=True, check=False, env=docker_env)
            call("rm", name)
            record["ownedContainerRemoved"] = True
        record["finishedAtUtc"] = datetime.datetime.now(datetime.timezone.utc).isoformat()
        (runtime / "runtime-cohort.json").write_text(json.dumps(record, indent=2) + "\n")
    print(json.dumps({"runtime": str(runtime), "containerState": record.get("state"), "removed": record.get("ownedContainerRemoved"), "outputBytes": record.get("outputBytes")}, indent=2))

if __name__ == "__main__":
    main()
