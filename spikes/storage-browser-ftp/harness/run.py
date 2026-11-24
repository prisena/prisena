#!/usr/bin/env python3
"""WP11a container harness: vsftpd, Pure-FTPd and ProFTPD on 127.0.0.1.

Subcommands: up, matrix, perf (the WP11a-0 prototype routes), driver (the
formal prisena-core FTPS Driver: matrix through its ignored harness tests,
with a [::1] truncation relay, capture, then performance passes), capture,
down, and all
(up + the selected routes + down; --driver formal|prototype|both|storage-access, default
formal; --with-nosize adds only the opt-in capture cohort). Containers, the fixture volume and generated secrets are always
removed by `down` (and by `all` in a finally block). Nothing here contacts a
remote host except Docker/APK fetches while building the images.
"""

import argparse
import datetime
import fcntl
import hashlib
import json
import os
import pathlib
import platform
import re
import secrets
import shutil
import socket
import subprocess
import sys
import time

SPIKE = pathlib.Path(__file__).resolve().parent.parent
HARNESS = SPIKE / "harness"
# Honor the coordinator's shared target lease for both spike and Core builds.
HARNESS_PROFILE = "release"
DRIVER_BINARY = None
TARGET = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", str(SPIKE / "target")))
BINARY = TARGET / HARNESS_PROFILE / "ftp-spike"
REPOSITORY = SPIKE.parent.parent
DRIVER_SOURCES = REPOSITORY / "crates" / "prisena-core" / "src" / "workspace_browser" / "driver" / "ftp"
DRIVER_TESTS = "workspace_browser::driver::ftp::harness::"
FIXTURE_RUN_ID = os.environ.get("PRISENA_FTP_FIXTURE_RUN_ID", "")
if FIXTURE_RUN_ID and not re.fullmatch(r"[a-z0-9][a-z0-9-]{0,23}", FIXTURE_RUN_ID):
    raise SystemExit("invalid PRISENA_FTP_FIXTURE_RUN_ID")
FIXTURE_SUFFIX = f"-{FIXTURE_RUN_ID}" if FIXTURE_RUN_ID else ""
PREFIX = f"prisena-ftp-spike{FIXTURE_SUFFIX}"
WORK = SPIKE / f"work{FIXTURE_SUFFIX}"
OWNER_LABEL = "org.prisena.ftps-fixture.owner"
TAG = "20261029"
BASE_IMAGE = (
    "alpine:3.24@sha256:be2656061b536c1883c4034790e21d0a09c5aaaf51968b89368a3c0371ea2c9a"
)
VOLUME = f"{PREFIX}-fixtures"
IMAGES = {name: f"{PREFIX}-{name}:{TAG}" for name in ("vsftpd", "pure-ftpd", "proftpd")}

SERVERS = [
    {
        "name": "vsftpd",
        "image": "vsftpd",
        "explicit": 2121,
        "implicit": 2990,
        "plain": 2125,
        "passive": [30000, 30009],
        "implicit_passive": [30010, 30019],
        "extra_ranges": [[30060, 30069]],
        "mlsd": False,
        "ports": {21: 2121, 990: 2990, 2121: 2125},
        "env": {},
        "version_cmd": "vsftpd -v 0>&1 2>&1 || true",
    },
    {
        "name": "pure-ftpd",
        "image": "pure-ftpd",
        "explicit": 2122,
        "passive": [30020, 30029],
        "mlsd": True,
        "ports": {21: 2122},
        "env": {"PASV_MIN": "30020", "PASV_MAX": "30029", "LIST_LIMIT": "2000:5"},
        "version_cmd": "pure-ftpd --help 2>&1 | head -1",
    },
    {
        "name": "pure-ftpd-raised",
        "image": "pure-ftpd",
        "explicit": 2123,
        "passive": [30030, 30039],
        "mlsd": True,
        "ports": {21: 2123},
        "env": {"PASV_MIN": "30030", "PASV_MAX": "30039", "LIST_LIMIT": "2000000:5"},
        "version_cmd": "pure-ftpd --help 2>&1 | head -1",
    },
    {
        "name": "proftpd",
        "image": "proftpd",
        "explicit": 2124,
        "implicit": 2991,
        "passive": [30040, 30049],
        "implicit_passive": [30050, 30059],
        "mlsd": True,
        "ports": {21: 2124, 990: 2991},
        "env": {},
        "version_cmd": "proftpd -v 2>&1",
    },
]

NO_SIZE_SERVER = {
    # WP12c fixture variant of the exact pinned Pure-FTPd source.
    "name": "pure-ftpd-no-size",
    "image": "pure-ftpd",
    "explicit": 2126,
    "passive": [30070, 30079],
    "mlsd": True,
    "ports": {21: 2126},
    "env": {"PASV_MIN": "30070", "PASV_MAX": "30079", "LIST_LIMIT": "2000:5",
            "CAPTURE_NO_SIZE": "1"},
    "version_cmd": "pure-ftpd-no-size --help 2>&1 | head -1",
}

def selected_servers(with_nosize=False):
    return SERVERS + ([NO_SIZE_SERVER] if with_nosize else [])


def configured_servers():
    config = WORK / "config.json"
    enabled = config.exists() and json.loads(config.read_text()).get("with_nosize", False)
    return selected_servers(enabled)


def log(message):
    print(f"[harness] {message}", file=sys.stderr, flush=True)


def run(args, check=True, capture=False, timeout=600, **kwargs):
    result = subprocess.run(
        args,
        check=False,
        capture_output=capture,
        text=True,
        timeout=timeout,
        **kwargs,
    )
    if check and result.returncode != 0:
        detail = result.stderr if capture else ""
        raise SystemExit(f"command failed ({result.returncode}): {args[:4]} {detail[-2000:]}")
    return result


