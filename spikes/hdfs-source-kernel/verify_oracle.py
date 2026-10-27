#!/usr/bin/env python3
"""Offline independent protobuf encoding of the public synthetic wire fixtures."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent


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
    args = parser.parse_args()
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
    for name in ["empty-file", "one-block"]:
        status = encode("hdfs.proto", "hadoop.hdfs.HdfsFileStatusProto",
                        (ROOT / ("fixtures/" + name + ".textproto")).read_bytes())
        # fs is field 1, length-delimited. It is the only wrapper field.
        body = b"\x0a" + delimited(status)
        wire = delimited(header) + delimited(body)
        golden = bytes.fromhex((ROOT / ("fixtures/" + name + ".hex")).read_text())
        if wire != golden:
            raise SystemExit("fixture oracle mismatch: " + name)
        results.append({"fixture": name, "status_bytes": len(status),
                        "logical_bytes": len(wire), "logical_sha256": sha256(wire)})
    version = subprocess.run([str(args.protoc), "--version"], check=True,
                             stdout=subprocess.PIPE, text=True).stdout.strip()
    print(json.dumps({"protoc_version": version,
                      "protoc_sha256": sha256(args.protoc.read_bytes()),
                      "results": results}, indent=2))


if __name__ == "__main__":
    main()
