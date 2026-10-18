import { describe, expect, test } from "bun:test";
import {
  NO_FILTER,
  heatGrid,
  inspectorObservations,
  metricLabelling,
  metricRows,
  metricTableSort,
  observationNotRecorded,
  partitionStrip,
  profileListing,
  profileSearch,
  runProfileModel,
  sortObservations,
  type ProfileFilter,
  type RunProfileModel,
} from "../src/components/run/profile/profileModel";
import { mockRunMetrics } from "./planEvidenceFixtures";
import { join, metrics, onePartitionMetrics, repartition, scan, sendTimeRun } from "./profileFixtures";

/**
 * The Profile's reading model (#655): plan-tree order and time share, the
 * hottest operator, search, facets, toggles, orders, metric rows, partition
 * strips and heat cells — over illustrative records shaped as a Run
 * Evidence segment delivers them. Test data only: every summary is stated
 * as the Worker would state it; the model merges none.
 */

const model = runProfileModel(metrics);
/** The Run position of instance `instance`'s observation at MetricsSet `position`. */
const at = (instance: number, position: number) => model.operatorObservations(instance)[position]!;
const filterWith = (overrides: Partial<ProfileFilter>): ProfileFilter => ({ ...NO_FILTER, ...overrides });
const names = (model: RunProfileModel, positions: Int32Array) => [...positions].map((position) => model.observation(position).name);

describe("the Operators tree (#655 Q1, Q7)", () => {
  test("is built once per evidence, in plan order, an instance with two parents listed under each", () => {
    expect(runProfileModel(metrics)).toBe(model);
    expect(model.tree.map((row) => [row.instance, row.depth, row.repeat])).toEqual([
      [0, 0, false], [1, 1, false], [3, 2, false], [2, 1, false], [3, 2, true],
    ]);
  });

  test("shares the Run's summed engine elapsed_compute summaries, and opens on the hottest", () => {
    expect(model.totalElapsed).toBe(1000n + 101n + 9007199254740993n);
    expect(model.hottest).toBe(2);
    expect(model.timeOrder).toEqual([2, 0, 1, 3]);
    expect(model.share(2)).toBeCloseTo(1, 10);
    expect(model.share(0)! / model.share(1)!).toBeCloseTo(1000 / 101, 6);
    // No elapsed_compute summary, no share: never a 0 the engine did not report.
    expect(model.share(3)).toBeNull();
    expect(model.elapsed(1)?.value).toEqual({ variant: "elapsedCompute", nanos: "101" });
    expect(model.outputRows(0)?.value).toEqual({ variant: "outputRows", count: "12" });
    expect(model.outputRows(3)).toBeNull();
  });

  test("lists each operator's metrics: its engine summaries in order, then its Custom metrics", () => {
    expect(model.operatorMetrics(0).map((metric) => [metric.kind, metric.name, metric.sources.length]))
      .toEqual([["summary", "elapsed_compute", 2], ["summary", "output_rows", 2], ["native", "join_state", 1]]);
    expect(model.metricOf(at(0, 4))?.kind).toBe("native");
    expect(model.metricOf(at(1, 3))?.name).toBe("send_time");
    expect(model.operatorNatives(0)).toBe(1);
  });
});

describe("one value's identity (#655 Q5, #656 scenarios 13, 20, 25)", () => {
  test("repeats of a name, partition and labels are each kept and numbered, 1 of 2", () => {
    expect(model.repeat(at(1, 6))).toEqual({ rank: 1, count: 2 });
    expect(model.repeat(at(1, 7))).toEqual({ rank: 2, count: 2 });
    expect(model.repeat(at(1, 8))).toEqual({ rank: 1, count: 1 });
    expect(model.operatorRepeats(1)).toBe(1);
    // Different labels are different identities.
    expect(model.repeat(at(1, 2)).count).toBe(1);
    expect(model.flagCounts).toEqual({ notRecorded: 3, repeated: 2, native: 1 });
  });

  test("a Time of zero and a null timestamp are not recorded and keep their place", () => {
    expect(observationNotRecorded(model, at(1, 0))).toBe(true);
    expect(observationNotRecorded(model, at(1, 5))).toBe(true);
    expect(observationNotRecorded(model, at(3, 1))).toBe(true);
    expect(observationNotRecorded(model, at(2, 3))).toBe(false);
    expect(model.positionOf(model.observation(at(3, 2)))).toBe(at(3, 2));
  });
});

