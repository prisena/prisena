import type { Formatters } from "../../../format";
import type { MessageKey } from "../../../i18n";
import type { RatioMergeStrategy, RunEvidenceSummary } from "../../../types";
import { metricExact, metricRecorded, metricUnit, type MetricValue } from "../../../workbench/runMetrics";

type Translate = (key: MessageKey, params?: Record<string, string | number>) => string;

/**
 * How one metric value reads in Profile (#655 Q5): a readable form by its
 * type, through the i18n formatters — rows and counts grouped, bytes and
 * times in a unit, an instant as its time of day, pruning parts and a ratio
 * in words — or that the engine recorded none, or that the engine gives only
 * its native display. The exact digits are `metricExactLabel`'s, beside it.
 */
export type MetricReading =
  | { readonly kind: "value"; readonly text: string }
  | { readonly kind: "notRecorded" }
  | { readonly kind: "native"; readonly text: string };

function whole(formats: Formatters, digits: string): string {
  return formats.wholeNumber(BigInt(digits));
}

export function metricReading(
  value: MetricValue,
  nativeDisplay: string,
  formats: Formatters,
  t: Translate,
): MetricReading {
  if (value.variant === "custom") return { kind: "native", text: nativeDisplay };
  if (!metricRecorded(value)) return { kind: "notRecorded" };
  const exact = metricExact(value);
  switch (exact.kind) {
    case "decimal": {
      const unit = metricUnit(value);
      if (unit === "bytes") return { kind: "value", text: formats.bytes(Number(exact.digits)) };
      if (unit === "nanoseconds") return { kind: "value", text: formats.nanoseconds(BigInt(exact.digits)) };
      return { kind: "value", text: whole(formats, exact.digits) };
    }
    case "timestamp":
      return exact.rfc3339 === null ? { kind: "notRecorded" } : { kind: "value", text: formats.clockTime(exact.rfc3339) };
    case "pruning": {
      const params = {
        matched: whole(formats, exact.matched),
        pruned: whole(formats, exact.pruned),
        fully: whole(formats, exact.fullyMatched),
      };
      return { kind: "value", text: t(exact.fullyMatched === "0" ? "profile.valuePruning" : "profile.valuePruningFully", params) };
    }
    case "ratio": {
      const part = whole(formats, exact.part);
      const total = whole(formats, exact.total);
      if (exact.total === "0") return { kind: "value", text: t("profile.valueRatioNone", { part, total }) };
      // A reading of the engine's two exact parts, never a value of its own.
      const percent = formats.percent(Number(exact.part) / Number(exact.total));
      return { kind: "value", text: exact.displayRawValues ? t("profile.valueRatio", { percent, part, total }) : percent };
    }
    case "native":
      return { kind: "native", text: nativeDisplay };
  }
}

/**
 * A value's exact form for the Exact column, its hover and its details
 * (#655 Q5): the decimal digits as the segment carries them, with their
 * unit for bytes and nanoseconds — a time not recorded reads its exact `0
 * ns` — an instant's RFC 3339 text, a ratio's part and total, the three
 * pruning parts, or that only the native display exists.
 */
export function metricExactLabel(value: MetricValue, t: Translate): string {
  const exact = metricExact(value);
  switch (exact.kind) {
    case "decimal": {
      const unit = metricUnit(value);
      return unit === "bytes" ? `${exact.digits} B` : unit === "nanoseconds" ? `${exact.digits} ns` : exact.digits;
    }
    case "timestamp":
      return exact.rfc3339 ?? t("profile.exactNoTimestamp");
    case "ratio":
      return `${exact.part}/${exact.total}`;
    case "pruning":
      return t("profile.exactPruning", { pruned: exact.pruned, matched: exact.matched, fully: exact.fullyMatched });
    case "native":
      return t("profile.exactNative");
  }
}

/** The hover of a value: its exact form and the engine's own display. */
export function metricValueTitle(value: MetricValue, nativeDisplay: string, t: Translate): string {
  return t("profile.valueTitle", { exact: metricExactLabel(value, t), display: nativeDisplay });
}

/** The engine rule a Metric Summary names (#655 Q2), as its mark and in words. */
const SUMMARY_RULE_MARKS = {
  sum: "plan.metricRuleSum",
  earliest: "plan.metricRuleEarliest",
  latest: "plan.metricRuleLatest",
  pruningSum: "plan.metricRulePruningSum",
  ratio: "plan.metricRuleRatio",
} as const satisfies Record<RunEvidenceSummary["rule"], MessageKey>;

const SUMMARY_RULE_WORDS = {
  sum: "profile.ruleSum",
  earliest: "profile.ruleEarliest",
  latest: "profile.ruleLatest",
  pruningSum: "profile.rulePruningSum",
  ratio: "profile.ruleRatio",
} as const satisfies Record<RunEvidenceSummary["rule"], MessageKey>;

/**
 * A ratio merges by its own strategy (DataFusion 55.1.0 `RatioMergeStrategy`):
 * parts and totals summed, or one of them set — overwritten by each source
 * the Worker merges, in MetricsSet order, so the last one's stands — while
 * the other is summed (`scan_efficiency_ratio` sums its parts and sets its
 * total).
 */
const RATIO_RULE_MARKS = {
  addPartAddTotal: "plan.metricRuleRatio",
  addPartSetTotal: "plan.metricRuleRatioSetTotal",
  setPartAddTotal: "plan.metricRuleRatioSetPart",
} as const satisfies Record<RatioMergeStrategy, MessageKey>;

const RATIO_RULE_WORDS = {
  addPartAddTotal: "profile.ruleRatio",
  addPartSetTotal: "profile.ruleRatioSetTotal",
  setPartAddTotal: "profile.ruleRatioSetPart",
} as const satisfies Record<RatioMergeStrategy, MessageKey>;

/** The mark of the rule one summary was merged by: Σ, min, max, Σ each, or a ratio's own. */
export function summaryRuleMark(summary: RunEvidenceSummary): MessageKey {
  return summary.value.variant === "ratio" ? RATIO_RULE_MARKS[summary.value.mergeStrategy] : SUMMARY_RULE_MARKS[summary.rule];
}

/** The rule one summary was merged by, in words. */
export function summaryRuleWords(summary: RunEvidenceSummary): MessageKey {
  return summary.value.variant === "ratio" ? RATIO_RULE_WORDS[summary.value.mergeStrategy] : SUMMARY_RULE_WORDS[summary.rule];
}

/** An engine summary as one line of text, its rule's mark then its value: "Σ 13.28 ms". */
export function summaryText(summary: RunEvidenceSummary, formats: Formatters, t: Translate): string {
  const reading = metricReading(summary.value, summary.nativeDisplay, formats, t);
  return t("profile.summaryInline", {
    rule: t(summaryRuleMark(summary)),
    value: reading.kind === "notRecorded" ? t("plan.metricNotRecorded") : reading.text,
  });
}

/**
 * "recorded M of N" for a time or timestamp summary some of whose sources the
 * engine did not record (#655 Q2); `null` when every one was recorded or the
 * summary is of another kind.
 */
export function summaryRecordedNote(summary: RunEvidenceSummary, formats: Formatters, t: Translate): string | null {
  if (summary.recorded === undefined || summary.recorded >= summary.sources.length) return null;
  return t("profile.recorded", {
    recorded: formats.number(summary.recorded),
    count: formats.number(summary.sources.length),
  });
}
