#!/usr/bin/env python3
"""Reject whole-file Open reads using an actual native host report.

Feed a freshly captured report for green verification, or replay the preserved
v1 medium report for the known red observation. This does not model I/O.
"""
import argparse
import json
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("report", type=Path)
parser.add_argument("--max-fraction", type=float, default=0.05)
args = parser.parse_args()
report = json.loads(args.report.read_text())
opened = report["opened"]
size = opened["overview"]["fileSize"]
reads = opened["reads"]
fraction = reads["bytes"] / size
passed = fraction <= args.max_fraction
print(json.dumps({
    "passed": passed,
    "algorithm": opened.get("algorithm", "v1-random-access-column-chunks"),
    "sourceBytes": size,
    "openDeliveredBytes": reads["bytes"],
    "openReadCalls": reads["calls"],
    "openFraction": fraction,
    "maxFraction": args.max_fraction,
}, indent=2))
raise SystemExit(0 if passed else 1)
