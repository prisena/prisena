#!/usr/bin/env python3
"""Create deterministic malformed ORC/Avro decoder inputs from one seed.

Outputs are standalone parser fixtures, never Paimon table replacements. The
future family decoder must classify each mutation under its fixed parser-safety
policy before any generated artifact can enter the admission matrix.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path


MAX_SEED_BYTES = 64 * 1024 * 1024


def digest(value: bytes) -> str:
    return hashlib.sha256(value).hexdigest()


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("family", choices=("orc", "avro"))
    parser.add_argument("seed", type=Path)
    parser.add_argument("output", type=Path)
    return parser.parse_args()


def mutations(family: str, seed: bytes) -> dict[str, bytes]:
    if len(seed) < 32:
        raise RuntimeError("physical seed must contain at least 32 bytes")
    common = {
        "truncated-header": seed[:3],
        "truncated-tail": seed[:-1],
        "empty": b"",
        "zero-filled": bytes(len(seed)),
    }
    if family == "orc":
        corrupt_magic = bytearray(seed)
        corrupt_magic[:3] = b"BAD"
        corrupt_postscript_length = bytearray(seed)
        corrupt_postscript_length[-1] = 0xFF
        common.update(
            {
                "corrupt-magic": bytes(corrupt_magic),
                "oversized-postscript-length": bytes(corrupt_postscript_length),
            }
        )
    else:
        corrupt_magic = bytearray(seed)
        corrupt_magic[:4] = b"BAD!"
        corrupt_final_sync = bytearray(seed)
        corrupt_final_sync[-16:] = bytes(16)
        common.update(
            {
                "corrupt-magic": bytes(corrupt_magic),
                "corrupt-final-sync": bytes(corrupt_final_sync),
            }
        )
    return common


def main() -> None:
    args = parse_args()
    seed = args.seed.read_bytes()
    if len(seed) > MAX_SEED_BYTES:
        raise RuntimeError(
            f"seed exceeds the fixed {MAX_SEED_BYTES}-byte generator ceiling"
        )
    args.output.mkdir(parents=True, exist_ok=False)
    records = []
    for name, value in sorted(mutations(args.family, seed).items()):
        target = args.output / f"{name}.{args.family}"
        target.write_bytes(value)
        records.append(
            {
                "name": name,
                "file": target.name,
                "bytes": len(value),
                "sha256": digest(value),
                "expected": "rejectWithoutPanicOrPartialEvidence",
            }
        )
    manifest = {
        "manifestVersion": 1,
        "family": args.family,
        "seed": {
            "file": args.seed.name,
            "bytes": len(seed),
            "sha256": digest(seed),
        },
        "mutations": records,
    }
    (args.output / "manifest.json").write_text(
        json.dumps(manifest, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
    )


if __name__ == "__main__":
    main()