describe("search (#655 Q4, Q7)", () => {
  test("matches the operator, the metric, the labels and the engine's display, case aside", () => {
    expect(profileSearch(model, "  ")).toBeNull();
    const byOperator = profileSearch(model, "hashjoin")!;
    expect([...byOperator.observations].reduce((sum, hit) => sum + hit, 0)).toBe(join.length);
    expect([...byOperator.operators]).toEqual([1, 0, 0, 0]);
    expect(byOperator.operatorMatches).toBe(1);
    const byLabel = profileSearch(model, "OUTPUTPARTITION=1")!;
    expect(names(model, profileListing(model, filterWith({ search: byLabel })).listed)).toEqual(["send_time", "send_time"]);
    const byDisplay = profileSearch(model, "ready(probe)")!;
    expect(names(model, profileListing(model, filterWith({ search: byDisplay })).listed)).toEqual(["join_state"]);
    const byName = profileSearch(model, "spill")!;
    expect([...byName.operators]).toEqual([0, 0, 1, 0]);
    // An operator matched by its label marks it; the tree keeps its shape.
    expect(profileSearch(model, "file_groups")!.operators[3]).toBe(1);
  });
});

describe("listing: toggles, facets and a chosen metric (#655 Q4, D1)", () => {
  test("the three toggles admit not recorded, repeated and native-only observations", () => {
    expect(profileListing(model, NO_FILTER).listed).toHaveLength(metrics.observations.length);
    expect(names(model, profileListing(model, filterWith({ flags: new Set(["notRecorded"]) })).listed))
      .toEqual(["elapsed_compute", "send_time", "start_timestamp"]);
    expect([...profileListing(model, filterWith({ flags: new Set(["repeated"]) })).listed]).toEqual([at(1, 6), at(1, 7)]);
    expect([...profileListing(model, filterWith({ flags: new Set(["native"]) })).listed]).toEqual([at(0, 4)]);
    expect(profileListing(model, filterWith({ flags: new Set(["native", "repeated"]) })).listed).toHaveLength(0);
  });

  test("facets count what the search and toggles admit; their choices narrow only what is listed", () => {
    const sendTime = model.names.indexOf("send_time");
    const all = profileListing(model, NO_FILTER);
    const narrowed = profileListing(model, filterWith({ names: new Set([sendTime]) }));
    expect(narrowed.listed).toHaveLength(4);
    expect([...narrowed.nameCounts]).toEqual([...all.nameCounts]);
    expect(narrowed.operatorCounts[1]).toBe(repartition.length);
    expect(narrowed.admitted).toBe(metrics.observations.length);
    const partitionAll = model.partitions.indexOf(null);
    expect(partitionAll).toBe(0);
    expect(names(model, profileListing(model, filterWith({ partitions: new Set([partitionAll]) })).listed))
      .toEqual(["elapsed_compute", "scan_efficiency_ratio", "row_groups_pruned"]);
    const label = model.labels.indexOf("outputPartition=0");
    expect(profileListing(model, filterWith({ labels: new Set([label]) })).listed).toHaveLength(2);
    expect(all.labelCounts[label]).toBe(2);
    const operator = profileListing(model, filterWith({ operators: new Set([3]) }));
    expect(operator.listed).toHaveLength(scan.length);
  });

  test("a filter never changes what a summary covers: it reads 'listed 2 / 4'", () => {
    const sendTime = model.operatorMetrics(1).find((metric) => metric.name === "send_time")!;
    const listing = profileListing(model, filterWith({ search: profileSearch(model, "outputpartition=1") }));
    expect(listing.metricListed[sendTime.id]).toBe(2);
    expect(sendTime.sources).toHaveLength(4);
    expect(sendTime.kind === "summary" && sendTime.summary.value).toEqual({ variant: "time", nanos: "61" });
    // A chosen metric lists only its own observations.
    const chosen = profileListing(model, filterWith({ metric: sendTime.id }));
    expect([...chosen.listed]).toEqual([...sendTime.sources]);
  });
});