def container(server):
    return f"{PREFIX}-{server['name']}"


def host_ports(server):
    ports = list(server["ports"].values())
    for low, high in [server["passive"]] + (
        [server["implicit_passive"]] if "implicit_passive" in server else []
    ) + server.get("extra_ranges", []):
        ports.extend(range(low, high + 1))
    return ports


def assert_ports_free(servers):
    busy = []
    for server in servers:
        for port in host_ports(server):
            for family, address in ((socket.AF_INET, "127.0.0.1"), (socket.AF_INET6, "::1")):
                probe = socket.socket(family, socket.SOCK_STREAM)
                try:
                    probe.bind((address, port))
                except OSError:
                    busy.append(f"{address}:{port}")
                finally:
                    probe.close()
    if busy:
        raise SystemExit(f"ports in use: {busy[:10]}")


def profile_args():
    return ["--release"] if HARNESS_PROFILE == "release" else []


def build_binary():
    log(f"building ftp-spike ({HARNESS_PROFILE}, locked)")
    run(["cargo", "build", *profile_args(), "--locked", "--manifest-path", str(SPIKE / "Cargo.toml")])


def reserve_fixture():
    if WORK.is_symlink():
        raise SystemExit("fixture work directory must be local to this checkout")
    WORK.mkdir(parents=True, exist_ok=True)
    if any(os.path.lexists(WORK / name) for name in ("secrets", "tls")):
        raise SystemExit("fixture work directory already contains sign-in material")
    try:
        with (WORK / "owner").open("x") as marker:
            marker.write(secrets.token_hex(16) + "\n")
    except FileExistsError:
        raise SystemExit("fixture run is already reserved") from None
    for name in ("config", "results", "matrix", "perf", "driver-matrix", "driver-capture",
                 "driver-perf", "driver-layout", "driver-slice"):
        (WORK / f"{name}.json").unlink(missing_ok=True)


def fixture_label():
    try:
        owner = (WORK / "owner").read_text().strip()
    except OSError:
        raise SystemExit("fixture run has no readable ownership record") from None
    if not re.fullmatch(r"[0-9a-f]{32}", owner):
        raise SystemExit("invalid fixture ownership record")
    return f"{OWNER_LABEL}={owner}"


def up(with_nosize=False, layout_trace=False, with_parquet_copy=False):
    owner = fixture_label()
    servers = selected_servers(with_nosize)
    run(["docker", "version", "--format", "{{.Server.Version}}"], capture=True)
    assert_ports_free(servers)
    build_binary()
    (WORK / "secrets").mkdir(parents=True)
    (WORK / "fixtures").mkdir(exist_ok=True)
    os.chmod(WORK / "secrets", 0o700)
    password = secrets.token_urlsafe(24)
    password_file = WORK / "secrets" / "ftp_pass"
    password_file.write_text(password + "\n")
    os.chmod(password_file, 0o644)
    run([str(BINARY), "gen-certs", "--out", str(WORK / "tls")])
    run(["docker", "volume", "create", "--label", owner, VOLUME], capture=True)
    label_format = '{{index .Labels "' + OWNER_LABEL + '"}}'
    volume_owner = run(["docker", "volume", "inspect", "--format", label_format, VOLUME], capture=True)
    if volume_owner.stdout.strip() != owner.split("=", 1)[1]:
        raise SystemExit("fixture volume belongs to a different run")
    for name, image in IMAGES.items():
        log(f"building image {image}")
        extra = ["--build-arg", "WITH_NOSIZE=1"] if with_nosize and name == "pure-ftpd" else []
        run(["docker", "build", "--quiet", "--label", owner, "-t", image, *extra, str(HARNESS / name)], capture=True, timeout=900)
    log("seeding fixtures (small, 100k, 1M entries)")
    started = time.monotonic()
    parquet_mount = ["-v", f"{REPOSITORY / 'test-data/prisena-demo.parquet'}:/seed-prisena-demo.parquet:ro"] if with_parquet_copy else []
    seeded = run(
        [
            "docker", "run", "--rm", "--network", "none", "--label", owner,
            "-v", f"{VOLUME}:/srv/ftp",
            "-v", f"{HARNESS / 'seed.sh'}:/seed.sh:ro",
            *parquet_mount,
            BASE_IMAGE, "sh", "/seed.sh",
        ],
        capture=True,
        timeout=1800,
    )
    (WORK / "fixtures" / "small.manifest").write_text(seeded.stdout)
    (WORK / "fixtures" / "skips.manifest").write_text("".join(
        line[len("skips "):] + "\n"
        for line in seeded.stderr.splitlines() if line.startswith("skips ")
    ))
    (WORK / "fixtures" / "seed.log").write_text(seeded.stderr)
    log(f"seeded in {time.monotonic() - started:.1f}s: {seeded.stderr.strip()}")
    for server in servers:
        args = [
            "docker", "run", "-d", "--name", container(server), "--label", owner,
            "--security-opt", "no-new-privileges",
            "-v", f"{VOLUME}:/srv/ftp:ro",
            "-v", f"{WORK / 'tls'}:/tls:ro",
            "-v", f"{WORK / 'secrets'}:/run/secrets:ro",
        ]
        for inner, outer in server["ports"].items():
            args += ["-p", f"127.0.0.1:{outer}:{inner}"]
        for low, high in [server["passive"]] + (
            [server["implicit_passive"]] if "implicit_passive" in server else []
        ) + server.get("extra_ranges", []):
            args += ["-p", f"127.0.0.1:{low}-{high}:{low}-{high}"]
        for key, value in server["env"].items():
            args += ["-e", f"{key}={value}"]
        if layout_trace and server["image"] == "pure-ftpd":
            args += ["-e", "LAYOUT_TRACE=1"]
        args.append(IMAGES[server["image"]])
        run(args, capture=True)
    for server in servers:
        wait_ready(server)
    config = {
        "tls_dir": str(WORK / "tls"),
        "server_name": "localhost",
        "user": "spike",
        "password_file": str(password_file),
        "small_manifest": str(WORK / "fixtures" / "small.manifest"),
        "skips_manifest": str(WORK / "fixtures" / "skips.manifest"),
        "capture_change_helper": str(HARNESS / "capture-change.sh"),
        "layout_count_helper": str(HARNESS / "layout-counts.py"),
        "servers": [
            {key: server[key] for key in (
                "name", "explicit", "implicit", "plain", "passive", "implicit_passive", "mlsd",
            ) if key in server}
            for server in SERVERS
        ],
    }
    config["with_nosize"] = with_nosize
    config["capture_servers"] = [
        {key: server[key] for key in ("name", "explicit", "implicit", "plain", "mlsd") if key in server}
        for server in servers
    ]
    (WORK / "config.json").write_text(json.dumps(config, indent=2))
    log("servers ready")


