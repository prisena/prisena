#!/usr/bin/env bun
/**
 * Local measurement only: how long Profile's reading takes over a Run at the
 * default metrics budget (#656 Q4: search ≤ 50 ms, sort by value ≤ 250 ms on
 * JavaScriptCore, before any of it moves to a Web Worker).
 *
 *   bun run scripts/measure-profile-reading.ts [OBSERVATIONS] [SAMPLES] [spread|clustered]
 *
 * It generates a synthetic Run's metrics in memory — operators, observations
 * and engine summaries shaped as a Run Evidence segment delivers them, about
 * OBSERVATIONS of them (default 380,000, the largest Run the default 64 MiB
 * budget keeps) — and times the production Profile model on it: building it
 * once, a search with the listing it narrows, and sorting every observation by
 * value. The values are made up to give a realistic shape (labelled metrics,
 * repeated identities, times not recorded, Custom metrics); they are not
 * evidence, nothing is written, and no summary here is a merge the frontend
 * makes. `clustered` puts every start and end timestamp inside the same four
 * milliseconds, apart only in their sub-millisecond digits, so a value order
 * meets the most ties its millisecond key leaves to the exact text; `spread`
 * (the default) gives each its own millisecond. Bun runs JavaScriptCore, the
 * engine WKWebView uses, so this is a proxy for the WebView's main thread,
 * not a WKWebView measurement; it excludes React commits and paint.
 */
import {
  NO_FILTER,
  metricRows,
  profileListing,
  profileSearch,
  runProfileModel,
  sortObservations,
} from "../src/components/run/profile/profileModel";
import type {
  ObservedValue,
  RunEvidenceObservation,
  RunEvidenceOperator,
  RunEvidenceSummary,
  RunMetricsEvidence,
  SummaryValue,
} from "../src/types";

const [targetArgument = "380000", samplesArgument = "15", timestampsArgument = "spread"] = process.argv.slice(2);
const target = Number.parseInt(targetArgument, 10);
const samples = Number.parseInt(samplesArgument, 10);
if (!Number.isSafeInteger(target) || target < 1_000 || target > 5_000_000) throw new Error("OBSERVATIONS must be 1,000–5,000,000");
if (!Number.isSafeInteger(samples) || samples < 1 || samples > 200) throw new Error("SAMPLES must be 1–200");
if (timestampsArgument !== "spread" && timestampsArgument !== "clustered") throw new Error("TIMESTAMPS must be spread or clustered");
const clustered = timestampsArgument === "clustered";

/** A fixed-seed generator, so every run measures the same Run. */
let seed = 0x2545f491;
function random(): number {
  seed ^= seed << 13; seed ^= seed >>> 17; seed ^= seed << 5;
  return (seed >>> 0) / 4294967296;
}

const PARTITIONS = 64;
const KINDS = ["SortPreservingMergeExec", "SortExec", "ProjectionExec", "AggregateExec", "RepartitionExec",
  "HashJoinExec", "FilterExec", "CoalesceBatchesExec", "DataSourceExec"] as const;
const PLAIN = ["elapsed_compute", "output_rows", "output_bytes", "output_batches", "spill_count", "spilled_bytes",
  "spilled_rows", "mem_used", "start_timestamp", "end_timestamp", "input_rows", "build_time", "join_time",
  "probe_time", "fetch_time", "repartition_time", "time_elapsed_opening", "time_elapsed_processing",
  "bytes_scanned", "files_opened"] as const;

function valueFor(name: string, index: number): ObservedValue {
  if (name === "elapsed_compute") return { variant: "elapsedCompute", nanos: String(Math.floor(random() * 40_000_000)) };
  if (name.endsWith("_time") || name.startsWith("time_")) {
    return { variant: "time", nanos: random() < 0.2 ? "0" : String(Math.floor(random() * 9_000_000)) };
  }
  if (name === "start_timestamp" || name === "end_timestamp") {
    const millis = 1_792_000_000_000 + (clustered ? index % 4 : index);
    return { variant: name === "start_timestamp" ? "startTimestamp" : "endTimestamp",
      timestamp: random() < 0.05 ? null : `${new Date(millis).toISOString().slice(0, 23)}${String(index % 1_000_000).padStart(6, "0")}Z` };
  }
  if (name === "output_rows" || name === "input_rows") return { variant: "outputRows", count: String(Math.floor(random() * 2_000_000)) };
  if (name.endsWith("bytes") || name === "bytes_scanned") return { variant: "outputBytes", count: String(Math.floor(random() * 900_000_000)) };
  if (name === "mem_used") return { variant: "gauge", gauge: String(Math.floor(random() * 90_000_000)) };
  return { variant: "count", count: String(Math.floor(random() * 4_000)) };
}

function display(value: ObservedValue): string {
  if ("count" in value) return value.count;
  if ("gauge" in value) return value.gauge;
  if ("nanos" in value) return value.nanos === "0" ? "NOT RECORDED" : `${(Number(value.nanos) / 1e6).toFixed(2)}ms`;
  if ("timestamp" in value) return value.timestamp ?? "NONE";
  return "Ready";
}

