import { useI18n } from "../../i18n";
import {
  axisKey,
  buildQuickLookLut,
  formatMetric,
  lutGradient,
  metricWord,
  spanFactor,
  type QuickLookMetric,
  type QuickLookSpan,
} from "./quickLookModel";
import type { QuickLookAccount } from "../../types";

/**
 * The ramp, and the two marks that say how far it reaches (ADR-0087, Phase 8).
 *
 * The ramp's only appearance outside a cell, and it is the ramp itself rather
 * than a sample of it: the same lookup table the fills come from, drawn as a
 * gradient, so the legend and the picture cannot drift.
 *
 * One component because three pictures draw it — the shared matrix, Paimon's
 * bucket matrix and its LSM level margin — and a second implementation of it is
 * how one picture came to print the range as `Range` and another as `Span`
 * (Phase 13). The sentence it is a legend OF lives in the group's accessible
 * name and behind the card's ⓘ, never beside the ramp: what 1× means is
 * guidance, and Phase 11 moved guidance off the flow.
 */
export function QuickLookLegend({
  account,
  metric,
  span,
  lut,
  even,
}: {
  /** Whose words the legend speaks: the two axis kinds and the metric. */
  account: QuickLookAccount;
  metric: QuickLookMetric;
  span: QuickLookSpan;
  lut: ReturnType<typeof buildQuickLookLut>;
  /** The even share this ramp is centred on, or `null` where there is none. */
  even: number | null;
}) {
  const { t, formats } = useI18n();
  const measured = metricWord(metric, account, t);
  return (
    <div
      className="quick-look-legend"
      role="group"
      // The same sentence the ⓘ states, for a reader who never sees the ramp:
      // what 1× is, and what one of it is a share OF.
      aria-label={even === null
        ? t("quickLook.legendAbsent", { metric: measured })
        : t("quickLook.legend", {
            metric: measured,
            even: formatMetric(formats, metric, even),
            row: t(axisKey(account.rowKind)),
            column: t(axisKey(account.columnKind)),
          })}
    >
      <span
        className="quick-look-legend__end"
        title={t("quickLook.legendLow", { factor: formats.number(spanFactor(span)) })}
      >
        {t("quickLook.legendLowMark", { factor: formats.number(spanFactor(span)) })}
      </span>
      <span
        className="quick-look-legend__ramp"
        aria-hidden="true"
        style={{ backgroundImage: lutGradient(lut) }}
      />
      <span
        className="quick-look-legend__end"
        title={t("quickLook.legendHigh", { factor: formats.number(spanFactor(span)) })}
      >
        {t("quickLook.legendHighMark", { factor: formats.number(spanFactor(span)) })}
      </span>
    </div>
  );
}
