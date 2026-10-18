import { describe, expect, test } from "bun:test";
import { createFormatters } from "../src/format";
import { interpolate, messages, type MessageKey } from "../src/i18n";
import {
  metricExactLabel,
  metricReading,
  metricValueTitle,
  summaryRecordedNote,
  summaryRuleMark,
  summaryRuleWords,
} from "../src/components/run/profile/metricText";
import type { RatioMergeStrategy } from "../src/types";
import type { MetricValue } from "../src/workbench/runMetrics";
import { planObservation, planSummary } from "./planEvidenceFixtures";

/**
 * How one value reads in Profile (#655 Q5; #656 scenarios 13, 19, 25): a
 * readable form by type through the i18n formatters, the exact digits beside
 * it, not recorded as such with its exact 0, a Custom metric as the engine's
 * display only.
 */

const formats = createFormatters("en");
const t = (key: MessageKey, params?: Record<string, string | number>) => interpolate(messages[key], params);
const read = (value: MetricValue, display = "engine display") => metricReading(value, display, formats, t);

describe("a value's reading", () => {
  test.each<[MetricValue, string]>([
    [{ variant: "outputRows", count: "18446744073709551615" }, "18,446,744,073,709,551,615"],
    [{ variant: "count", count: "1200" }, "1,200"],
    [{ variant: "gauge", gauge: "7" }, "7"],
    [{ variant: "outputBytes", count: "2991968" }, "2.85 MiB"],
    [{ variant: "spilledBytes", count: "0" }, "0 B"],
    [{ variant: "peakMemoryUsage", gauge: "1024" }, "1.00 KiB"],
    [{ variant: "time", nanos: "83" }, "83 ns"],
    [{ variant: "elapsedCompute", nanos: "943042" }, "943.04 µs"],
    [{ variant: "elapsedCompute", nanos: "7988668" }, "7.99 ms"],
    [{ variant: "time", nanos: "1370000000" }, "1.37 s"],
    [{ variant: "pruningMetrics", pruned: "2", matched: "12", fullyMatched: "0" }, "12 matched · 2 pruned"],
    [{ variant: "pruningMetrics", pruned: "0", matched: "3", fullyMatched: "1" }, "3 matched · 0 pruned · 1 fully matched"],
    [{ variant: "ratio", part: "1", total: "3", mergeStrategy: "addPartAddTotal", displayRawValues: true }, "33.3% (1/3)"],
    [{ variant: "ratio", part: "1", total: "3", mergeStrategy: "addPartAddTotal", displayRawValues: false }, "33.3%"],
    [{ variant: "ratio", part: "0", total: "0", mergeStrategy: "addPartSetTotal", displayRawValues: true }, "n/a (0/0)"],
  ])("%o reads %s", (value, text) => {
    expect(read(value)).toEqual({ kind: "value", text });
  });

  test("an instant reads its time of day to the millisecond; its exact text keeps every digit", () => {
    const value: MetricValue = { variant: "endTimestamp", timestamp: "2026-10-17T17:25:29.054052000Z" };
    const reading = read(value);
    expect(reading.kind).toBe("value");
    expect(reading.kind === "value" && reading.text).toMatch(/^\d{2}:\d{2}:29\.054$/u);
    expect(metricExactLabel(value, t)).toBe("2026-10-17T17:25:29.054052000Z");
  });

  test("a Time of zero and a null timestamp read not recorded; their exact value stays", () => {
    expect(read({ variant: "elapsedCompute", nanos: "0" })).toEqual({ kind: "notRecorded" });
    expect(metricExactLabel({ variant: "elapsedCompute", nanos: "0" }, t)).toBe("0 ns");
    expect(read({ variant: "startTimestamp", timestamp: null })).toEqual({ kind: "notRecorded" });
    expect(metricExactLabel({ variant: "startTimestamp", timestamp: null }, t)).toBe("none");
    expect(metricValueTitle({ variant: "time", nanos: "0" }, "NOT RECORDED", t)).toBe("0 ns · engine shows NOT RECORDED");
  });

  test("a Custom metric is its native display only", () => {
    expect(read({ variant: "custom" }, "Ready(probe)")).toEqual({ kind: "native", text: "Ready(probe)" });
    expect(metricExactLabel({ variant: "custom" }, t)).toBe("native display only");
  });

  test("exact digits are the segment's own, beyond 2^53 too", () => {
    expect(metricExactLabel({ variant: "outputRows", count: "9007199254740993" }, t)).toBe("9007199254740993");
    expect(metricExactLabel({ variant: "outputBytes", count: "2991968" }, t)).toBe("2991968 B");
    expect(metricExactLabel({ variant: "ratio", part: "1", total: "3", mergeStrategy: "addPartAddTotal", displayRawValues: true }, t)).toBe("1/3");
    expect(metricExactLabel({ variant: "pruningMetrics", pruned: "2", matched: "12", fullyMatched: "0" }, t))
      .toBe("pruned 2 · matched 12 · fully matched 0");
  });
});