def wait_ready(server):
    deadline = time.monotonic() + 60
    ports = [server["explicit"]] + ([server["plain"]] if "plain" in server else [])
    for port in ports:
        while True:
            try:
                with socket.create_connection(("127.0.0.1", port), timeout=2) as probe:
                    probe.settimeout(5)
                    banner = probe.recv(512)
                    if banner.startswith(b"220"):
                        break
            except OSError:
                pass
            if time.monotonic() > deadline:
                logs = run(["docker", "logs", container(server)], check=False, capture=True)
                raise SystemExit(f"{server['name']} not ready on {port}: {logs.stdout[-2000:]} {logs.stderr[-2000:]}")
            time.sleep(0.5)


def server_connections(server):
    """ESTABLISHED TCP connections inside the container (/proc/net/tcp*)."""
    result = run(
        ["docker", "exec", container(server), "sh", "-c", "cat /proc/net/tcp /proc/net/tcp6 2>/dev/null"],
        check=False,
        capture=True,
    )
    if result.returncode != 0 or not result.stdout.strip():
        return None
    count = 0
    for line in result.stdout.splitlines()[1:]:
        fields = line.split()
        if len(fields) > 3 and fields[3] == "01":
            count += 1
    return count


def all_server_connections():
    time.sleep(2)
    return {server["name"]: server_connections(server) for server in configured_servers()}


def matrix():
    log("running functional matrix")
    started = time.monotonic()
    run([str(BINARY), "matrix", "--config", str(WORK / "config.json"), "--out", str(WORK / "matrix.json")], timeout=1800)
    report = json.loads((WORK / "matrix.json").read_text())
    report["server_established_connections_after"] = all_server_connections()
    report["wall_seconds"] = time.monotonic() - started
    (WORK / "matrix.json").write_text(json.dumps(report, indent=2))
    log(f"matrix done in {report['wall_seconds']:.1f}s")


PERF_CASES = [
    # (server, path, route, repetitions)
    ("pure-ftpd-raised", "/n100k", "hand", 3),
    ("pure-ftpd-raised", "/n100k", "supp-stream", 3),
    ("pure-ftpd-raised", "/n100k", "supp-collect", 3),
    ("pure-ftpd-raised", "/n1m", "hand", 2),
    ("pure-ftpd-raised", "/n1m", "supp-stream", 2),
    ("pure-ftpd-raised", "/n1m", "supp-collect", 2),
    ("proftpd", "/n100k", "hand", 3),
    ("proftpd", "/n100k", "supp-stream", 3),
    ("proftpd", "/n100k", "supp-collect", 3),
    ("proftpd", "/n1m", "hand", 2),
    ("proftpd", "/n1m", "supp-stream", 2),
    ("proftpd", "/n1m", "supp-collect", 2),
    ("vsftpd", "/n100k", "hand-list", 3),
    ("vsftpd", "/n1m", "hand-list", 2),
]


def perf():
    log("running performance passes (one process per pass)")
    rows = []
    for server, path, route, repetitions in PERF_CASES:
        for repetition in range(repetitions):
            result = run(
                ["/usr/bin/time", "-l", str(BINARY), "perf", "--config", str(WORK / "config.json"),
                 "--server", server, "--path", path, "--route", route],
                check=False,
                capture=True,
                timeout=900,
            )
            row = {"server": server, "path": path, "route": route, "repetition": repetition,
                   "exit": result.returncode}
            try:
                row.update(json.loads(result.stdout.strip().splitlines()[-1]))
            except (IndexError, json.JSONDecodeError):
                row["stdout_tail"] = result.stdout[-500:]
                row["stderr_tail"] = result.stderr[-1000:]
            match = re.search(r"(\d+)\s+maximum resident set size", result.stderr)
            row["max_rss_bytes"] = int(match.group(1)) if match else None
            rows.append(row)
            log(f"perf {server} {path} {route} #{repetition}: "
                f"{row.get('elapsed_ms', 0):.0f} ms, peak heap {row.get('peak_heap_delta_bytes')}, "
                f"rss {row['max_rss_bytes']}")
    report = {"rows": rows, "server_established_connections_after": all_server_connections()}
    (WORK / "perf.json").write_text(json.dumps(report, indent=2))


