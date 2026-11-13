#!/usr/bin/env python3
"""Write/check independent layout data from the actual compiled Worker getters.

No peer response, observed allocation, budget, payment or qualification is read.
The input omits BUILD_ID: the build hashes both this data and source independently.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys


def operation_source_digest(target, operation, rows):
    """Same allocation-independent canonical fields as the Rust source getter."""
    digest = hashlib.sha256()
    digest.update(b"prisena/native-retained-joint-source-quantities/v1\0")

    def number(value):
        digest.update(value.to_bytes(8, "big"))

    def text(value):
        encoded = value.encode("utf-8")
        number(len(encoded))
        digest.update(encoded)

    text(target["os"])
    text(target["arch"])
    number(target["pointerBytes"])
    digest.update(bytes([operation["kind"]]))
    text(operation["operation"])
    for key in ("maxRequestBytes", "maxResponseBytes", "producerCapacityBytes"):
        number(operation[key])
    assert operation["hostFamily"] != operation["workerFamily"]
    for key in ("hostFamily", "workerFamily"):
        family = operation[key]
        text(family)
        selected = [row for row in rows if row[0][0] == family]
        assert selected, (operation["operation"], family)
        number(len(selected))
        for (_, role), requested, ipc, copies in selected:
            text(role)
            if requested is None:
                digest.update(b"\0")
            else:
                digest.update(b"\1")
                number(requested[0])
                number(requested[1])
            number(ipc)
            number(copies)
    return list(digest.digest())


def selected_reader_data(report, rows):
    child = report.get("readerChildSource")
    required = ("reader.startup.host", "reader.startup.child", "reader.startup.core", "reader.child.control")
    if child is None or any(not any(row[0][0] == family for row in rows) for family in required):
        return None
    mib = 1024 * 1024
    profile = child["layoutProfile"]
    crypto = profile["finalReservation"]["kerberosBytes"] + 2 * mib
    capsule = mib
    assert crypto + capsule < 16 * mib
    assert profile["finalReservation"]["bytes"] + child["partitionControlBytes"] + child["runtimeControlBytes"] + child["serveFutureBytes"] + child["finalWriteFutureBytes"] < 64 * mib
    reading = {
        "operation": 1, "live_bytes": 64 * mib, "kerberos_bytes": crypto,
        "decoded_dn_bytes": 512 * mib, "socket_stream_bytes": 768 * mib,
        "final_control_stream_bytes": 4 * mib, "ipc_live_bytes": 16 * mib,
        "logical_calls_and_segments": 8192, "physical_attempts": 12288,
        "namenode_channels": 1, "datanode_attempts": 2,
        "queued_operations": 2, "owned_tasks": 4,
        "final_control_calls": 1, "final_control_attempts": 3,
    }
    transport = {
        "namenode": {"calls": 56, "attempts": 56, "stream_bytes": 24 * mib},
        "datanode": {"segments": 8135, "attempts": 12229, "decoded_bytes": 512 * mib, "stream_bytes": 740 * mib},
        "final_control": {"calls": 1, "attempts": 3, "stream_bytes": 4 * mib},
    }
    legacy = {
        "payload": {"connections": 56, "calls": 56, "stream_bytes": 24 * mib, "logical_bytes": 56 * 8 * mib},
        "final_control": {"connections": 3, "calls": 3, "stream_bytes": 4 * mib, "logical_bytes": 3 * 8 * mib},
    }
    assert transport["namenode"]["calls"] + transport["datanode"]["segments"] + transport["final_control"]["calls"] == reading["logical_calls_and_segments"]
    assert transport["namenode"]["attempts"] + transport["datanode"]["attempts"] + transport["final_control"]["attempts"] == reading["physical_attempts"]
    assert sum(part["stream_bytes"] for part in transport.values()) == reading["socket_stream_bytes"]
    data = {
        "pluginId": "parquet", "operation": "parquet.open.v1", "reading": reading,
        "transport": transport, "legacy": legacy, "capsuleMaximumBytes": capsule,
        "layoutProfile": profile, "partitionControlBytes": child["partitionControlBytes"],
        "runtimeControlBytes": child["runtimeControlBytes"], "runtimeControlIpcBytes": child["runtimeControlIpcBytes"],
    }
    digest = hashlib.sha256()
    digest.update(b"prisena/native-reader-selected-source/v1\0")

    def number(value): digest.update(value.to_bytes(8, "big"))

    def text(value):
        encoded = value.encode()
        number(len(encoded))
        digest.update(encoded)

    text(report["target"]["os"])
    text(report["target"]["arch"])
    number(report["target"]["pointerBytes"])
    text(data["pluginId"])
    text(data["operation"])
    for value in reading.values(): number(value)
    for part in transport.values():
        for value in part.values(): number(value)
    for part in legacy.values():
        for value in part.values(): number(value)
    number(capsule)
    for name in ("payment", "nnFunding", "locatedReply", "partition"):
        number(profile["layouts"][name]["bytes"])
        number(profile["layouts"][name]["alignment"])
    number(profile["finalReservation"]["bytes"])
    number(profile["finalReservation"]["kerberosBytes"])
    number(data["partitionControlBytes"])
    number(data["runtimeControlBytes"])
    number(data["runtimeControlIpcBytes"])
    for family in required:
        text(family)
        selected = [row for row in rows if row[0][0] == family]
        number(len(selected))
        for (_, role), layout, ipc, copies in selected:
            text(role)
            if layout is None:
                digest.update(b"\0")
            else:
                digest.update(b"\1")
                number(layout[0])
                number(layout[1])
            number(ipc)
            number(copies)
    data["sourceDigest"] = list(digest.digest())
    return data


def reader_rust_literal(source):
    ns = "crate::hdfs_reader_source::"

    def structure(name, fields):
        return name + " { " + ", ".join(key + ": " + str(value) for key, value in fields.items()) + " }"

    reading = dict(source["reading"])
    reading["operation"] = "crate::hdfs_reader::Operation::Open"
    budget = structure("crate::hdfs_reader::Budget", reading)
    transport = structure(ns + "TransportShares", {
        "namenode": structure(ns + "RpcShare", source["transport"]["namenode"]),
        "datanode": structure(ns + "DnShare", source["transport"]["datanode"]),
        "final_control": structure(ns + "RpcShare", source["transport"]["final_control"]),
    })
    legacy = structure(ns + "LegacyNnShares", {name: structure(ns + "LegacyNnShare", part) for name, part in source["legacy"].items()})
    profile = source["layoutProfile"]
    layouts = structure(ns + "ReaderLayouts", {rust: structure(ns + "MeasuredLayout", profile["layouts"][json_name]) for rust, json_name in [("payment", "payment"), ("nn_funding", "nnFunding"), ("located_reply", "locatedReply"), ("partition", "partition")]})
    final = structure(ns + "FinalReservation", {"bytes": profile["finalReservation"]["bytes"], "kerberos_bytes": profile["finalReservation"]["kerberosBytes"]})
    return structure("ReaderSourceRow", {
        "plugin_id": json.dumps(source["pluginId"]), "operation": json.dumps(source["operation"]),
        "reading": budget, "transport": transport, "legacy_namenode": legacy,
        "capsule_maximum_bytes": source["capsuleMaximumBytes"],
        "layout_profile": structure(ns + "ReaderLayoutProfile", {"layouts": layouts, "final_reservation": final}),
        "partition_control_bytes": source["partitionControlBytes"],
        "runtime_control_bytes": source["runtimeControlBytes"], "runtime_control_ipc_bytes": source["runtimeControlIpcBytes"],
        "source_digest": "[" + ", ".join(map(str, source["sourceDigest"])) + "]",
    })


def render(report):
    assert report["schemaVersion"] == "prisena-native-source-layout-input-v1"
    target = report["target"]
    cohort = report.get("sourceFeatureCohort", {"hdfsReaderTestBarriers": False, "query": True, "generate": True, "hdfsFundedCapture": False})
    assert type(cohort["queryTestControls"]) is bool
    policy_schema = report["workerJobPolicySchemaSha256"]
    assert isinstance(policy_schema, str) and len(policy_schema) == 64 and all(character in "0123456789abcdef" for character in policy_schema)
    assert target == {"arch": "aarch64", "os": "macos", "pointerBytes": 8}
    seen = set()
    rows = []
    for row in report["rows"]:
        key = (row["family"], row["role"])
        ipc = row.get("ipcBytes", 0)
        copies = row.get("maxSimultaneous", 1)
        assert type(ipc) is int and ipc >= 0
        assert type(copies) is int and 0 < copies < 2**32
        assert key not in seen and all(isinstance(value, str) and value for value in key)
        seen.add(key)
        if row.get("absent") is True:
            assert set(row) <= {"family", "role", "absent", "ipcBytes", "maxSimultaneous"}
            assert ipc == 0
            requested = None
        else:
            assert set(row) <= {"family", "role", "size", "align", "ipcBytes", "maxSimultaneous"}
            size, align = row["size"], row["align"]
            assert type(size) is int and 0 <= size < 2**63
            assert type(align) is int and align > 0 and align & (align - 1) == 0
            assert ipc <= size
            requested = (size, align)
        rows.append((key, requested, ipc, copies))
    rows.sort()
    identifiers = report["actualIdentifierBounds"]
    assert set(identifiers) == {"job", "result", "session", "sha256"}
    assert all(type(value) is int and 0 < value <= 128 for value in identifiers.values())
    missing = sorted(report["missingSourceFamilies"])
    assert len(set(missing)) == len(missing)
    operations = sorted(report.get("operations", []), key=lambda op: (op["operation"], op["kind"]))
    operation_keys = set()
    for op in operations:
        assert set(op) - {"sourceDigest"} == {"operation", "kind", "maxRequestBytes", "maxResponseBytes", "hostFamily", "workerFamily", "producerCapacityBytes"}
        key = (op["operation"], op["kind"])
        assert key not in operation_keys and op["kind"] in (1, 2)
        operation_keys.add(key)
        assert all(isinstance(op[name], str) and op[name] for name in ("operation", "hostFamily", "workerFamily"))
        assert all(type(op[name]) is int and 0 < op[name] < 2**63 for name in ("maxRequestBytes", "maxResponseBytes"))
        assert type(op["producerCapacityBytes"]) is int and 0 <= op["producerCapacityBytes"] < 2**63
        op["sourceDigest"] = operation_source_digest(target, op, rows)
    process_requirements = sorted(report.get("processSourceRequirements", []), key=lambda item: item["pluginId"])
    process_plugins = set()
    for process in process_requirements:
        assert set(process) == {"pluginId", "digest", "parts", "sharedIpcBytes"}
        assert isinstance(process["pluginId"], str) and process["pluginId"] and process["pluginId"] not in process_plugins
        process_plugins.add(process["pluginId"])
        assert len(process["digest"]) == 32 and all(type(value) is int and 0 <= value <= 255 for value in process["digest"]) and any(process["digest"])
        assert len(process["parts"]) == 3 and all(type(value) is int and value > 0 for value in process["parts"])
        assert sum(process["parts"]) <= 64 * 1024 * 1024
        assert type(process["sharedIpcBytes"]) is int and 0 < process["sharedIpcBytes"] <= process["parts"][2]
    open_requirements = sorted(report.get("openSourceRequirements", []), key=lambda item: item["pluginId"])
    open_plugins = set()
    for source in open_requirements:
        assert set(source) == {"pluginId", "bootstrapLiveBytes", "bootstrapIpcBytes", "controlBytes", "controlIpcBytes", "outputIpcBytes", "digest"}
        assert isinstance(source["pluginId"], str) and source["pluginId"] and source["pluginId"] not in open_plugins
        open_plugins.add(source["pluginId"])
        assert len(source["digest"]) == 32 and all(type(value) is int and 0 <= value <= 255 for value in source["digest"]) and any(source["digest"])
        for field in ("bootstrapLiveBytes", "bootstrapIpcBytes", "controlBytes", "controlIpcBytes", "outputIpcBytes"):
            assert type(source[field]) is int and source[field] > 0
        assert source["bootstrapIpcBytes"] <= source["bootstrapLiveBytes"]
        assert source["bootstrapLiveBytes"] + source["controlBytes"] <= 64 * 1024 * 1024
        assert source["bootstrapIpcBytes"] + source["controlIpcBytes"] + source["outputIpcBytes"] <= 64 * 1024 * 1024
    format_requirements = report.get("parquetFormatRequirements")
    if format_requirements is not None:
        assert set(format_requirements) == {"pluginId", "metadataDigest", "planningBytes", "workingBytes", "quarantineBytes", "controlBytes"}
        assert format_requirements["pluginId"] == "parquet"
        assert len(format_requirements["metadataDigest"]) == 32 and all(type(value) is int and 0 <= value <= 255 for value in format_requirements["metadataDigest"]) and any(format_requirements["metadataDigest"])
        capacities = [format_requirements[field] for field in ("planningBytes", "workingBytes", "quarantineBytes", "controlBytes")]
        assert all(type(value) is int and value > 0 for value in capacities) and sum(capacities) <= 64 * 1024 * 1024
    reader_requirements = selected_reader_data(report, rows)
    source_data = {
        "target": target,
        "sourceFeatureCohort": cohort,
        "workerJobPolicySchemaSha256": policy_schema,
        "rows": rows,
        "actualIdentifierBounds": identifiers,
        "missingSourceFamilies": missing,
        "operations": operations,
        "processSourceRequirements": process_requirements,
        "openSourceRequirements": open_requirements,
        "formatSourceRequirements": format_requirements,
        "readerSourceRequirements": reader_requirements,
    }
    digest = hashlib.sha256(json.dumps(source_data, sort_keys=True, separators=(",", ":")).encode()).digest()
    lines = [
        "// Generated by scripts/native-source-layouts.py; quantities only.",
        'pub const TARGET_OS: &str = "macos";',
        'pub const TARGET_ARCH: &str = "aarch64";',
        "pub const TARGET_POINTER_BYTES: usize = 8;",
        "pub const WORKER_JOB_POLICY_SCHEMA_SHA256: &str = " + json.dumps(policy_schema) + ";",
        "pub const SOURCE_TEST_BARRIERS: bool = " + str(cohort["hdfsReaderTestBarriers"]).lower() + ";",
        "pub const SOURCE_QUERY_TEST_CONTROLS: bool = " + str(cohort["queryTestControls"]).lower() + ";",
        "pub const SOURCE_DATA_SHA256: [u8; 32] = [" + ", ".join(map(str, digest)) + "];",
    ]
    for name, value in sorted(identifiers.items()):
        lines.append(f"pub const ACTUAL_{name.upper()}_BYTES: usize = {value};")
    lines.append("pub const MISSING_SOURCE_FAMILIES: &[&str] = &[")
    lines += ["    " + json.dumps(family) + "," for family in missing]
    lines.append("];")
    lines.append("pub const ROWS: &[SourceLayoutRow] = &[")
    for (family, role), requested, ipc, copies in rows:
        value = "None" if requested is None else f"Some(({requested[0]}, {requested[1]}))"
        lines.append("    SourceLayoutRow { family: " + json.dumps(family) + ", role: " + json.dumps(role) + ", requested: " + value + f", ipc_bytes: {ipc}, max_simultaneous: {copies}" + " },")
    lines.append("];")
    lines.append("pub const OPERATIONS: &[SourceOperationRow] = &[")
    for op in operations:
        kind = "Projection" if op["kind"] == 1 else "FetchResult"
        fields = [
            "operation: " + json.dumps(op["operation"]),
            "kind: crate::retained_current::NativeRetainedOperationKind::" + kind,
            "max_request_bytes: " + str(op["maxRequestBytes"]),
            "max_response_bytes: " + str(op["maxResponseBytes"]),
            "host_family: " + json.dumps(op["hostFamily"]),
            "worker_family: " + json.dumps(op["workerFamily"]),
            "producer_capacity_bytes: " + str(op["producerCapacityBytes"]),
            "source_digest: [" + ", ".join(map(str, op["sourceDigest"])) + "]",
        ]
        lines.append("    SourceOperationRow { " + ", ".join(fields) + " },")
    lines.append("];")
    lines.append("pub const PROCESS_SOURCE_REQUIREMENTS: &[ProcessSourceRow] = &[")
    for process in process_requirements:
        lines.append("    ProcessSourceRow { plugin_id: " + json.dumps(process["pluginId"]) + ", requirements: crate::NativeWorkerProcessSourceRequirements { digest: [" + ", ".join(map(str, process["digest"])) + "], parts: [" + ", ".join(map(str, process["parts"])) + "], shared_ipc_bytes: " + str(process["sharedIpcBytes"]) + " } },")
    lines.append("];")
    lines.append("pub const OPEN_SOURCE_REQUIREMENTS: &[OpenSourceRow] = &[")
    for source in open_requirements:
        fields = [
            "bootstrap: crate::reader_open_requirements::BootstrapRequirements { live_bytes: " + str(source["bootstrapLiveBytes"]) + ", ipc_bytes: " + str(source["bootstrapIpcBytes"]) + " }",
            "control_bytes: " + str(source["controlBytes"]),
            "control_ipc_bytes: " + str(source["controlIpcBytes"]),
            "output_ipc_bytes: " + str(source["outputIpcBytes"]),
            "digest: [" + ", ".join(map(str, source["digest"])) + "]",
        ]
        lines.append("    OpenSourceRow { plugin_id: " + json.dumps(source["pluginId"]) + ", requirements: NativeHdfsOpenSourceRequirements { " + ", ".join(fields) + " } },")
    lines.append("];")
    lines.append("pub const FORMAT_SOURCE_REQUIREMENTS: &[FormatSourceRow] = &[")
    if format_requirements is not None:
        fields = [
            "metadata_digest: [" + ", ".join(map(str, format_requirements["metadataDigest"])) + "]",
            "planning_bytes: " + str(format_requirements["planningBytes"]),
            "working_bytes: " + str(format_requirements["workingBytes"]),
            "quarantine_bytes: " + str(format_requirements["quarantineBytes"]),
            "control_bytes: " + str(format_requirements["controlBytes"]),
        ]
        lines.append("    FormatSourceRow { plugin_id: " + json.dumps(format_requirements["pluginId"]) + ", requirements: NativeHdfsFormatSourceRequirements { " + ", ".join(fields) + " } },")
    lines.append("];")
    lines.append("pub const READER_SOURCE_REQUIREMENTS: &[ReaderSourceRow] = &[")
    if reader_requirements is not None: lines.append("    " + reader_rust_literal(reader_requirements) + ",")
    lines.append("];")
    formatted = subprocess.run(["rustfmt", "--edition", "2024", "--emit", "stdout"], input="\n".join(lines) + "\n", text=True, capture_output=True, check=True)
    return formatted.stdout


def collect_reports(root, features, configuration):
    worker_prefix = ["cargo", "run", "-p", "prisena-default-worker", "--bin", "prisena-default-worker", "--no-default-features", "--features", features, "--locked", "--offline", "--quiet", "--"]
    described = subprocess.run(worker_prefix + ["--describe"], cwd=root, text=True, stdout=subprocess.PIPE, check=True)
    description = json.loads(described.stdout)
    core_command = ["cargo", "run", "-p", "prisena-core", "--example", "export_native_host_source_layouts", "--locked", "--offline", "--quiet"]
    if "hdfs-reader-test-barriers" in features.split(","):
        core_command.extend(["--features", "hdfs-reader-test-barriers"])
    host = subprocess.run(core_command, cwd=root, input=json.dumps(description), text=True, stdout=subprocess.PIPE, check=True)
    host_report = json.loads(host.stdout)
    assert host_report["schemaVersion"] == "prisena-native-host-source-layout-input-v1"
    worker = subprocess.run(worker_prefix + ["--native-source-layouts"], cwd=root, input=json.dumps(host_report), text=True, stdout=subprocess.PIPE, check=True)
    report = json.loads(worker.stdout)
    assert host_report["target"] == report["target"]
    assert report["workerDescription"] == description
    host_operations = {(operation["operation"], operation["kind"]): operation for operation in host_report["declarations"]}
    worker_operations = {(operation["operation"], operation["kind"]): operation for operation in report["operations"]}
    assert host_operations.keys() == worker_operations.keys(), "independently compiled operation cohorts differ"
    for key, operation in worker_operations.items():
        for field in ("operation", "kind", "maxRequestBytes", "maxResponseBytes", "hostFamily"):
            assert operation[field] == host_operations[key][field], (key, field)
    report["rows"].extend(host_report["rows"])
    # App/Wry types do not belong in the engine-free Core graph. Compile its
    # source-only actual App binary independently, before any App/credential/UI startup.
    app_command = ["cargo", "run", "-p", "prisena", "--bin", "prisena", "--locked", "--offline", "--quiet"]
    barriers = "hdfs-reader-test-barriers" in features.split(",")
    if barriers:
        app_command.extend(["--features", "hdfs-reader-test-barriers"])
    app_command.extend(["--", "--native-reader-ui-source-layouts"])
    app_environment = dict(os.environ, PRISENA_BUILD_CONFIG=str(configuration))
    app = subprocess.run(app_command, cwd=root, env=app_environment, input=json.dumps(description), text=True, stdout=subprocess.PIPE, check=True)
    app_report = json.loads(app.stdout)
    assert app_report["schemaVersion"] == "prisena-native-app-ui-source-layout-input-v1"
    assert app_report["target"] == report["target"]
    assert app_report["sourceTestBarriers"] is barriers
    assert app_report["workerDescription"] == description
    app_families = {"reader.ui.metadata", "retained.ui"}
    assert app_report["rows"] and all(row["family"] in app_families for row in app_report["rows"])
    assert {row["family"] for row in app_report["rows"]} == app_families
    report["rows"].extend(app_report["rows"])
    return report


def configured_worker_features(root, configuration):
    # Use exactly the production build-worker.ts selection parser and feature
    # mapping. The source collector must not maintain a second feature list.
    code = """