describe("orders (#655 Q4)", () => {
  const everything = profileListing(model, NO_FILTER).listed;

  test("plan order is the segment's, its reverse descending", () => {
    expect([...sortObservations(model, everything, { key: "plan", descending: false })]).toEqual([...everything]);
    expect([...sortObservations(model, everything, { key: "plan", descending: true })]).toEqual([...everything].reverse());
  });

  test("by value, exactly beyond 2^53: quantities, then instants, ratios and pruning; no order last both ways", () => {
    const descending = sortObservations(model, everything, { key: "value", descending: true });
    expect([...descending.slice(0, 3)]).toEqual([at(2, 1), at(2, 2), at(2, 0)]);
    // What has no order — a Custom display, an instant never recorded — closes the list in plan order.
    expect([...descending.slice(-2)]).toEqual([at(0, 4), at(3, 1)]);
    // After every quantity: the recorded instant, the ratio, the pruning parts.
    expect([...descending.slice(-5, -2)]).toEqual([at(3, 0), at(3, 2), at(3, 3)]);
    const ascending = sortObservations(model, everything, { key: "value", descending: false });
    expect([...ascending.slice(-2)]).toEqual([at(0, 4), at(3, 1)]);
    expect([...ascending].indexOf(at(2, 2))).toBeLessThan([...ascending].indexOf(at(2, 1)));
    // Equal values keep plan order: the repeated output_rows of partition 0.
    expect([...ascending].indexOf(at(1, 6))).toBeLessThan([...ascending].indexOf(at(1, 7)));
  });

  test("by metric name and by partition, all of an operator's partitions first", () => {
    const byMetric = names(model, sortObservations(model, everything, { key: "metric", descending: false }));
    expect(byMetric[0]).toBe("elapsed_compute");
    expect(byMetric.at(-1)).toBe("start_timestamp");
    const byPartition = sortObservations(model, everything, { key: "partition", descending: false });
    expect(model.observation(byPartition[0]!).partition).toBeUndefined();
    expect(model.observation(byPartition.at(-1)!).partition).toBe(1);
  });

  test("metric rows: every listed metric, Custom included, by plan order or by summary value", () => {
    const listing = profileListing(model, NO_FILTER);
    const plan = metricRows(model, listing, { key: "plan", descending: false });
    expect([...plan].map((id) => model.metricList[id]!.name).slice(0, 3)).toEqual(["elapsed_compute", "output_rows", "join_state"]);
    expect(plan).toHaveLength(model.metricList.length);
    const byValue = metricRows(model, listing, { key: "value", descending: true });
    expect(model.metricList[byValue[0]!]!.name).toBe("output_rows");
    expect(model.metricList[byValue[0]!]!.instance).toBe(2);
    expect(model.metricList[byValue.at(-1)!]!.kind).toBe("native");
    const searched = metricRows(model, profileListing(model, filterWith({ search: profileSearch(model, "send") })), PLAN_ORDER_SORT);
    expect([...searched].map((id) => model.metricList[id]!.name)).toEqual(["send_time"]);
  });

  test("a metric has no partition: the table's partition order reads as plan order, ascending, either way", () => {
    const listing = profileListing(model, NO_FILTER);
    const plan = [...metricRows(model, listing, PLAN_ORDER_SORT)];
    expect([...metricRows(model, listing, { key: "partition", descending: true })]).toEqual(plan);
    expect([...metricRows(model, listing, { key: "partition", descending: false })]).toEqual(plan);
    expect(metricTableSort({ key: "partition", descending: true })).toEqual(PLAN_ORDER_SORT);
    expect(metricTableSort({ key: "value", descending: true })).toEqual({ key: "value", descending: true });
  });
});

const PLAN_ORDER_SORT = { key: "plan", descending: false } as const;