def build_driver_harness():
    """Builds prisena-core's unit-test binary (release, locked) and returns
    its path; the formal Driver's ignored harness tests live in it."""
    global DRIVER_BINARY
    log(f"building the formal Driver harness (prisena-core lib tests, {HARNESS_PROFILE}, locked)")
    result = run(
        ["cargo", "test", *profile_args(), "--locked", "-p", "prisena-core", "--lib", "--no-run",
         "--message-format=json"],
        capture=True,
        timeout=5400,
        cwd=REPOSITORY,
    )
    for line in result.stdout.splitlines():
        if not line.startswith("{"):
            continue
        message = json.loads(line)
        if (message.get("reason") == "compiler-artifact"
                and message.get("target", {}).get("name") == "prisena_core"
                and message.get("profile", {}).get("test")
                and message.get("executable")):
            DRIVER_BINARY = pathlib.Path(message["executable"])
            return str(DRIVER_BINARY)
    raise SystemExit("prisena-core test executable not found")


def relay_ports(config):
    control, low, high = [], None, None
    for server in config["servers"]:
        for key in ("explicit", "implicit"):
            if server.get(key):
                control.append(str(server[key]))
        for key in ("passive", "implicit_passive"):
            if server.get(key):
                low = server[key][0] if low is None else min(low, server[key][0])
                high = server[key][1] if high is None else max(high, server[key][1])
    return control, low, high


