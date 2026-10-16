// PROTOTYPE / THROWAWAY (issue #655). The small sample: job-37 from the
// Browser Mock recording, all 1,046 observations of its Executed Physical
// Plan (see tools/convert-job37.py for what is exact and what is rebuilt).
import sample from "./job37-evidence.json";
import {
  buildEvidence,
  type MetricCategory,
  type MetricType,
  type MetricVariant,
  type ObservationValue,
  type RawObservation,
  type RunEvidence,
} from "./evidence";

interface SampleValue {
  ns?: string;
  ts?: string | null;
  count?: string;
  part?: string;
  total?: string;
  pruned?: string;
  matched?: string;
  fully?: string;
}

interface SampleObservation {
  i: number;
  k: number;
  n: string;
  v: string;
  t: string;
  c: string | null;
  p: number | null;
  l: string[][];
  x: SampleValue;
  d: string;
  e: boolean;
}

function value(raw: SampleValue, variant: MetricVariant): ObservationValue {
  if (raw.ns !== undefined) return { kind: "time", ns: BigInt(raw.ns) };
  if ("ts" in raw) return { kind: "timestamp", iso: raw.ts ?? null };
  if (raw.part !== undefined && raw.total !== undefined) return { kind: "ratio", part: BigInt(raw.part), total: BigInt(raw.total) };
  if (raw.pruned !== undefined) {
    return { kind: "pruning", pruned: BigInt(raw.pruned), matched: BigInt(raw.matched ?? "0"), fully: BigInt(raw.fully ?? "0") };
  }
  const kind = variant === "Gauge" || variant === "CurrentMemoryUsage" || variant === "PeakMemoryUsage" ? "gauge" : "count";
  return { kind, raw: BigInt(raw.count ?? "0") };
}

export function job37Evidence(): RunEvidence {
  const observations: RawObservation[] = (sample.observations as SampleObservation[]).map((item) => {
    const variant = item.v as MetricVariant;
    return {
      instance: item.i,
      ordinal: item.k,
      name: item.n,
      variant,
      type: (item.t === "s" ? "summary" : "dev") as MetricType,
      category: item.c as MetricCategory | null,
      partition: item.p,
      labels: item.l.map(([name, text]) => [name, text] as const),
      value: value(item.x, variant),
      display: item.d,
      exact: item.e,
    };
  });
  const rebuilt = observations.filter((item) => !item.exact).length;
  return buildEvidence({
    key: "small",
    sample: `job-37 from the Browser Mock recording: real operators, partitions, labels and order; ${rebuilt} of ${observations.length} values rebuilt from the Raw display`,
    run: { number: 1, sql: sample.sql, durationMs: 1842, rows: sample.results.rows.length, partitions: 12 },
    instances: sample.instances.map((item) => ({
      id: item.id, kind: item.kind, detail: item.detail, parents: item.parents, partitions: item.partitions,
    })),
    observations,
    raw: { text: sample.raw.text, originalBytes: sample.raw.originalBytes, truncated: false },
    results: sample.results,
  });
}