describe("the inspector's strips and heat cells (#655 Q2, D3)", () => {
  test("a strip draws one real observation per partition and marks the highest", () => {
    const strip = partitionStrip(model, model.operatorMetrics(0)[0]!)!;
    expect(strip.cells.map((cell) => [cell.partition, cell.observation])).toEqual([[0, at(0, 0)], [1, at(0, 1)]]);
    expect(strip.highest).toBe(at(0, 1));
    expect(strip.cells[1]!.strength).toBe(1);
    expect(strip.cells[0]!.strength).toBeCloseTo(300 / 700, 6);
    expect(strip.labelled).toBe(false);
    expect(partitionStrip(model, model.operatorMetrics(0)[0]!)).toBe(strip);
  });

  test("a labelled metric's cell is that partition's highest; a value not recorded keeps its cell", () => {
    const sendTime = model.operatorMetrics(1).find((metric) => metric.name === "send_time")!;
    const strip = partitionStrip(model, sendTime)!;
    expect(strip.labelled).toBe(true);
    expect(strip.labelValues).toBe(2);
    expect(strip.cells.map((cell) => cell.observation)).toEqual([at(1, 3), at(1, 4)]);
    expect(strip.highest).toBe(at(1, 4));
    const elapsedStrip = partitionStrip(model, model.operatorMetrics(1)[0]!)!;
    expect(elapsedStrip.cells[0]).toMatchObject({ recorded: false, strength: 0 });
  });

  test("every partition reporting 0 says so; instants, ratios and one partition draw none", () => {
    expect(partitionStrip(model, model.operatorMetrics(2).find((metric) => metric.name === "spill_count")!)!.allZero).toBe(true);
    expect(partitionStrip(model, model.operatorMetrics(3)[0]!)).toBeNull();
    expect(partitionStrip(model, model.operatorMetrics(3)[1]!)).toBeNull();
    expect(partitionStrip(model, model.operatorMetrics(2)[0]!)).toBeNull();
    expect(partitionStrip(model, model.operatorMetrics(0)[2]!)).toBeNull();
  });

  test("labelled is more than one label value in a partition, on one partition or many; repeats label nothing", () => {
    const single = runProfileModel(onePartitionMetrics);
    const [elapsedCompute, sendTime, outputRows] = single.operatorMetrics(0);
    expect(metricLabelling(single, sendTime!)).toEqual({ labelled: true, labelValues: 3 });
    // One partition draws no strip, and still reads as heat cells: one row, a column per label value.
    expect(partitionStrip(single, sendTime!)).toBeNull();
    const grid = heatGrid(single, sendTime!)!;
    expect(grid.rows).toEqual([0]);
    expect(grid.columns).toEqual(["0", "1", "2"]);
    expect(grid.columnLabels).toEqual(["outputPartition=0", "outputPartition=1", "outputPartition=2"]);
    expect(grid.highest).toBe(single.operatorObservations(0)[3]);
    expect(metricLabelling(single, outputRows!)).toEqual({ labelled: false, labelValues: 0 });
    expect(heatGrid(single, outputRows!)).toBeNull();
    expect(metricLabelling(single, elapsedCompute!).labelled).toBe(false);
    // Over many partitions, the same rule: send_time holds two label values in each.
    expect(metricLabelling(model, model.operatorMetrics(1).find((metric) => metric.name === "send_time")!)).toEqual({ labelled: true, labelValues: 2 });
  });

  test("heat cells lay a labelled metric out as partition × label value", () => {
    const sendTime = model.operatorMetrics(1).find((metric) => metric.name === "send_time")!;
    const grid = heatGrid(model, sendTime)!;
    expect(grid.rows).toEqual([0, 1]);
    expect(grid.columns).toEqual(["0", "1"]);
    expect([grid.cell(0, 0), grid.cell(0, 1), grid.cell(1, 0), grid.cell(1, 1)]).toEqual([at(1, 2), at(1, 3), at(1, 4), at(1, 5)]);
    expect(grid.filled).toBe(4);
    expect(grid.highest).toBe(at(1, 4));
    expect(grid.highestCell).toBe(2);
    expect(grid.strength(1, 0)).toBe(1);
    expect(grid.strength(1, 1)).toBe(0);
    expect([grid.cell(2, 0), grid.cell(0, 2), grid.count(0, 0), grid.count(5, 5)]).toEqual([-1, -1, 1, 0]);
    expect(heatGrid(model, model.operatorMetrics(0)[0]!)).toBeNull();
  });

  test("the inspector's All lists an operator's observations, or one chosen metric's, by value on request", () => {
    expect([...inspectorObservations(model, 1, null, false)]).toEqual([...model.operatorObservations(1)]);
    const sendTime = model.operatorMetrics(1).find((metric) => metric.name === "send_time")!;
    expect([...inspectorObservations(model, 1, sendTime, true)]).toEqual([at(1, 4), at(1, 3), at(1, 2), at(1, 5)]);
    // A metric of another operator does not narrow this one.
    expect(inspectorObservations(model, 0, sendTime, false)).toHaveLength(join.length);
  });
});