def start_relay(config):
    control, low, high = relay_ports(config)
    process = subprocess.Popen(
        [str(BINARY), "relay", "--control-ports", ",".join(control),
         "--data-ports", f"{low}-{high}", "--hold-ms", "300"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
    )
    ready = process.stdout.readline().strip()
    if ready != "ready":
        process.kill()
        raise SystemExit(f"relay did not start: {ready} {process.stderr.read()[-1000:]}")
    log(f"[::1] truncation relay on {','.join(control)} and {low}-{high}")
    return process


def stop_relay(process):
    try:
        out, err = process.communicate(input="", timeout=30)
    except subprocess.TimeoutExpired:
        process.kill()
        out, err = process.communicate()
    lines = out.strip().splitlines()
    try:
        return json.loads(lines[-1])
    except (IndexError, json.JSONDecodeError):
        return {"stdout_tail": out[-500:], "stderr_tail": err[-500:]}


def harness_env(config_path, out, **extra):
    env = dict(os.environ)
    env.update({"PRISENA_FTP_HARNESS_CONFIG": str(config_path), "PRISENA_FTP_HARNESS_OUT": str(out)})
    env.update(extra)
    env.update({"PRISENA_FTP_HARNESS_OWNER": fixture_label().split("=", 1)[1],
                "PRISENA_FTP_HARNESS_PREFIX": PREFIX, "PRISENA_FTP_HARNESS_VOLUME": VOLUME})
    return env


def storage_case_environment(config, server, mode):
    return dict(
        os.environ,
        CARGO_TARGET_DIR=str(TARGET.resolve()),
        PRISENA_FTPS_TEST_SERVER=server["name"],
        PRISENA_FTPS_TEST_PORT=str(server[mode]),
        PRISENA_FTPS_TEST_MODE=mode,
        PRISENA_FTPS_TEST_MLSD="yes" if server["mlsd"] else "no",
        PRISENA_FTPS_TEST_PASSWORD_FILE=config["password_file"],
    )


def storage_access_matrix():
    log("running the Host Storage Access FTPS matrix")
    config = json.loads((WORK / "config.json").read_text())
    cases = []
    for server in config["servers"]:
        for mode in ("explicit", "implicit"):
            if mode not in server:
                continue
            env = storage_case_environment(config, server, mode)
            result = run(
                ["cargo", "test", "-p", "prisena-storage-access", "--locked", "--features", "ftps",
                 "ftps::tests::stock_ftps_checks_its_certificate_before_borrowing_and_lists_only_mlsd",
                 "--", "--ignored", "--exact", "--nocapture"],
                cwd=REPOSITORY, env=env, capture=True, check=False, timeout=600,
            )
            check = run(
                ["cargo", "test", "-p", "prisena-core", "--locked", "--features", "ftps",
                 "workspace_root::ftps::tests::saved_ftps_path_checks_the_original_binding_and_confirmed_certificate",
                 "--", "--ignored", "--exact", "--nocapture"],
                cwd=REPOSITORY, env=env, capture=True, check=False, timeout=600,
            )
            browse = run(
                ["cargo", "test", "-p", "prisena-core", "--locked", "--features", "ftps",
                 "workspace_root::ftps::tests::explorer::saved_mount_browses_after_original_certificate_confirmation",
                 "--", "--ignored", "--exact", "--nocapture"],
                cwd=REPOSITORY, env=env, capture=True, check=False, timeout=600,
            )
            storage_ok = result.returncode == 0 and "test result: ok. 1 passed;" in result.stdout
            core_ok = check.returncode == 0 and "test result: ok. 1 passed;" in check.stdout
            browse_ok = browse.returncode == 0 and "test result: ok. 1 passed;" in browse.stdout
            passed = storage_ok and core_ok and browse_ok
            cases.append({"server": server["name"], "mode": mode, "port": server[mode],
                          "storage_passed": storage_ok, "path_check_passed": core_ok,
                          "explorer_passed": browse_ok, "passed": passed})
            log(f"  {server['name']} {mode}: {'passed' if passed else 'failed'}")
            if not storage_ok:
                print(result.stdout[-2000:], result.stderr[-2000:], file=sys.stderr)
            if not core_ok:
                print(check.stdout[-2000:], check.stderr[-2000:], file=sys.stderr)
            if not browse_ok:
                print(browse.stdout[-2000:], browse.stderr[-2000:], file=sys.stderr)
    captures = []
    for server in config["capture_servers"]:
        for mode in ("explicit", "implicit"):
            if mode not in server:
                continue
            env = storage_case_environment(config, server, mode)
            result = run(
                ["cargo", "test", "-p", "prisena-storage-access", "--locked", "--features", "ftps",
                 "ftps::tests::capture::stock_fixed_parquet_uses_the_authenticated_data_channel",
                 "--", "--ignored", "--exact", "--nocapture"],
                cwd=REPOSITORY, env=env, capture=True, check=False, timeout=600,
            )
            passed = result.returncode == 0 and "test result: ok. 1 passed;" in result.stdout
            captures.append({"server": server["name"], "mode": mode, "passed": passed})
            log(f"  {server['name']} {mode} copy: {'passed' if passed else 'failed'}")
            if not passed:
                print(result.stdout[-2000:], result.stderr[-2000:], file=sys.stderr)
    source = REPOSITORY / "crates" / "prisena-storage-access"
    core = REPOSITORY / "crates" / "prisena-core"
    paths = sorted((source / "src").rglob("*.rs")) + sorted((core / "src").rglob("*.rs"))
    paths += [source / "Cargo.toml", core / "Cargo.toml", REPOSITORY / "Cargo.lock"]
    return {
        "cases": cases,
        "captures": captures,
        "parquet_sha256": hashlib.sha256((REPOSITORY / "test-data/prisena-demo.parquet").read_bytes()).hexdigest(),
        "commit": run(["git", "rev-parse", "HEAD"], cwd=REPOSITORY, capture=True).stdout.strip(),
        "source_sha256": {
            str(path.relative_to(REPOSITORY)): hashlib.sha256(path.read_bytes()).hexdigest()
            for path in paths
        },
    }


def driver_matrix(executable):
    log("running the formal Driver matrix")
    started = time.monotonic()
    config = json.loads((WORK / "config.json").read_text())
    config["relay_host"] = "::1"
    config_path = WORK / "driver-config.json"
    config_path.write_text(json.dumps(config, indent=2))
    out = WORK / "driver-matrix.json"
    relay = start_relay(config)
    try:
        result = run(
            [executable, "--ignored", "--exact", DRIVER_TESTS + "container_matrix", "--nocapture",
             "--test-threads=1"],
            check=False, capture=True, timeout=3600, env=harness_env(config_path, out),
        )
    finally:
        relay_report = stop_relay(relay)
    report = json.loads(out.read_text()) if out.exists() else {
        "error": "no report", "stdout_tail": result.stdout[-2000:], "stderr_tail": result.stderr[-4000:]}
    report["test_exit"] = result.returncode
    report["relay"] = relay_report
    report["server_established_connections_after"] = all_server_connections()
    report["harness_wall_seconds"] = time.monotonic() - started
    out.write_text(json.dumps(report, indent=2))
    log(f"formal Driver matrix done in {report['harness_wall_seconds']:.1f}s (exit {result.returncode})")


def driver_capture(executable):
    """WP12c only; no relay or performance passes, no native claim."""
    log("running the formal FTPS capture matrix (WP12c)")
    config = WORK / "config.json"
    out = WORK / "driver-capture.json"
    out.unlink(missing_ok=True)
    result = None
    failure = None
    try:
        result = run(
            [executable, "--ignored", "--exact",
             DRIVER_TESTS + "capture_cases::container_capture_matrix", "--nocapture", "--test-threads=1"],
            check=False, capture=True, timeout=1200, env=harness_env(config, out),
        )
    except subprocess.TimeoutExpired:
        failure = "captureTimeout"
    except OSError:
        failure = "captureLaunchFailed"
    try:
        report = json.loads(out.read_text())
    except (OSError, ValueError):
        report = {"error": failure or "no valid capture report"}
    if failure:
        report["error"] = failure
    report["test_exit"] = result.returncode if result is not None else None
    matrix_passed = result is not None and result.returncode == 0 and report.get("pass") is True and not report.get("error")
    report["environment"] = environment()
    connections = all_server_connections()
    report["server_established_connections_after"] = connections
    report["connections_released"] = bool(connections) and all(count == 0 for count in connections.values())
    report["pass"] = matrix_passed and report["connections_released"]
    out.write_text(json.dumps(report, indent=2))
    log(f"capture matrix recorded (pass={report['pass']}); continuing remaining passes")
    return report["pass"]


def driver_layout(executable):
    """WP14 finite listing/counter assertions; raw server logs never exported."""
    out = WORK / "driver-layout.json"
    out.unlink(missing_ok=True)
    try:
        result = run([executable, "--ignored", "--exact", DRIVER_TESTS + "container_layout",
                      "--nocapture", "--test-threads=1"], check=False, capture=True,
                     timeout=1200, env=harness_env(WORK / "config.json", out))
        report = json.loads(out.read_text())
        passed = result.returncode == 0 and report.get("pass") is True
    except (OSError, ValueError, subprocess.TimeoutExpired):
        report, passed = {"error": "layout run or report unavailable"}, False
    connections = all_server_connections()
    report["server_established_connections_after"] = connections
    report["pass"] = passed and bool(connections) and all(value == 0 for value in connections.values())
    out.write_text(json.dumps(report, indent=2))
    return report["pass"]


DRIVER_PERF_CASES = [
    # (server, path, repetitions)
    ("pure-ftpd-raised", "/n100k", 3),
    ("pure-ftpd-raised", "/n1m", 2),
    ("proftpd", "/n100k", 3),
    ("proftpd", "/n1m", 2),
]


def driver_perf(executable):
    log("running formal Driver performance passes (one process per pass)")
    rows = []
    for server, path, repetitions in DRIVER_PERF_CASES:
        for repetition in range(repetitions):
            out = WORK / f"driver-perf-{server}-{path.strip('/')}-{repetition}.json"
            env = harness_env(WORK / "config.json", out, PRISENA_FTP_HARNESS_SERVER=server,
                              PRISENA_FTP_HARNESS_PATH=path)
            result = run(
                ["/usr/bin/time", "-l", executable, "--ignored", "--exact",
                 DRIVER_TESTS + "container_perf_pass", "--nocapture", "--test-threads=1"],
                check=False, capture=True, timeout=900, env=env,
            )
            row = json.loads(out.read_text()) if out.exists() else {
                "stdout_tail": result.stdout[-500:], "stderr_tail": result.stderr[-2000:]}
            row["repetition"] = repetition
            row["exit"] = result.returncode
            match = re.search(r"(\d+)\s+maximum resident set size", result.stderr)
            row["max_rss_bytes"] = int(match.group(1)) if match else None
            rows.append(row)
            log(f"driver perf {server} {path} #{repetition}: {row.get('elapsed_ms', 0):.0f} ms, "
                f"{row.get('entries')} entries, rss {row['max_rss_bytes']}")
    report = {"rows": rows, "server_established_connections_after": all_server_connections()}
    (WORK / "driver-perf.json").write_text(json.dumps(report, indent=2))


NETEM_IMAGE = f"prisena-sftp-spike:openssh-10.3p1{FIXTURE_SUFFIX}"


def slice_netem(server, delay_ms):
    """Use only the owned fixture's network namespace, never the host's.

    The already-qualified SFTP image supplies tc; --pull=never prevents an
    implicit image change. A successful command and its read-back are required.
    Down's prefix verification also detects a sidecar whose exit is unknown.
    """
    if server not in SERVERS or delay_ms not in (0, 25, 50, 100):
        raise ValueError("unsupported owned netem target/delay")
    base = ["docker", "run", "--rm", "--pull=never", "--label", fixture_label(), "--name",
            f"{PREFIX}-wp13-netem-{server['name']}", "--network", f"container:{container(server)}",
            "--memory", "32m", "--cpus", "0.25", "--pids-limit", "16",
            "--security-opt", "no-new-privileges", "--cap-drop", "ALL", "--cap-add", "NET_ADMIN",
            "--entrypoint", "tc", NETEM_IMAGE]
    if delay_ms:
        run(base + ["qdisc", "replace", "dev", "eth0", "root", "netem", "delay", f"{delay_ms}ms"],
            capture=True, timeout=30)
    else:
        # Absence is decided by the subsequent successful read, not this
        # potentially expected 'no qdisc to delete' status.
        run(base + ["qdisc", "del", "dev", "eth0", "root"], check=False, capture=True, timeout=30)
    qdisc = run(base + ["qdisc", "show", "dev", "eth0"], capture=True, timeout=30).stdout.strip()
    if (delay_ms == 0 and "netem" in qdisc) or (delay_ms and
            not re.search(rf"netem.*\bdelay {delay_ms}(?:\.0)?ms\b", qdisc)):
        raise RuntimeError("netem read-back differs from requested fixture delay")
    return qdisc


def driver_slice(executable):
    """WP13-M finite production limits, separate from widened perf passes."""
    image_id = run(["docker", "image", "inspect", NETEM_IMAGE, "--format", "{{.Id}}"],
                   capture=True, timeout=30).stdout.strip()
    rows, passed = [], True
    for server in SERVERS:
        if server["name"] not in ("pure-ftpd-raised", "proftpd"):
            continue
        for delay in (25, 50, 100):
            out = WORK / f"driver-slice-{server['name']}-{delay}ms.json"
            out.unlink(missing_ok=True)
            row = {"server": server["name"], "server_egress_delay_ms": delay,
                   "scope": "Driver production Slice/protocol/cleanup bounds; no application scheduler/class rate"}
            try:
                row["netem_qdisc"] = slice_netem(server, delay)
                env = harness_env(WORK / "config.json", out, PRISENA_FTP_HARNESS_SERVER=server["name"],
                                  PRISENA_FTP_HARNESS_PATH="/n1m", PRISENA_FTP_HARNESS_PERF_MODE="production-slice")
                result = run(["/usr/bin/time", "-l", executable, "--ignored", "--exact",
                              DRIVER_TESTS + "container_perf_pass", "--nocapture", "--test-threads=1"],
                             check=False, capture=True, timeout=180, env=env)
                row["result"] = json.loads(out.read_text()) if out.exists() else {"unavailable": True}
                row["exit"] = result.returncode
                rss = re.search(r"(\d+)\s+maximum resident set size", result.stderr)
                row["max_rss_bytes"] = int(rss.group(1)) if rss else None
                before, after = row["result"].get("client_sockets_before"), row["result"].get("client_sockets_after")
                row["pass"] = result.returncode == 0 and before is not None and before == after
            except (OSError, ValueError, RuntimeError, subprocess.TimeoutExpired, SystemExit) as error:
                row["run_failure"] = {"kind": type(error).__name__}
                row["pass"] = False
            finally:
                try:
                    row["netem_cleared_qdisc"] = slice_netem(server, 0)
                except (OSError, RuntimeError, subprocess.TimeoutExpired, SystemExit) as error:
                    row["netem_cleanup_failure"] = {"kind": type(error).__name__}
                    row["pass"] = False
            passed = passed and row["pass"]
            rows.append(row)
    connections = all_server_connections()
    passed = passed and bool(connections) and all(value == 0 for value in connections.values())
    report = {"pass": passed, "netem_image": NETEM_IMAGE, "netem_image_id": image_id, "rows": rows,
              "server_established_connections_after": connections}
    (WORK / "driver-slice.json").write_text(json.dumps(report, indent=2))
    return passed


def environment():
    def output(args):
        result = run(args, check=False, capture=True)
        return (result.stdout or result.stderr).strip()

    images = {}
    for name, image in IMAGES.items():
        images[name] = output(["docker", "image", "inspect", "--format", "{{.Id}}", image])
    versions = {}
    bindings = {}
    owner = fixture_label().split("=", 1)[1]
    inspect_format = ('{"id":{{json .Id}},"image":{{json .Image}},'
                      '"ports":{{json .NetworkSettings.Ports}},'
                      '"owner":{{json (index .Config.Labels "' + OWNER_LABEL + '")}}}')
    for server in configured_servers():
        inspected = run(["docker", "inspect", "--format", inspect_format, container(server)], capture=True)
        instance = json.loads(inspected.stdout)
        if instance.pop("owner") != owner or instance["image"] != images[server["image"]]:
            raise SystemExit("fixture container identity changed")
        published = [binding for port in instance["ports"].values() for binding in (port or [])]
        if (any(binding["HostIp"] != "127.0.0.1" for binding in published)
                or sorted(int(binding["HostPort"]) for binding in published) != sorted(host_ports(server))):
            raise SystemExit("fixture published an unexpected port")
        bindings[server["name"]] = instance
        versions[server["name"]] = output(
            ["docker", "exec", container(server), "sh", "-c", server["version_cmd"]]
        )
    return {
        "recorded_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "macos": platform.mac_ver()[0],
        "machine": platform.machine(),
        "cpu": output(["sysctl", "-n", "machdep.cpu.brand_string"]),
        "docker_server": output(["docker", "version", "--format", "{{.Server.Version}} {{.Server.Os}}/{{.Server.Arch}}"]),
        "rustc": output(["rustc", "--version"]),
        "base_image": BASE_IMAGE,
        "images": images,
        "containers": bindings,
        "server_versions": versions,
        "libssl_in_images": output(
            ["docker", "exec", container(SERVERS[0]), "sh", "-c", "apk list -I libssl3 2>/dev/null"]
        ),
        "source_sha256": source_hashes(),
        "profile": HARNESS_PROFILE,
        "source_commit": output(["git", "-C", str(REPOSITORY), "rev-parse", "HEAD"]) if DRIVER_BINARY else None,
        "driver_binary_sha256": hashlib.sha256(DRIVER_BINARY.read_bytes()).hexdigest() if DRIVER_BINARY else None,
        "certgen_binary_sha256": hashlib.sha256(BINARY.read_bytes()).hexdigest(),
    }


def source_hashes():
    """Binds the recorded result to the exact spike and Driver sources that
    produced it."""
    paths = [SPIKE / "Cargo.toml", SPIKE / "Cargo.lock", SPIKE / "run.sh", SPIKE / "check.sh"]
    paths += sorted((SPIKE / "src").rglob("*.rs"))
    paths += sorted(path for path in HARNESS.rglob("*") if path.is_file() and "__pycache__" not in path.parts)
    if DRIVER_BINARY:
        paths += [REPOSITORY / "Cargo.lock", REPOSITORY / "crates" / "prisena-core" / "Cargo.toml"]
        paths += sorted((REPOSITORY / "crates/prisena-core/src/workspace_browser").rglob("*.rs"))
        paths += [REPOSITORY / p for p in ("crates/prisena-core/src/workspace_root.rs",
            "crates/prisena-format-plugin-host/src/recognition.rs", "src-tauri/src/format_plugin_runtime.rs")]
        paths += sorted((REPOSITORY / "crates" / "prisena-core" / "src" / "captured_copy").glob("*.rs"))
    base = REPOSITORY if DRIVER_BINARY else SPIKE
    return {
        str(path.relative_to(base)): hashlib.sha256(path.read_bytes()).hexdigest()
        for path in paths
    }


def down(remove_images=False):
    """Best-effort remote cleanup, unconditional local-secret cleanup, closed result.

    A successful empty Docker listing means known absence; failed/unknown
    probes and any failed deletion remain failures even if another probe is empty.
    """
    owner = f"label={fixture_label()}"
    containers = ["docker", "ps", "-aq", "--no-trunc", "--filter", owner]
    owned_volumes = ["docker", "volume", "ls", "-q", "--filter", owner]
    errors = []
    leftover = volumes = None

    def attempt(phase, args):
        try:
            result = run(args, check=False, capture=True, timeout=30)
        except (OSError, subprocess.TimeoutExpired) as error:
            errors.append({"phase": phase, "failure": type(error).__name__})
            return None
        if result.returncode != 0:
            errors.append({"phase": phase, "exit": result.returncode})
            return None
        return result

    try:
        result = attempt("find-containers", containers)
        if result is not None:
            for identity in result.stdout.split():
                if re.fullmatch(r"[0-9a-f]{64}", identity):
                    attempt("remove-container", ["docker", "rm", "-f", identity])
                else:
                    errors.append({"phase": "find-containers", "failure": "invalidIdentity"})
        result = attempt("find-volumes", owned_volumes)
        if result is not None and VOLUME in result.stdout.split():
            attempt("remove-volume", ["docker", "volume", "rm", VOLUME])
        if remove_images:
            result = attempt("find-images", ["docker", "image", "ls", "--filter", owner,
                                            "--format", "{{.Repository}}:{{.Tag}}"])
            if result is not None:
                for image in sorted(set(result.stdout.split()) & set(IMAGES.values())):
                    attempt("remove-image", ["docker", "image", "rm", image])
        result = attempt("verify-containers", containers)
        if result is not None:
            leftover = result.stdout.strip().splitlines()
        result = attempt("verify-volumes", owned_volumes)
        if result is not None:
            volumes = result.stdout.strip().splitlines()
    finally:
        # No daemon error, timeout, failed probe or malformed config skips this.
        for path in (WORK / "secrets", WORK / "tls"):
            try:
                if path.is_symlink() or path.is_file():
                    path.unlink()
                elif path.exists():
                    shutil.rmtree(path)
                if os.path.lexists(path):
                    errors.append({"phase": "remove-local:" + path.name, "failure": "stillExists"})
            except OSError as error:
                errors.append({"phase": "remove-local:" + path.name, "failure": type(error).__name__})
    if not errors and leftover == [] and volumes == []:
        try:
            (WORK / "owner").unlink()
        except OSError as error:
            errors.append({"phase": "release-owner", "failure": type(error).__name__})
    released = not errors and leftover == [] and volumes == []
    report = {"released": released, "leftover_containers": leftover, "leftover_volumes": volumes,
              "errors": errors}
    log("cleanup complete" if released else "cleanup failed or remains unverified")
    return report


def save_results(combined, record, names=("matrix", "perf", "driver-matrix", "driver-capture", "driver-perf")):
    for name in names:
        path = WORK / f"{name}.json"
        if path.exists():
            combined[name.replace("-", "_")] = json.loads(path.read_text())
    WORK.mkdir(parents=True, exist_ok=True)
    (WORK / "results.json").write_text(json.dumps(combined, indent=2))
    if record:
        pathlib.Path(record).write_text(json.dumps(combined, indent=2) + "\n")
    log(f"results: {WORK / 'results.json'}")


def main():
    global HARNESS_PROFILE, BINARY
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["up", "matrix", "perf", "driver", "capture", "layout", "layout-all", "slice-all", "down", "all"])
    parser.add_argument("--remove-images", action="store_true")
    parser.add_argument("--debug-harness", action="store_true",
                        help="layout-all protocol correctness only; Core and certgen share debug profile")
    parser.add_argument("--with-nosize", action="store_true",
                        help="opt-in capture-only no-SIZE server (up/all; down for failed setup)")
    parser.add_argument("--driver", choices=["formal", "prototype", "both", "storage-access"], default="formal",
                        help="routes `all` runs (default: the formal prisena-core Driver)")
    parser.add_argument("--record", help="copy the combined result JSON to this path")
    args = parser.parse_args()
    if args.debug_harness and args.command != "layout-all":
        parser.error("--debug-harness is only for layout-all protocol checks")
    HARNESS_PROFILE = "debug" if args.debug_harness else "release"
    BINARY = TARGET / HARNESS_PROFILE / "ftp-spike"
    if args.with_nosize and args.command not in ("up", "all", "down"):
        parser.error("start with up --with-nosize, then run capture or driver")
    lock_path = WORK.with_name(f".{WORK.name}.lock")
    descriptor = os.open(lock_path, os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW | os.O_CLOEXEC, 0o600)
    with os.fdopen(descriptor, "r+b") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise SystemExit("fixture run is busy") from None
        execute(args)