import { readFileSync } from "node:fs";
import { parseBuildSelection, workerFeatures } from "./scripts/build-selection";
import { loadManifests } from "./scripts/format-plugins";
const manifests = loadManifests(process.cwd());
const selection = parseBuildSelection(JSON.parse(readFileSync(process.env.PRISENA_NATIVE_SOURCE_BUILD_CONFIG, "utf8")), manifests);
console.log(workerFeatures(selection, manifests).join(","));
"""
    environment = dict(os.environ, PRISENA_NATIVE_SOURCE_BUILD_CONFIG=str(configuration))
    selected = subprocess.run(["bun", "-e", code], cwd=root, env=environment,
                              text=True, capture_output=True, check=True).stdout.strip()
    assert selected and all(part and part.replace("-", "").isalnum() for part in selected.split(","))
    return selected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true")
    parser.add_argument("--features", help="explicit diagnostic override of the selected Worker features")
    parser.add_argument("--config", type=Path, default=Path("build-configs/hdfs-development.json"))
    parser.add_argument("--barriers", action="store_true", help="add the explicit matched App/Worker test-barrier cohort")
    parser.add_argument("--report-output", type=Path)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    configuration = args.config if args.config.is_absolute() else root / args.config
    features = args.features or configured_worker_features(root, configuration)
    if args.barriers and "hdfs-reader-test-barriers" not in features.split(","):
        features += ",hdfs-reader-test-barriers"
    report = collect_reports(root, features, configuration)
    if args.report_output:
        args.report_output.write_text(json.dumps(report, indent=2) + "\n")
    generated = render(report)
    name = "native_source_layouts.barriers.generated.rs" if report["sourceFeatureCohort"]["hdfsReaderTestBarriers"] else "native_source_layouts.generated.rs"
    destination = root / "crates/prisena-format-plugin-contract/src" / name
    if args.write:
        destination.write_text(generated)
        print("Wrote independently compiled source layout quantities; no qualification.")
    elif not destination.exists() or destination.read_text() != generated:
        print("Actual source layouts changed; run python3 scripts/native-source-layouts.py --write", file=sys.stderr)
        raise SystemExit(1)
    else:
        print("Actual source layout quantities match; source/profile/native gates remain separate.")


if __name__ == "__main__":
    main()
