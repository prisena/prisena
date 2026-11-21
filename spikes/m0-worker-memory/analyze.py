#!/usr/bin/env python3
"""Summarize M0 raw probe measurements; omit round zero as warm-up."""
import argparse
from collections import defaultdict
import json
import math
from pathlib import Path
from statistics import median


MIB = 1 << 20


def read_lines(path):
    return [json.loads(line) for line in path.read_text().splitlines() if line]


def spread(values):
    ordered = sorted(values)
    return {
        "min": ordered[0],
        "median": median(ordered),
        "p95": ordered[math.ceil(0.95 * len(ordered)) - 1],
        "max": ordered[-1],
    }


def percentage(current, reference):
    return 100 * (current / reference - 1)


def summarize_workloads(root):
    metadata = json.loads((root / "inputs.json").read_text())
    numerator, denominator = metadata["timebase"]
    grouped = defaultdict(dict)
    for row in read_lines(root / "runs.jsonl"):
        if row["round"] == 0:
            continue
        for phase in row["phases"]:
            grouped[row["plugin"], phase["phase"], row["round"]][row["mode"]] = phase
    per_phase = defaultdict(list)
    for (plugin, phase, _), runs in sorted(grouped.items()):
        plain, counted = runs["plain"], runs["counted"]
        cpu_plain = plain["cpuUnits"] * numerator / denominator / 1000
        cpu_counted = counted["cpuUnits"] * numerator / denominator / 1000
        growth = counted["end"]["peak"] - counted["start"]["live"]
        per_phase[plugin, phase].append({
            "plainWallUs": plain["wallMicros"],
            "countedWallUs": counted["wallMicros"],
            "plainCpuUs": cpu_plain,
            "countedCpuUs": cpu_counted,
            "wallOverheadPercent": percentage(counted["wallMicros"], plain["wallMicros"]),
            "cpuOverheadPercent": percentage(cpu_counted, cpu_plain),
            "peakRequestedMiB": counted["end"]["peak"] / MIB,
            "maxGrowthMiB": growth / MIB,
            "requestedThisPhaseMiB": (counted["end"]["requested"] - counted["start"]["requested"]) / MIB,
            "allocationCalls": counted["end"]["allocations"] - counted["start"]["allocations"],
            "sampledPeakFootprintMiB": counted["sampledPeakFootprint"] / MIB,
            "sampledPeakResidentMiB": counted["sampledPeakResident"] / MIB,
            "peakFootprintToPeakRequested": counted["sampledPeakFootprint"] / counted["end"]["peak"],
            "peakResidentToPeakRequested": counted["sampledPeakResident"] / counted["end"]["peak"],
            "endFootprintToLiveRequested": counted["end"]["footprint"] / counted["end"]["live"],
            "endResidentToLiveRequested": counted["end"]["resident"] / counted["end"]["live"],
            "sampleCount": counted["sampleCount"],
        })
    return {
        f"{plugin}-{phase}": {
            "rounds": len(rows),
            **{field: spread([row[field] for row in rows]) for field in rows[0]},
        }
        for (plugin, phase), rows in sorted(per_phase.items())
    }


def summarize_watchdog(path):
    groups = defaultdict(list)
    for row in read_lines(path):
        groups[row["intervalMs"]].append(row)
    return {
        period: {
            "trials": len(runs),
            "overshootMiB": spread([row["overshoot"] / MIB for row in runs]),
            "actualDetectionIntervalMs": spread([row["lastIntervalNs"] / 1_000_000 for row in runs]),
            "signalDelayUs": spread([row["signalDelayNs"] / 1000 for row in runs]),
            "additionalCompletedTouchMiB": spread([
                (row["touchedAtReap"] - row["touchedAtDetection"]) / MIB for row in runs
            ]),
            "cappedTrials": sum(row["touchedAtReap"] >= row["touchCap"] for row in runs),
            "postSignalSamples": sum(row["postSignalLifetimeFootprint"] != 0 for row in runs),
        }
        for period, runs in sorted(groups.items())
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--workloads", type=Path)
    parser.add_argument("--watchdog", type=Path, action="append", default=[])
    args = parser.parse_args()
    output = {}
    if args.workloads is not None:
        output["workloads"] = summarize_workloads(args.workloads)
    for path in args.watchdog:
        output[path.stem] = summarize_watchdog(path)
    print(json.dumps(output, indent=2))


if __name__ == "__main__":
    main()