def execute(args):
    if args.command in ("up", "all", "layout-all", "slice-all"):
        reserve_fixture()
    elif args.command != "down":
        fixture_label()
    passed = True
    if args.command == "up":
        try:
            up(args.with_nosize, with_parquet_copy=args.driver == "storage-access")
        except BaseException:
            down(args.remove_images)
            raise
    elif args.command == "matrix":
        matrix()
    elif args.command == "perf":
        perf()
    elif args.command == "driver":
        executable = build_driver_harness()
        driver_matrix(executable)
        passed = driver_capture(executable)
        driver_perf(executable)
        save_results({"routes": "formal", "environment": environment()}, args.record,
                     names=("driver-matrix", "driver-capture", "driver-perf"))
    elif args.command == "capture":
        passed = driver_capture(build_driver_harness())
        save_results({"routes": "capture"}, args.record, names=("driver-capture",))
    elif args.command == "layout":
        passed = driver_layout(build_driver_harness())
        save_results({"routes": "layout"}, args.record, names=("driver-layout",))
    elif args.command == "layout-all":
        combined = {"routes": "layout"}
        primary = None
        try:
            executable = build_driver_harness()
            up(layout_trace=True)
            combined["environment"] = environment()
            passed = driver_layout(executable)
        except (Exception, SystemExit) as error:
            primary = error
            combined["run_failure"] = {"kind": type(error).__name__}
            passed = False
        finally:
            combined["cleanup"] = down(args.remove_images)
            passed = passed and combined["cleanup"]["released"]
            save_results(combined, args.record, names=("driver-layout",))
        if primary is not None:
            raise primary
    elif args.command == "slice-all":
        combined = {"routes": "production-slice", "profile": "release"}
        primary = None
        try:
            executable = build_driver_harness()
            up()
            combined["environment"] = environment()
            passed = driver_slice(executable)
        except (Exception, SystemExit) as error:
            primary = error
            combined["run_failure"] = {"kind": type(error).__name__}
            passed = False
        finally:
            combined["cleanup"] = down(args.remove_images)
            passed = passed and combined["cleanup"]["released"]
            save_results(combined, args.record, names=("driver-slice",))
        if primary is not None:
            raise primary
    elif args.command == "down":
        passed = down(args.remove_images)["released"]
    else:
        combined = {"routes": args.driver}
        primary = None
        try:
            executable = build_driver_harness() if args.driver in ("formal", "both") else None
            up(args.with_nosize, with_parquet_copy=args.driver == "storage-access")
            combined["environment"] = environment()
            combined["environment"]["driver_test_binary"] = executable
            if args.driver in ("prototype", "both"):
                matrix()
                perf()
            if args.driver == "storage-access":
                report = storage_access_matrix()
                combined["storage_access"] = report
                cases = report["cases"] + report["captures"]
                passed = bool(report["cases"] and report["captures"]) and all(case["passed"] for case in cases)
            if executable:
                driver_matrix(executable)
                passed = driver_capture(executable)
                driver_perf(executable)
        except (Exception, SystemExit) as error:
            primary = error
            combined["run_failure"] = {"kind": type(error).__name__}
            passed = False
        finally:
            combined["cleanup"] = down(args.remove_images)
            passed = passed and combined["cleanup"]["released"]
            save_results(combined, args.record)
        if primary is not None:
            raise primary
    if not passed:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