/** Generates operators until the observation count reaches the target. */
function generate(): RunMetricsEvidence {
  const operators: RunEvidenceOperator[] = [];
  const observations: RunEvidenceObservation[] = [];
  const summaries: RunEvidenceSummary[] = [];
  let instance = 0;
  while (observations.length < target) {
    const kind = KINDS[instance % KINDS.length]!;
    const own: RunEvidenceObservation[] = [];
    const add = (name: string, partition: number | null, labels: { name: string; value: string }[], value: ObservedValue) => {
      own.push({
        record: "observation", instance, position: own.length, name, metricType: name === "elapsed_compute" || name === "output_rows" ? "summary" : "dev",
        labels, nativeDisplay: display(value), value, ...(partition === null ? {} : { partition }),
      });
    };
    for (let partition = 0; partition < PARTITIONS; partition += 1) {
      for (const name of PLAIN) add(name, partition, [], valueFor(name, observations.length + own.length));
      if (kind === "RepartitionExec") {
        for (let output = 0; output < PARTITIONS; output += 1) {
          add("send_time", partition, [{ name: "outputPartition", value: String(output) }], valueFor("send_time", output));
        }
      }
      if (kind === "DataSourceExec") {
        for (let file = 0; file < 48; file += 1) {
          const labels = [{ name: "filename", value: `part-${String(file).padStart(5, "0")}-${instance}.parquet` }];
          for (const name of ["bytes_scanned", "metadata_load_time", "row_pushdown_eval_time", "page_index_eval_time"]) {
            add(name, partition, labels, valueFor(name, file));
          }
        }
        // The engine reports some identities twice; both are kept.
        add("output_rows", partition, [], valueFor("output_rows", partition));
      }
      if (instance % 5 === 0) add("state", partition, [], { variant: "custom" });
    }
    operators.push({
      record: "operator", instance, nativeKind: kind, nativeLabel: `${kind}: synthetic operator ${instance}\n`, implicit: false,
      outputPartitions: String(PARTITIONS), metrics: "exposed", observations: own.length,
      parents: instance === 0 ? [] : [{ parent: Math.floor((instance - 1) / 2), input: (instance - 1) % 2 }],
    });
    // The Worker's summaries: one per name and variant, sources by position. Their
    // values are placeholders of the right variant; the measurement reads none.
    const groups = new Map<string, number[]>();
    for (const observation of own) {
      if (observation.value.variant === "custom") continue;
      const key = `${observation.name}\u0000${observation.value.variant}`;
      const list = groups.get(key);
      if (list) list.push(observation.position);
      else groups.set(key, [observation.position]);
    }
    for (const sources of groups.values()) {
      const first = own[sources[0]!]!;
      summaries.push({
        record: "summary", instance, name: first.name, metricType: first.metricType, rule: "sum",
        nativeDisplay: first.nativeDisplay, sources: sources as [number, ...number[]], value: first.value as SummaryValue,
      });
    }
    observations.push(...own);
    instance += 1;
  }
  return { operators, observations, summaries };
}

const generated = performance.now();
const metrics = generate();
const generatedMs = performance.now() - generated;

function median(values: number[]): number {
  const sorted = [...values].sort((left, right) => left - right);
  return sorted[Math.floor(sorted.length / 2)]!;
}
function max(values: number[]): number {
  return Math.max(...values);
}

const buildStarted = performance.now();
const model = runProfileModel(metrics);
const buildMs = performance.now() - buildStarted;

const TERMS = ["send", "outputpartition=17", "hashjoin", "part-00031", "not recorded", "elapsed_compute", "zzz"];
const search: number[] = [];
const listing: number[] = [];
const rows: number[] = [];
const sortValue: number[] = [];
const sortMetric: number[] = [];
let listed = 0;
for (let sample = 0; sample <= samples; sample += 1) {
  for (const term of TERMS) {
    const started = performance.now();
    const found = profileSearch(model, term);
    const searched = performance.now();
    const narrowed = profileListing(model, { ...NO_FILTER, search: found });
    const done = performance.now();
    metricRows(model, narrowed, { key: "plan", descending: false });
    const folded = performance.now();
    if (sample > 0) {
      search.push(searched - started);
      listing.push(done - started);
      rows.push(folded - started);
    }
    listed += narrowed.listed.length;
  }
  const everything = profileListing(model, NO_FILTER).listed;
  const sortStarted = performance.now();
  sortObservations(model, everything, { key: "value", descending: sample % 2 === 0 });
  const sorted = performance.now();
  sortObservations(model, everything, { key: "metric", descending: false });
  const byMetric = performance.now();
  if (sample > 0) {
    sortValue.push(sorted - sortStarted);
    sortMetric.push(byMetric - sorted);
  }
}

const format = (value: number) => value.toFixed(1);
console.log(JSON.stringify({
  engine: `Bun ${Bun.version} (JavaScriptCore)`,
  timestamps: timestampsArgument,
  operators: metrics.operators.length,
  observations: metrics.observations.length,
  summaries: metrics.summaries.length,
  generateMs: format(generatedMs),
  buildModelMs: format(buildMs),
  samples,
  searchMs: { median: format(median(search)), max: format(max(search)) },
  searchAndListingMs: { median: format(median(listing)), max: format(max(listing)), budget: 50 },
  searchListingAndMetricRowsMs: { median: format(median(rows)), max: format(max(rows)) },
  sortByValueMs: { median: format(median(sortValue)), max: format(max(sortValue)), budget: 250 },
  sortByMetricMs: { median: format(median(sortMetric)), max: format(max(sortMetric)) },
  listedChecksum: listed,
}, null, 2));
