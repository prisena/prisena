"""PROTOTYPE / THROWAWAY (#655). Turns the Browser Mock's job-37 recording into
the small sample of complete observations the prototype reads.

Names, partitions, labels and the order of every observation come from the
recorded Executed Physical Plan text (DataFusion 55.1.0's own display of all
1,046 observations). Exact values come from the 432 observations today's
structured capture kept; the rest are rebuilt from the display and marked
`e: false`. Variant, MetricType and category are assigned by metric name for
this sample; the real capture records the engine's own.

    python3 -I prototypes/query-profile-reading/tools/convert-job37.py \
        test-data/mock/documents/parquet/query-run.bin \
        prototypes/query-profile-reading/job37-evidence.json
"""
import json
import re
import struct
import sys
from decimal import Decimal

recording, out_path = sys.argv[1:3]
data = open(recording, "rb").read()
(length,) = struct.unpack(">I", data[:4])
header = json.loads(data[4 : 4 + length])
artifact = next(a for a in header["planEvidence"]["artifacts"] if a["phase"]["nativeId"] == "physical.executed")
raw_lines = artifact["raw"]["text"].rstrip("\n").split("\n")
nodes = artifact["projections"][0]["nodes"]


def split_top(text):
    out, depth, cur = [], 0, []
    for ch in text:
        if ch in "([{":
            depth += 1
        elif ch in ")]}":
            depth -= 1
        if ch == "," and depth == 0:
            out.append("".join(cur).strip())
            cur = []
        else:
            cur.append(ch)
    if "".join(cur).strip():
        out.append("".join(cur).strip())
    return out


def metrics_of(line):
    start = line.find("metrics=[")
    if start < 0:
        return "", line
    j = k = start + len("metrics=[")
    depth = 1
    while depth:
        depth += {"[": 1, "]": -1}.get(line[k], 0)
        k += 1
    return line[j : k - 1], (line[:start] + line[k:]).rstrip(", ").replace(", , ", ", ")


TIME_UNITS = {"ns": 1, "µs": 1_000, "ms": 1_000_000, "s": 1_000_000_000}
BYTE_UNITS = {"B": 1, "KB": 1024, "MB": 1024**2, "GB": 1024**3}
NAMED = {
    "output_rows": ("OutputRows", "s", "rows"),
    "elapsed_compute": ("ElapsedCompute", "s", "timing"),
    "output_bytes": ("OutputBytes", "s", "bytes"),
    "output_batches": ("OutputBatches", "d", None),
    "start_timestamp": ("StartTimestamp", "d", "timing"),
    "end_timestamp": ("EndTimestamp", "d", "timing"),
    "spill_count": ("SpillCount", "s", None),
    "spilled_bytes": ("SpilledBytes", "s", "bytes"),
    "spilled_rows": ("SpilledRows", "s", "rows"),
}


def classify(name, display):
    if name in NAMED:
        return NAMED[name]
    if "total →" in display:
        return ("PruningMetrics", "s", None)
    if "(" in display and "/" in display or display.endswith("%"):
        return ("Ratio", "d", None)
    if name.endswith("_time") or name.startswith("time_") or name == "time_calculating_group_ids":
        return ("Time", "d", "timing")
    return ("Count", "d", "bytes" if name.startswith("bytes") else None)


def rebuild(variant, display):
    """Value from the display; exact only when the display is exact."""
    if variant in ("ElapsedCompute", "Time"):
        if display == "NOT RECORDED":
            return {"ns": "0"}, True
        m = re.fullmatch(r"([0-9.]+)(ns|µs|ms|s)", display)
        ns = int((Decimal(m.group(1)) * TIME_UNITS[m.group(2)]).to_integral_value())
        return {"ns": str(ns)}, m.group(2) == "ns"
    if variant in ("StartTimestamp", "EndTimestamp"):
        if display == "NOT RECORDED":
            return {"ts": None}, True
        day, clock, _ = display.split(" ")
        return {"ts": f"{day}T{clock}Z"}, True
    if variant in ("OutputBytes", "SpilledBytes"):
        m = re.fullmatch(r"([0-9.]+) (B|KB|MB|GB)", display)
        value = Decimal(m.group(1)) * BYTE_UNITS[m.group(2)]
        return {"count": str(int(value.to_integral_value()))}, m.group(2) == "B"
    if variant == "PruningMetrics":
        m = re.fullmatch(r"([0-9]+) total → ([0-9]+) matched", display)
        total, matched = int(m.group(1)), int(m.group(2))
        return {"pruned": str(total - matched), "matched": str(matched), "fully": "0"}, False
    if variant == "Ratio":
        m = re.search(r"\(([0-9]+)/([0-9]+)\)", display)
        if m:
            return {"part": m.group(1), "total": m.group(2)}, True
        return {"part": "0", "total": "0"}, False
    m = re.fullmatch(r"([0-9.]+) (K|M|B|T)", display)
    if m:
        scale = {"K": 10**3, "M": 10**6, "B": 10**9, "T": 10**12}[m.group(2)]
        return {"count": str(int((Decimal(m.group(1)) * scale).to_integral_value()))}, False
    return {"count": str(int(display))}, True


def structured_value(variant, value):
    if variant in ("ElapsedCompute", "Time"):
        return {"ns": value}
    if variant in ("StartTimestamp", "EndTimestamp"):
        day, clock, _ = value.split(" ")
        return {"ts": f"{day}T{clock}Z"}
    if variant == "Ratio":
        part, total = value.split("/")
        return {"part": part, "total": total}
    if variant == "PruningMetrics":
        return None
    return {"count": value}


instances, observations = [], []
for index, line in enumerate(raw_lines):
    depth = (len(line) - len(line.lstrip(" "))) // 2
    kind, _, rest = line.strip().partition(": ")
    metrics, detail = metrics_of(rest)
    exact = {}
    for m in nodes[index]["metrics"]:
        key = (m["name"], m.get("partition"), tuple((l["name"], l["value"]) for l in m["labels"]))
        exact[key] = m["value"]
    parts = set()
    for ordinal, item in enumerate(split_top(metrics)):
        m = re.fullmatch(r"([A-Za-z0-9_]+)(?:\{(.*)\})?=(.*)", item, re.S)
        name, label_text, display = m.group(1), m.group(2) or "", m.group(3)
        partition, labels = None, []
        for pair in split_top(label_text):
            key, _, value = pair.partition("=")
            if key == "partition":
                partition = int(value)
            else:
                labels.append([key, value])
        variant, metric_type, category = classify(name, display)
        value, is_exact = rebuild(variant, display)
        recorded = exact.get((name, partition, tuple(map(tuple, labels))))
        if recorded is not None and structured_value(variant, recorded) is not None:
            value, is_exact = structured_value(variant, recorded), True
        if partition is not None:
            parts.add(partition)
        observations.append({"i": index, "k": ordinal, "n": name, "v": variant, "t": metric_type, "c": category,
                             "p": partition, "l": labels, "x": value, "d": display, "e": is_exact})
    instances.append({"id": index, "kind": kind, "detail": detail, "depth": depth,
                      "parents": [] if index == 0 else [index - 1], "partitions": max(parts) + 1 if parts else 1})

json.dump({"source": "Browser Mock recording job-37 (DataFusion 55.1.0), Executed Physical Plan",
           "instances": instances, "observations": observations},
          open(out_path, "w", encoding="utf-8"), ensure_ascii=False, separators=(",", ":"))
exact_count = sum(1 for o in observations if o["e"])
print(f"{len(instances)} operators, {len(observations)} observations, {exact_count} exact", file=sys.stderr)
