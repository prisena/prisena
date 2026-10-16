// PROTOTYPE / THROWAWAY (issue #655). The large sample: a SYNTHETIC Run, not
// evidence. A TPC-H-like four-way join at 64 partitions, generated here with
// a fixed seed so every reader sees the same numbers. Metric names, variants,
// labels and display follow DataFusion 55.1.0; the scans copy the metric
// sequence of job-37's real DataSourceExec, duplicates included. Partition 17
// of the lineitem ⋈ orders join is made slow on purpose: something to find.
import sample from "./job37-evidence.json";
import {
  buildEvidence,
  type Label,
  type MetricCategory,
  type MetricType,
  type MetricVariant,
  type ObservationValue,
  type RawInstance,
  type RawObservation,
  type RunEvidence,
} from "./evidence";

const P = 64;
const RAW_LIMIT = 1_048_576;
const START = Date.parse("2026-10-16T09:12:03.000Z");

function prng(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

type Kind = "merge" | "sort" | "projection" | "finalAgg" | "partialAgg" | "repartition" | "hashJoin" | "filter" | "scan";

interface PlanNode {
  kind: string;
  role: Kind;
  detail: string;
  parent: number | null;
  partitions: number;
  /** Relative cost, which scales the node's times. */
  cost: number;
  rowsOut: number;
  exprs?: string[];
}

const SQL = `SELECT n_name, date_trunc('month', o_orderdate) AS month,
       sum(l_extendedprice * (1 - l_discount)) AS revenue, count(*) AS orders
FROM lineitem JOIN orders ON l_orderkey = o_orderkey
JOIN customer ON o_custkey = c_custkey JOIN nation ON c_nationkey = n_nationkey
WHERE l_returnflag = 'R' AND o_orderdate >= DATE '1994-01-01' AND o_orderdate < DATE '1995-01-01'
GROUP BY 1, 2 ORDER BY revenue DESC, n_name`;

const NODES: PlanNode[] = [
  { kind: "SortPreservingMergeExec", role: "merge", detail: "[revenue@2 DESC, n_name@0 ASC NULLS LAST]", parent: null, partitions: 1, cost: 0.4, rowsOut: 300 },
  { kind: "SortExec", role: "sort", detail: "expr=[revenue@2 DESC, n_name@0 ASC NULLS LAST], preserve_partitioning=[true]", parent: 0, partitions: P, cost: 0.6, rowsOut: 300 },
  { kind: "ProjectionExec", role: "projection", detail: "expr=[n_name@0 as n_name, month@1 as month, sum(revenue)@2 as revenue, count(Int64(1))@3 as orders]", parent: 1, partitions: P, cost: 0.2, rowsOut: 300,
    exprs: ["n_name@0 AS n_name", "month@1 AS month", "sum(revenue)@2 AS revenue", "count(Int64(1))@3 AS orders"] },
  { kind: "AggregateExec", role: "finalAgg", detail: "mode=FinalPartitioned, gby=[n_name@0 as n_name, month@1 as month], aggr=[sum(revenue), count(Int64(1))]", parent: 2, partitions: P, cost: 3, rowsOut: 300 },
  { kind: "RepartitionExec", role: "repartition", detail: "partitioning=Hash([n_name@0, month@1], 64), input_partitions=64", parent: 3, partitions: P, cost: 1.2, rowsOut: 19_200 },
  { kind: "AggregateExec", role: "partialAgg", detail: "mode=Partial, gby=[n_name@3 as n_name, date_trunc(month, o_orderdate@2) as month], aggr=[sum(l_extendedprice * (Int64(1) - l_discount)), count(Int64(1))]", parent: 4, partitions: P, cost: 14, rowsOut: 19_200 },
  { kind: "ProjectionExec", role: "projection", detail: "expr=[l_extendedprice@0 as l_extendedprice, l_discount@1 as l_discount, o_orderdate@2 as o_orderdate, n_name@4 as n_name, c_custkey@3 as c_custkey]", parent: 5, partitions: P, cost: 0.8, rowsOut: 224_311,
    exprs: ["l_extendedprice@0 AS l_extendedprice", "l_discount@1 AS l_discount", "o_orderdate@2 AS o_orderdate", "n_name@4 AS n_name", "c_custkey@3 AS c_custkey"] },
  { kind: "HashJoinExec", role: "hashJoin", detail: "mode=Partitioned, join_type=Inner, on=[(o_custkey@3, c_custkey@0)]", parent: 6, partitions: P, cost: 12, rowsOut: 224_311 },
  { kind: "RepartitionExec", role: "repartition", detail: "partitioning=Hash([o_custkey@3], 64), input_partitions=64", parent: 7, partitions: P, cost: 2.6, rowsOut: 224_311 },
  { kind: "HashJoinExec", role: "hashJoin", detail: "mode=Partitioned, join_type=Inner, on=[(l_orderkey@0, o_orderkey@0)]", parent: 8, partitions: P, cost: 30, rowsOut: 224_311 },
  { kind: "RepartitionExec", role: "repartition", detail: "partitioning=Hash([l_orderkey@0], 64), input_partitions=64", parent: 9, partitions: P, cost: 6, rowsOut: 1_478_870 },
  { kind: "FilterExec", role: "filter", detail: "l_returnflag@3 = R", parent: 10, partitions: P, cost: 5, rowsOut: 1_478_870 },
  { kind: "DataSourceExec", role: "scan", detail: "file_groups={64 groups: [[lineitem/part-00000.parquet:0..10485760], ...]}, projection=[l_orderkey, l_extendedprice, l_discount, l_returnflag], file_type=parquet, predicate=l_returnflag@3 = R", parent: 11, partitions: P, cost: 24, rowsOut: 6_001_215 },
  { kind: "RepartitionExec", role: "repartition", detail: "partitioning=Hash([o_orderkey@0], 64), input_partitions=64", parent: 9, partitions: P, cost: 1.6, rowsOut: 227_597 },
  { kind: "FilterExec", role: "filter", detail: "o_orderdate@2 >= 1994-01-01 AND o_orderdate@2 < 1995-01-01", parent: 13, partitions: P, cost: 1.4, rowsOut: 227_597 },
  { kind: "DataSourceExec", role: "scan", detail: "file_groups={64 groups: [[orders/part-00000.parquet:0..4194304], ...]}, projection=[o_orderkey, o_custkey, o_orderdate], file_type=parquet, predicate=o_orderdate@2 >= 1994-01-01 AND o_orderdate@2 < 1995-01-01", parent: 14, partitions: P, cost: 8, rowsOut: 1_500_000 },
  { kind: "RepartitionExec", role: "repartition", detail: "partitioning=Hash([c_custkey@0], 64), input_partitions=64", parent: 7, partitions: P, cost: 0.5, rowsOut: 150_000 },
  { kind: "HashJoinExec", role: "hashJoin", detail: "mode=CollectLeft, join_type=Inner, on=[(n_nationkey@0, c_nationkey@1)]", parent: 16, partitions: P, cost: 1.1, rowsOut: 150_000 },
  { kind: "DataSourceExec", role: "scan", detail: "file_groups={1 group: [[nation/part-00000.parquet]]}, projection=[n_nationkey, n_name], file_type=parquet", parent: 17, partitions: 1, cost: 0.05, rowsOut: 25 },
  { kind: "DataSourceExec", role: "scan", detail: "file_groups={64 groups: [[customer/part-00000.parquet:0..1048576], ...]}, projection=[c_custkey, c_nationkey], file_type=parquet", parent: 17, partitions: P, cost: 1.6, rowsOut: 150_000 },
];

/** The real DataSourceExec's metric sequence from job-37 (partition 0), duplicates included. */
const SCAN_METRICS = (sample.observations as Array<{ i: number; n: string; v: string; t: string; c: string | null; l: string[][] }>)
  .filter((item) => item.i === 7)
  .map((item) => ({ name: item.n, variant: item.v as MetricVariant, type: (item.t === "s" ? "summary" : "dev") as MetricType, category: item.c as MetricCategory | null }));

const HOT_JOIN = 9;
const HOT_PARTITION = 17;

export function syntheticEvidence(): RunEvidence {
  const random = prng(655);
  const instances: RawInstance[] = NODES.map((node, id) => ({
    id, kind: node.kind, detail: node.detail, parents: node.parent === null ? [] : [node.parent], partitions: node.partitions,
  }));
  const observations: RawObservation[] = [];

  for (const [id, node] of NODES.entries()) {
    let ordinal = 0;
    const add = (partition: number | null, name: string, variant: MetricVariant, type: MetricType, category: MetricCategory | null,
      value: ObservationValue, labels: readonly Label[] = []) => {
      observations.push({ instance: id, ordinal: ordinal++, name, variant, type, category, partition, labels, value, display: "", exact: true });
    };
    const skew = (partition: number) => (id === HOT_JOIN && partition === HOT_PARTITION ? 9.5 : 0.75 + random() * 0.5);
    const timeNs = (partition: number, scale: number, notRecorded = 0) => {
      if (random() < notRecorded) return { kind: "time", ns: 0n } as const;
      return { kind: "time", ns: BigInt(Math.max(1, Math.round(node.cost * scale * skew(partition) * 1e6 * (0.6 + random() * 0.8) / 4))) } as const;
    };
    const rowsOf = (partition: number) => BigInt(Math.round((node.rowsOut / node.partitions) * (id === HOT_JOIN && partition === HOT_PARTITION ? 6 : 0.8 + random() * 0.4)));
    const stamp = (offsetMs: number) => ({ kind: "timestamp", iso: new Date(START + offsetMs).toISOString().replace("Z", `${String(Math.floor(random() * 1000)).padStart(3, "0")}Z`) } as const);
    const baseline = (partition: number) => {
      const rows = rowsOf(partition);
      const begin = 3 + id * 2 + random() * 6;
      add(partition, "start_timestamp", "StartTimestamp", "dev", "timing", stamp(begin));
      add(partition, "end_timestamp", "EndTimestamp", "dev", "timing", stamp(begin + 400 + node.cost * 90 * skew(partition)));
      add(partition, "elapsed_compute", "ElapsedCompute", "summary", "timing", timeNs(partition, 40, node.role === "sort" ? 0.25 : 0.03));
      add(partition, "output_rows", "OutputRows", "summary", "rows", { kind: "count", raw: rows });
      add(partition, "output_bytes", "OutputBytes", "summary", "bytes", { kind: "count", raw: rows * BigInt(18 + Math.floor(random() * 30)) });
      add(partition, "output_batches", "OutputBatches", "dev", null, { kind: "count", raw: rows / 8192n + 1n });
    };
    const spills = (partition: number) => {
      add(partition, "spill_count", "SpillCount", "summary", null, { kind: "count", raw: 0n });
      add(partition, "spilled_bytes", "SpilledBytes", "summary", "bytes", { kind: "count", raw: 0n });
      add(partition, "spilled_rows", "SpilledRows", "summary", "rows", { kind: "count", raw: 0n });
    };
    const ratio = (partition: number, name: string, part: bigint, total: bigint) =>
      add(partition, name, "Ratio", "dev", null, { kind: "ratio", part, total });

    for (let partition = 0; partition < node.partitions; partition += 1) {
      switch (node.role) {
        case "merge":
          baseline(partition);
          break;
        case "sort":
          baseline(partition);
          spills(partition);
          add(partition, "peak_mem_used", "PeakMemoryUsage", "summary", "bytes", { kind: "gauge", raw: BigInt(65_536 + Math.floor(random() * 400_000)) });
          break;
        case "projection":
          for (const [index, expr] of (node.exprs ?? []).entries()) {
            add(partition, `expr_${index}_eval_time`, "Time", "dev", "timing", timeNs(partition, 2, 0.35), [["expr", expr]]);
          }
          baseline(partition);
          break;
        case "finalAgg":
        case "partialAgg": {
          baseline(partition);
          spills(partition);
          const input = node.role === "partialAgg" ? rowsOf(partition) * 11n : 300n;
          add(partition, "skipped_aggregation_rows", "Count", "dev", null, { kind: "count", raw: 0n });
          ratio(partition, "reduction_factor", rowsOf(partition), input);
          for (const name of ["time_calculating_group_ids", "aggregate_arguments_time", "aggregation_time", "emitting_time"]) {
            add(partition, name, "Time", "dev", "timing", timeNs(partition, name === "aggregation_time" ? 18 : 6, 0.05));
          }
          add(partition, "peak_mem_used", "PeakMemoryUsage", "summary", "bytes", { kind: "gauge", raw: BigInt(1_048_576 + Math.floor(random() * 6_000_000)) });
          break;
        }
        case "repartition":
          baseline(partition);
          spills(partition);
          add(partition, "fetch_time", "Time", "dev", "timing", timeNs(partition, 30));
          add(partition, "repartition_time", "Time", "dev", "timing", timeNs(partition, 4, 0.1));
          for (let output = 0; output < P; output += 1) {
            add(partition, "send_time", "Time", "dev", "timing", timeNs(partition, 0.2, 0.22), [["outputPartition", String(output)]]);
          }
          break;
        case "hashJoin": {
          baseline(partition);
          const probe = rowsOf(partition) * 6n;
          add(partition, "build_time", "Time", "dev", "timing", timeNs(partition, 12));
          add(partition, "build_input_batches", "Count", "dev", null, { kind: "count", raw: probe / 81_920n + 1n });
          add(partition, "build_input_rows", "Count", "dev", "rows", { kind: "count", raw: probe / 5n });
          add(partition, "build_mem_used", "Gauge", "dev", "bytes", { kind: "gauge", raw: (probe / 5n) * 48n + 65_536n });
          add(partition, "input_batches", "Count", "dev", null, { kind: "count", raw: probe / 8192n + 1n });
          add(partition, "input_rows", "Count", "dev", "rows", { kind: "count", raw: probe });
          add(partition, "join_time", "Time", "dev", "timing", timeNs(partition, 26));
          ratio(partition, "probe_hit_rate", rowsOf(partition), probe);
          ratio(partition, "avg_fanout", rowsOf(partition), probe / 6n + 1n);
          if (id === HOT_JOIN) {
            const hot = partition === HOT_PARTITION;
            add(partition, "bucket_fill", "Custom", "dev", null, {
              kind: "custom",
              native: hot ? "p50=9 p95=212 max=4,096 (65,536 buckets)" : `p50=${2 + Math.floor(random() * 3)} p95=${12 + Math.floor(random() * 9)} max=${60 + Math.floor(random() * 40)} (65,536 buckets)`,
            });
          }
          break;
        }
        case "filter":
          baseline(partition);
          ratio(partition, "selectivity", rowsOf(partition), rowsOf(partition) * 4n + 1n);
          break;
        case "scan":
          for (const metric of SCAN_METRICS) add(partition, metric.name, metric.variant, metric.type, metric.category, scanValue(metric.name, metric.variant, partition));
          break;
      }
    }

    function scanValue(name: string, variant: MetricVariant, partition: number): ObservationValue {
      switch (variant) {
        case "ElapsedCompute":
        case "Time":
          return timeNs(partition, name.startsWith("time_elapsed") ? 60 : 3, name.endsWith("eval_time") ? 0.5 : 0.02);
        case "StartTimestamp":
          return stamp(2 + random() * 4);
        case "EndTimestamp":
          return stamp(600 + node.cost * 80 * skew(partition));
        case "OutputRows":
          return { kind: "count", raw: rowsOf(partition) };
        case "OutputBytes":
          return { kind: "count", raw: rowsOf(partition) * 24n };
        case "OutputBatches":
          return { kind: "count", raw: rowsOf(partition) / 8192n + 1n };
        case "PruningMetrics": {
          const total = BigInt(2 + Math.floor(random() * 3));
          return { kind: "pruning", pruned: name.includes("statistics") ? 1n : 0n, matched: total - (name.includes("statistics") ? 1n : 0n), fully: 0n };
        }
        case "Ratio":
          return { kind: "ratio", part: BigInt(Math.floor(random() * 80) + 10), total: 100n };
        default:
          return { kind: "count", raw: name.startsWith("bytes") ? BigInt(3_000_000 + Math.floor(random() * 2_000_000)) : name.includes("files") ? 1n : 0n };
      }
    }
  }

  for (const observation of observations) observation.display = engineDisplay(observation);
  const raw = rawPlan(observations);
  return buildEvidence({
    key: "large",
    sample: "SYNTHETIC, not evidence: a TPC-H-like join at 64 partitions, made up with a fixed seed to show scale",
    run: { number: 7, sql: SQL, durationMs: 3_842, rows: 300, partitions: P },
    instances,
    observations,
    raw,
    results: null,
  });
}

/** The engine's own display, as DataFusion's metrics Display writes it. */
function engineDisplay(observation: RawObservation): string {
  const value = observation.value;
  switch (value.kind) {
    case "time":
      if (value.ns === 0n) return "NOT RECORDED";
      if (value.ns < 1_000n) return `${value.ns}ns`;
      if (value.ns < 1_000_000n) return `${(Number(value.ns) / 1e3).toFixed(2)}µs`;
      if (value.ns < 1_000_000_000n) return `${(Number(value.ns) / 1e6).toFixed(2)}ms`;
      return `${(Number(value.ns) / 1e9).toFixed(2)}s`;
    case "timestamp":
      return value.iso === null ? "NOT RECORDED" : `${value.iso.slice(0, 10)} ${value.iso.slice(11, value.iso.length - 1)} UTC`;
    case "ratio":
      return value.total === 0n ? `N/A (${value.part}/${value.total})` : `${Math.round((Number(value.part) / Number(value.total)) * 100)}% (${value.part}/${value.total})`;
    case "pruning":
      return `${value.pruned + value.matched} total → ${value.matched} matched`;
    case "custom":
      return value.native;
    case "count":
    case "gauge": {
      if (observation.category === "bytes") {
        const bytes = Number(value.raw);
        if (bytes < 1024) return `${bytes}.0 B`;
        if (bytes < 1024 ** 2) return `${(bytes / 1024).toFixed(1)} KB`;
        return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
      }
      const count = Number(value.raw);
      if (count < 1000) return String(count);
      if (count < 1_000_000) return `${(count / 1e3).toFixed(2)} K`;
      return `${(count / 1e6).toFixed(2)} M`;
    }
  }
}

/** Raw text in DataFusion's layout, cut at the Raw limit (1 MiB) as the product cuts it. */
function rawPlan(observations: RawObservation[]): RunEvidence["raw"] {
  const byInstance = new Map<number, string[]>();
  for (const observation of observations) {
    const labels = [`partition=${observation.partition ?? 0}`, ...observation.labels.map(([name, value]) => `${name}=${value}`)].join(", ");
    const list = byInstance.get(observation.instance) ?? [];
    list.push(`${observation.name}{${labels}}=${observation.display}`);
    byInstance.set(observation.instance, list);
  }
  const depthOf = (id: number): number => (NODES[id].parent === null ? 0 : depthOf(NODES[id].parent as number) + 1);
  const lines = NODES.map((node, id) => `${"  ".repeat(depthOf(id))}${node.kind}: ${node.detail}, metrics=[${(byInstance.get(id) ?? []).join(", ")}]`);
  const order: number[] = [];
  const visit = (id: number) => {
    order.push(id);
    NODES.forEach((node, child) => { if (node.parent === id) visit(child); });
  };
  visit(0);
  const full = order.map((id) => lines[id]).join("\n");
  const bytes = new TextEncoder().encode(full);
  if (bytes.length <= RAW_LIMIT) return { text: full, originalBytes: bytes.length, truncated: false };
  // A cut inside a multi-byte character decodes to one replacement character: drop it.
  let cut = new TextDecoder().decode(bytes.subarray(0, RAW_LIMIT));
  if (cut.charCodeAt(cut.length - 1) === 0xfffd) cut = cut.slice(0, -1);
  return { text: cut, originalBytes: bytes.length, truncated: true };
}

