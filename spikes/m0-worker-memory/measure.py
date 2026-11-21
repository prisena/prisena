#!/usr/bin/env python3
"""Confined Parquet/Delta M0 jobs through the existing timeline CLI."""
import argparse
import ctypes
import hashlib
import json
from pathlib import Path
import subprocess
import threading


PHASE_LABELS = ("open", "preview", "query")
MARKER_FIELDS = (
    "pid", "tick", "cpu", "footprint", "resident", "lifetime",
    "live", "peak", "requested", "allocations",
)
PARQUET_QUERY = (
    "SELECT COUNT(*) AS pairs, MIN(a.vendor_id) AS first_vendor "
    "FROM data a JOIN data b ON a.vendor_id = b.vendor_id"
)
DELTA_QUERY = (
    "SELECT COUNT(*) AS triples, SUM((a.id + b.id + c.id) % 17) AS total "
    "FROM data a JOIN data b ON a.id % 4 = b.id % 4 "
    "JOIN data c ON b.id % 4 = c.id % 4"
)


class DarwinSampler:
    def __init__(self, path):
        self.lib = ctypes.CDLL(str(path))
        self.lib.m0_sample.argtypes = [ctypes.c_int, ctypes.POINTER(ctypes.c_uint64)]
        self.lib.m0_sample.restype = ctypes.c_int
        self.lib.m0_cpu_timebase.argtypes = [ctypes.POINTER(ctypes.c_uint32)]
        self.lib.m0_cpu_timebase.restype = ctypes.c_int
        ratio = (ctypes.c_uint32 * 2)()
        assert self.lib.m0_cpu_timebase(ratio) == 0
        self.timebase = list(ratio)

    def read(self, pid, output):
        return self.lib.m0_sample(pid, output) == 0


def run(cli, binary, fixture, name, statements, sampler, raw):
    arguments = [
        str(cli), "open", str(fixture), "--plugin", name, "--worker", str(binary),
        "--inherit-stderr", "--json", "--timeline",
        "--rows", name + ".preview", statements["preview"], "0", "100",
        "--sql", statements["sql"],
    ]
    marker_lines = []
    process_samples = []
    active = [None]
    stopped = threading.Event()
    with raw.with_suffix(".stdout.json").open("w") as stdout, raw.with_suffix(".stderr").open("w") as stderr:
        child = subprocess.Popen(arguments, stdout=stdout, stderr=subprocess.PIPE, text=True)
        def read_stderr():
            for line in child.stderr:
                stderr.write(line)
                stderr.flush()
                if line.startswith("PRISENA_M0 "):
                    values = line.split()
                    assert len(values) == len(MARKER_FIELDS) + 3, values
                    marker = dict(zip(MARKER_FIELDS, map(int, values[3:]), strict=True))
                    marker.update(phase=values[1], edge=values[2])
                    marker_lines.append(marker)
                    active[0] = marker["pid"]

        def sample():
            counters = (ctypes.c_uint64 * 5)()
            while not stopped.wait(0.001):
                pid = active[0]
                if pid is not None and sampler.read(pid, counters):
                    process_samples.append(list(counters))

        reader = threading.Thread(target=read_stderr)
        watcher = threading.Thread(target=sample)
        reader.start()
        watcher.start()
        try:
            status = child.wait(timeout=60)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait(timeout=10)
            raise
        finally:
            stopped.set()
            watcher.join(timeout=10)
            reader.join(timeout=10)
            child.stderr.close()
    if status:
        raise RuntimeError(f"{name} {binary.name} returned {status}, see {raw}")
    report = json.loads(raw.with_suffix(".stdout.json").read_text())
    steps = report["steps"]
    assert [step["kind"] for step in steps] == ["open", "rows", "query"], [step["kind"] for step in steps]
    assert len(marker_lines) == 6, marker_lines
    operation_rows = []
    for index, phase in enumerate(PHASE_LABELS):
        start, end = marker_lines[index * 2 : index * 2 + 2]
        assert start["edge"] == "start" and end["edge"] == "end"
        assert start["phase"] == end["phase"] == name + "-" + phase, (start, end)
        assert start["pid"] == end["pid"]
        samples = [row for row in process_samples if start["tick"] <= row[0] <= end["tick"]]
        operation_rows.append({
            "phase": phase,
            "start": start,
            "end": end,
            "sampleCount": len(samples),
            "sampledPeakFootprint": max([start["footprint"], end["footprint"], *(row[2] for row in samples)]),
            "sampledPeakResident": max([start["resident"], end["resident"], *(row[3] for row in samples)]),
            "cpuUnits": end["cpu"] - start["cpu"],
            "wallMicros": steps[index]["wallMicros"],
            "workerTiming": steps[index].get("workerTiming"),
            "resultBytes": steps[index].get("encodedResultBytes"),
            "reportedResult": steps[index]["result"],
        })
    raw.with_suffix(".samples.json").write_text(json.dumps(process_samples) + "\n")
    return operation_rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stage", required=True, type=Path)
    parser.add_argument("--rounds", default=11, type=int)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--counted-worker", type=Path)
    args = parser.parse_args()
    assert 1 <= args.rounds <= 31
    stage = args.stage.resolve()
    output = args.output.resolve()
    output.mkdir()
    sampler = DarwinSampler(stage / "m0-sample.dylib")
    fixtures = [
        ("parquet", Path("test-data/prisena-demo.parquet").resolve(), {
            "preview": '{"scope":{"kind":"file"}}', "sql": PARQUET_QUERY,
        }),
        ("delta", stage / "delta-fixture", {"preview": "{}", "sql": DELTA_QUERY}),
    ]
    copies = [
        ("plain", stage / "binaries/worker-m0-memory-probe"),
        ("counted", args.counted_worker.resolve() if args.counted_worker else stage / "binaries/worker-m0-counted"),
    ]
    manifest = {
        "timebase": sampler.timebase,
        "trackedParquetSha256": hashlib.sha256(fixtures[0][1].read_bytes()).hexdigest(),
        "binaries": {name: hashlib.sha256(path.read_bytes()).hexdigest() for name, path in copies},
        "cli": hashlib.sha256((stage / "binaries/prisena-plugin").read_bytes()).hexdigest(),
    }
    (output / "inputs.json").write_text(json.dumps(manifest, indent=2) + "\n")
    with (output / "runs.jsonl").open("w") as data:
        for round_number in range(args.rounds + 1):
            ordered = copies if round_number % 2 == 0 else list(reversed(copies))
            for name, fixture, statements in fixtures:
                for mode, binary in ordered:
                    raw = output / f"{round_number:02d}-{name}-{mode}"
                    phases = run(stage / "binaries/prisena-plugin", binary, fixture, name, statements, sampler, raw)
                    data.write(json.dumps({"mode": mode, "plugin": name, "round": round_number, "phases": phases}) + "\n")
                    data.flush()
                    print(f"round {round_number:02d} {name} {mode}", flush=True)


if __name__ == "__main__":
    main()
