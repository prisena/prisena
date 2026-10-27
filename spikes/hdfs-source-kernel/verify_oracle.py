#!/usr/bin/env python3
"""Offline independent protobuf encoding of the public synthetic wire fixtures."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent
PROTOC_VERSION = "libprotoc 33.4"
PROTOC_SHA256 = "8a27f143e26dc16fe2143451b38bf6c220fa058d0043392a0c547e0c56abdc59"
FIXTURE_SHA256 = {
    "empty-file": "4995d4bc89de4b483b83666d05f6fcf1122e4883623e4820d8a043974b5c6410",
    "one-block": "a8cae231e8eafa9571cf52ab124a7df0c29802f01c6566391fc3a825c7c3be56",
    "semantic-empty": "69ca0e0bdbcb59a17bec0e4e0f2182b230df071b79a4adee4bfc0447a5573021",
    "semantic-two-block": "b13e03baecf11eb5f4e3ee83316e09ec14f442e5eda59e54bd36a822215e9020",
}


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def delimited(data):
    size = len(data)
    out = bytearray()
    while size >= 128:
        out.append((size & 127) | 128)
        size >>= 7
    out.append(size)
    out.extend(data)
    return bytes(out)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--schema-dir", type=Path, required=True)
    parser.add_argument("--protoc", type=Path, required=True)
    parser.add_argument(
        "--semantic-source-dir", type=Path, action="append", default=[],
        help="Optional flat cache of exact consulted Java files; repeat for multiple caches.",
    )
    args = parser.parse_args()
    protoc_hash = sha256(args.protoc.read_bytes())
    if protoc_hash != PROTOC_SHA256:
        raise SystemExit("protoc identity mismatch")
    version = subprocess.run([str(args.protoc), "--version"], check=True,
                             stdout=subprocess.PIPE, text=True).stdout.strip()
    if version != PROTOC_VERSION:
        raise SystemExit("protoc version mismatch")
    semantic_sources = []
    if args.semantic_source_dir:
        semantic_inventory = json.loads((ROOT / "semantic-source-inventory.json").read_text())
        for entry in semantic_inventory["files"]:
            name = Path(entry["path"]).name
            candidates = [directory / name for directory in args.semantic_source_dir
                          if (directory / name).is_file()]
            if not candidates:
                raise SystemExit("missing semantic source: " + name)
            for candidate in candidates:
                data = candidate.read_bytes()
                if len(data) != entry["bytes"] or sha256(data) != entry["sha256"]:
                    raise SystemExit("semantic source identity mismatch: " + name)
            semantic_sources.append({"path": entry["path"], "bytes": entry["bytes"],
                                     "sha256": entry["sha256"]})
    inventory = json.loads((ROOT / "schema-inventory.json").read_text())
    for entry in inventory["hadoop"]["files"]:
        schema = args.schema_dir / Path(entry["path"]).name
        data = schema.read_bytes()
        if len(data) != entry["bytes"] or sha256(data) != entry["sha256"]:
            raise SystemExit("schema identity mismatch: " + schema.name)
    # The wrapper field is verified against the complete, exact official file.
    protocol = (args.schema_dir / "ClientNamenodeProtocol.proto").read_text()
    if "message GetLocatedFileInfoResponseProto {\n  optional HdfsFileStatusProto fs = 1;\n}" not in protocol:
        raise SystemExit("located response declaration mismatch")

    def encode(schema, message, source):
        result = subprocess.run(
            [str(args.protoc), "--proto_path=" + str(args.schema_dir),
             "--encode=" + message, schema], input=source,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True,
        )
        return result.stdout

    header = encode("RpcHeader.proto", "hadoop.common.RpcResponseHeaderProto",
                    (ROOT / "fixtures/rpc-header.textproto").read_bytes())
    if header != bytes.fromhex("08 07 10 00"):
        raise SystemExit("header oracle mismatch")
    results = []
    for name, expected_hash in FIXTURE_SHA256.items():
        status = encode("hdfs.proto", "hadoop.hdfs.HdfsFileStatusProto",
                        (ROOT / ("fixtures/" + name + ".textproto")).read_bytes())
        # fs is field 1, length-delimited. It is the only wrapper field.
        body = b"\x0a" + delimited(status)
        wire = delimited(header) + delimited(body)
        golden = bytes.fromhex((ROOT / ("fixtures/" + name + ".hex")).read_text())
        if sha256(golden) != expected_hash:
            raise SystemExit("worked golden identity mismatch: " + name)
        if wire != golden:
            raise SystemExit("fixture oracle mismatch: " + name)
        results.append({"fixture": name, "status_bytes": len(status),
                        "logical_bytes": len(wire), "logical_sha256": sha256(wire)})
    print(json.dumps({"protoc_version": version,
                      "protoc_sha256": protoc_hash,
                      "semantic_source_inputs_verified": bool(args.semantic_source_dir),
                      "semantic_sources": semantic_sources,
                      "results": results}, indent=2))


if __name__ == "__main__":
    main()