describe("a label list is its ordered names and values, nothing else (#655 Q4, Q5, D3)", () => {
  // Label names and values are the engine's text: any of them may hold ", ",
  // "=", quotes, control characters or nothing at all.
  const adversarial = runProfileModel(sendTimeRun([
    { partition: 0, labels: [["a", "b\u0001c\u0000d"]] },
    { partition: 0, labels: [["a", "b"], ["c", "d"]] },
    { partition: 0, labels: [["a=b", "c"]] },
    { partition: 0, labels: [["a", "b=c"]] },
    { partition: 0, labels: [["q", "\"x\", y=1"]] },
    { partition: 0, labels: [["q", "\"x\""], ["y", "1"]] },
    { partition: 0, labels: [["", ""]] },
    { partition: 0, labels: [["", ""], ["", ""]] },
    { partition: 0, labels: [["", "="]] },
    { partition: 0, labels: [["=", ""]] },
    { partition: 0, labels: [] },
    { partition: 0, labels: [["a", "b=c"]] },
  ]));
  const listed = (term: string) => [...profileListing(adversarial, filterWith({ search: profileSearch(adversarial, term) })).listed];

  test("no two different label lists share an identity: only a true repeat reads 1 of 2", () => {
    expect(Array.from({ length: 12 }, (_, position) => adversarial.repeat(position).count))
      .toEqual([1, 1, 1, 2, 1, 1, 1, 1, 1, 1, 1, 2]);
    expect(adversarial.repeat(11)).toEqual({ rank: 2, count: 2 });
    expect(adversarial.flagCounts.repeated).toBe(2);
    expect(adversarial.operatorRepeats(0)).toBe(1);
  });

  test("each label list is searched as its own text, whatever another list's text looks like", () => {
    expect(listed("c=d")).toEqual([1]);
    expect(listed("b\u0001c")).toEqual([0]);
    expect(listed("\"x\", y=1")).toEqual([4, 5]);
    expect(listed("q=\"x\"")).toEqual([4, 5]);
  });

  test("the label facet keeps names and values apart: `a=b` = `c` and `a` = `b=c` are two labels", () => {
    // Both read `a=b=c`; the first is the one seen first.
    const lookalikes = adversarial.labels.flatMap((text, id) => (text === "a=b=c" ? [id] : []));
    expect(lookalikes).toHaveLength(2);
    const all = profileListing(adversarial, NO_FILTER);
    expect(lookalikes.map((id) => all.labelCounts[id])).toEqual([1, 2]);
    expect([...profileListing(adversarial, filterWith({ labels: new Set([lookalikes[0]!]) })).listed]).toEqual([2]);
    expect([...profileListing(adversarial, filterWith({ labels: new Set([lookalikes[1]!]) })).listed]).toEqual([3, 11]);
    // An empty name or value is a label of its own: `=`, `==` twice.
    expect(adversarial.labels.filter((text) => text === "==")).toHaveLength(2);
    expect(all.labelCounts[adversarial.labels.indexOf("=")]).toBe(2);
  });

  test("an observation carrying one label twice counts once in that label's facet", () => {
    const twice = runProfileModel(sendTimeRun([
      { partition: 0, labels: [["k", "v"], ["k", "v"]] },
      { partition: 0, labels: [["k", "v"]] },
      { partition: 1, labels: [["k", "w"], ["k", "v"], ["k", "w"]] },
    ]));
    const label = (text: string) => twice.labels.indexOf(text);
    const all = profileListing(twice, NO_FILTER);
    expect(all.labelCounts[label("k=v")]).toBe(3);
    expect(all.labelCounts[label("k=w")]).toBe(1);
    expect([...profileListing(twice, filterWith({ labels: new Set([label("k=v")]) })).listed]).toEqual([0, 1, 2]);
    // The search's admitted observations are counted the same way.
    const searched = profileListing(twice, filterWith({ search: profileSearch(twice, "k=w") }));
    expect([searched.labelCounts[label("k=v")], searched.labelCounts[label("k=w")]]).toEqual([1, 1]);
    // Its labels stay as the engine ordered them, the repeat included.
    expect(twice.observation(0).labels).toHaveLength(2);
  });

  test("heat cells head each column with the label values as the engine wrote them", () => {
    const files = runProfileModel(sendTimeRun([
      { partition: 0, labels: [["file", "report, draft=2.parquet"]] },
      { partition: 0, labels: [["file", "plain.parquet"]] },
      { partition: 1, labels: [["file", "=lead, x=y"]] },
      { partition: 1, labels: [["file", "report, draft=2.parquet"]] },
      { partition: 1, labels: [["file", "a"], ["part", "b=c, d"]] },
    ]));
    const grid = heatGrid(files, files.operatorMetrics(0)[0]!)!;
    expect(grid.columns).toEqual(["report, draft=2.parquet", "plain.parquet", "=lead, x=y", "a, b=c, d"]);
    expect(grid.columnLabels).toEqual([
      "file=report, draft=2.parquet", "file=plain.parquet", "file==lead, x=y", "file=a, part=b=c, d",
    ]);
    expect(grid.cell(1, 0)).toBe(3);
    expect(grid.cell(1, 1)).toBe(-1);
  });
});

describe("the recorded Run", () => {
  test("reads the illustrative fixture whole: nine operators in a chain, every observation listed", () => {
    const fixture = runProfileModel(mockRunMetrics);
    expect(fixture.tree.map((row) => row.depth)).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8]);
    expect(fixture.hottest).toBe(8);
    expect(profileListing(fixture, NO_FILTER).listed).toHaveLength(mockRunMetrics.observations.length);
    // RepartitionExec #5 times its work as repartition_time: no elapsed_compute, no share.
    expect(fixture.share(5)).toBeNull();
  });
});