describe("a time summary's recorded count (#655 Q2)", () => {
  test("says recorded M of N only when some source recorded nothing", () => {
    const sources = [0, 1, 2].map((position) => planObservation({
      instance: 0, position, name: "elapsed_compute", value: { variant: "elapsedCompute", nanos: position === 0 ? "0" : "5" },
    }));
    expect(summaryRecordedNote(planSummary(sources[0]!, sources, { variant: "elapsedCompute", nanos: "11" }), formats, t))
      .toBe("recorded 2 of 3");
    expect(summaryRecordedNote(planSummary(sources[1]!, sources.slice(1), { variant: "elapsedCompute", nanos: "10" }), formats, t))
      .toBeNull();
    const counts = sources.map((source) => ({ ...source, name: "output_rows", value: { variant: "outputRows" as const, count: "1" } }));
    expect(summaryRecordedNote(planSummary(counts[0]!, counts, { variant: "outputRows", count: "3" }), formats, t)).toBeNull();
  });
});

describe("the rule a summary was merged by (#655 Q2)", () => {
  test("a ratio states its own merge strategy, as DataFusion 55.1.0 merges it; every other summary its rule", () => {
    const ratio = (mergeStrategy: RatioMergeStrategy) => {
      const source = planObservation({ instance: 0, position: 0, name: "scan_efficiency_ratio",
        value: { variant: "ratio", part: "1", total: "2", mergeStrategy, displayRawValues: true } });
      return planSummary(source, [source]);
    };
    expect((["addPartAddTotal", "addPartSetTotal", "setPartAddTotal"] as const).map((strategy) => [
      t(summaryRuleMark(ratio(strategy))), t(summaryRuleWords(ratio(strategy))),
    ])).toEqual([
      ["Σ/Σ", "parts and totals each summed by the engine, then divided"],
      ["Σ/set", "parts summed by the engine over the total it set from the last observation merged, then divided"],
      ["set/Σ", "the part the engine set from the last observation merged over totals it summed, then divided"],
    ]);
    const rows = planObservation({ instance: 0, position: 0, name: "output_rows", value: { variant: "outputRows", count: "3" } });
    expect([t(summaryRuleMark(planSummary(rows, [rows]))), t(summaryRuleWords(planSummary(rows, [rows])))]).toEqual(["Σ", "summed by the engine"]);
  });
});

describe("the formatters the readings use", () => {
  test("a share never reads 0% while it is above zero", () => {
    expect(formats.percent(0.852)).toBe("85.2%");
    expect(formats.percent(0.0001)).toBe("<0.1%");
    expect(formats.percent(0)).toBe("0%");
    expect(formats.nanoseconds(999n)).toBe("999 ns");
    expect(formats.nanoseconds(1000n)).toBe("1.00 µs");
  });
});
