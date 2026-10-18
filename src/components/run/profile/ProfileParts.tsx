import { useI18n } from "../../../i18n";
import { cx } from "../../../shared/classNames";
import type { RunEvidenceOperator, RunEvidenceSummary } from "../../../types";
import type { MetricValue } from "../../../workbench/runMetrics";
import { OperatorGlyph } from "../../primitives/Glyphs";
import { WorkbenchIcon } from "../../primitives/WorkbenchIcon";
import { dataFusionPresentationTone } from "../../plan/planModel";
import {
  metricExactLabel,
  metricReading,
  metricValueTitle,
  summaryRecordedNote,
  summaryRuleMark,
  summaryRuleWords,
} from "./metricText";
import { ProfileGrid } from "./ProfileGrid";
import type { ProfileMetric, RunProfileModel } from "./profileModel";
import type { ProfilePageReading } from "./profileState";

/** What the reader picked to read in full: one observation, or one metric's summary and sources. */
export type ProfileReading = ProfilePageReading;

/**
 * One value as Profile reads it (#655 Q5): readable by its type, the exact
 * value and the engine's own display in its hover. Not recorded is muted
 * italics; a Custom metric is the engine's display, marked native only.
 */
export function MetricValueText({ value, nativeDisplay, strong = false }: {
  value: MetricValue;
  nativeDisplay: string;
  strong?: boolean;
}) {
  const { formats, t } = useI18n();
  const reading = metricReading(value, nativeDisplay, formats, t);
  const title = metricValueTitle(value, nativeDisplay, t);
  if (reading.kind === "notRecorded") {
    return <em className="profile-value is-not-recorded" title={title}>{t("plan.metricNotRecorded")}</em>;
  }
  if (reading.kind === "native") {
    return <span className="profile-value is-native" title={t("plan.metricNativeOnly")}><code>{reading.text}</code></span>;
  }
  return <span className={cx("profile-value", strong && "is-strong")} title={title}>{reading.text}</span>;
}

/** A value's exact digits, as the Exact column and the details state them. */
export function MetricExactText({ value }: { value: MetricValue }) {
  const { t } = useI18n();
  return <code className={cx("profile-exact", value.variant === "custom" && "is-native")}>{metricExactLabel(value, t)}</code>;
}

/** An engine summary: the rule it was merged by (Σ, min, max, Σ each, Σ/Σ), then its value. */
export function SummaryValueText({ summary }: { summary: RunEvidenceSummary }) {
  const { formats, t } = useI18n();
  return (
    <span className="profile-summary" title={t("profile.summaryTitle", {
      rule: t(summaryRuleWords(summary)),
      sources: t(summary.sources.length === 1 ? "plan.metricSourcesOne" : "plan.metricSources", { count: formats.number(summary.sources.length) }),
    })}>
      <span className="profile-summary__rule">{t(summaryRuleMark(summary))}</span>
      <MetricValueText value={summary.value} nativeDisplay={summary.nativeDisplay} strong />
    </span>
  );
}

/** "recorded M of N", for a time summary some of whose sources recorded nothing (#655 Q2). */
export function RecordedNote({ summary }: { summary: RunEvidenceSummary }) {
  const { formats, t } = useI18n();
  const note = summaryRecordedNote(summary, formats, t);
  return note === null ? null : <span className="profile-recorded">{note}</span>;
}

/** An operator as Profile names it: its kind's mark, the engine's kind, and its instance number. */
export function OperatorLabel({ operator, strong = false }: { operator: RunEvidenceOperator; strong?: boolean }) {
  return (
    <span className="profile-operator" title={operator.nativeLabel.trimEnd()}>
      <span className={`plan-node-symbol plan-node-tone--${dataFusionPresentationTone(operator.nativeKind)}`} aria-hidden="true">
        <OperatorGlyph />
      </span>
      <span className={cx("profile-operator__kind", strong && "is-strong")}>{operator.nativeKind}</span>
      <span className="profile-operator__id">{`#${operator.instance}`}</span>
    </span>
  );
}

/** A partition as the engine numbered it; none reads as all of the operator's partitions. */
export function PartitionText({ partition }: { partition: number | null }) {
  const { formats, t } = useI18n();
  return <span className="profile-partition">{partition === null ? t("profile.partitionAll") : formats.number(partition)}</span>;
}

/** An observation's labels in the engine's order, as the engine writes them: `outputPartition=3, phase=build`. */
export function labelsText(labels: readonly { readonly name: string; readonly value: string }[]): string {
  return labels.map((label) => `${label.name}=${label.value}`).join(", ");
}

/** An observation's labels, in the engine's order. */
export function LabelsText({ labels }: { labels: readonly { readonly name: string; readonly value: string }[] }) {
  if (labels.length === 0) return <span className="profile-muted" aria-hidden="true">—</span>;
  const text = labelsText(labels);
  return <code className="profile-labels" title={text}>{text}</code>;
}

/** "1 of 2": one of the observations with the same name, partition and labels (#655 Q5). */
export function RepeatMark({ model, position }: { model: RunProfileModel; position: number }) {
  const { formats, t } = useI18n();
  const repeat = model.repeat(position);
  if (repeat.count < 2) return null;
  const params = { rank: formats.number(repeat.rank), count: formats.number(repeat.count) };
  return <span className="profile-repeat" title={t("profile.repeatOfHint", params)}>{t("profile.repeatOf", params)}</span>;
}

/**
 * Everything a reader may need to cite one observation (#655 Q5): its
 * operator instance, its position in that instance's metrics, its partition
 * and ordered labels, its value read, exact and as the engine shows it, its
 * variant, MetricType and category, which repeat it is, and the summary it
 * belongs to.
 */
export function ObservationDetail({ model, position, onShowMetric }: {
  model: RunProfileModel;
  position: number;
  onShowMetric(metric: number): void;
}) {
  const { formats, t } = useI18n();
  const observation = model.observation(position);
  const operator = model.operator(observation.instance);
  const metric = model.metricOf(position);
  const repeat = model.repeat(position);
  return (
    <dl className="profile-detail">
      <dt>{t("profile.fieldOperator")}</dt>
      <dd>{operator ? <OperatorLabel operator={operator} /> : `#${observation.instance}`}</dd>
      <dt>{t("profile.fieldMetric")}</dt>
      <dd><code className="profile-metric">{observation.name}</code></dd>
      <dt>{t("profile.fieldPartition")}</dt>
      <dd><PartitionText partition={observation.partition ?? null} /></dd>
      <dt>{t("profile.fieldLabels")}</dt>
      <dd>{observation.labels.length === 0 ? <span className="profile-muted">{t("profile.noLabels")}</span> : (
        <ol className="profile-detail__labels">
          {observation.labels.map((label, index) => <li key={index}><code>{label.name}={label.value}</code></li>)}
        </ol>
      )}</dd>
      <dt>{t("profile.fieldValue")}</dt>
      <dd><MetricValueText value={observation.value} nativeDisplay={observation.nativeDisplay} strong /></dd>
      <dt>{t("profile.fieldExact")}</dt>
      <dd><MetricExactText value={observation.value} /></dd>
      <dt>{t("profile.fieldEngineShows")}</dt>
      <dd><code className="profile-display">{observation.nativeDisplay}</code></dd>
      <dt>{t("profile.fieldKind")}</dt>
      <dd className="profile-muted">{t("profile.kind", {
        variant: observation.value.variant,
        type: observation.metricType,
        category: observation.category ?? t("profile.noCategory"),
      })}</dd>
      <dt>{t("profile.fieldPosition")}</dt>
      <dd className="profile-muted">{t("profile.position", {
        position: formats.number(observation.position + 1),
        count: formats.number(model.operatorObservations(observation.instance).length),
        instance: formats.number(observation.instance),
      })}</dd>
      {repeat.count > 1 && <>
        <dt>{t("profile.fieldRepeated")}</dt>
        <dd className="profile-muted">{t("profile.repeated", { rank: formats.number(repeat.rank), count: formats.number(repeat.count) })}</dd>
      </>}
      {metric !== null && <>
        <dt>{t("profile.fieldPartOf")}</dt>
        <dd>
          <button type="button" className="profile-link" onClick={() => onShowMetric(metric.id)}>
            {metric.kind === "summary" ? <>
              <SummaryValueText summary={metric.summary} />
              <span>{t(metric.sources.length === 1 ? "profile.partOfOne" : "profile.partOf", {
                metric: metric.name,
                count: formats.number(metric.sources.length),
              })}</span>
            </> : <span>{t("profile.partOfNative", { metric: metric.name })}</span>}
          </button>
        </dd>
      </>}
    </dl>
  );
}

/**
 * One metric back to its observations (#655 Q2): an engine summary with the
 * rule it was merged by, how many of its time sources were recorded, and
 * every observation it merged; a Custom metric with every observation of it,
 * none summed. Each observation reads in full on a click.
 */
export function MetricDetail({ model, metric, onPick }: {
  model: RunProfileModel;
  metric: ProfileMetric;
  onPick(position: number): void;
}) {
  const { formats, t } = useI18n();
  const operator = model.operator(metric.instance);
  return (
    <div className="profile-trace">
      <p className="profile-trace__head">
        <code className="profile-metric">{metric.name}</code>
        {operator && <OperatorLabel operator={operator} />}
        {metric.kind === "summary" && <SummaryValueText summary={metric.summary} />}
      </p>
      {metric.kind === "summary" ? <dl className="profile-detail">
        <dt>{t("profile.fieldRule")}</dt>
        <dd>{t(summaryRuleWords(metric.summary))}</dd>
        <dt>{t("profile.fieldExact")}</dt>
        <dd><MetricExactText value={metric.summary.value} /></dd>
        <dt>{t("profile.fieldEngineShows")}</dt>
        <dd><code className="profile-display">{metric.summary.nativeDisplay}</code></dd>
        {metric.summary.recorded !== undefined && <>
          <dt>{t("profile.fieldRecorded")}</dt>
          <dd>{t("profile.recorded", {
            recorded: formats.number(metric.summary.recorded),
            count: formats.number(metric.summary.sources.length),
          })}</dd>
        </>}
      </dl> : <p className="profile-muted">{t("plan.metricNativeOnly")}</p>}
      <p className="profile-muted">{metric.kind === "native"
        ? t("profile.nativeSources", { count: formats.number(metric.sources.length) })
        : t(metric.sources.length === 1 ? "profile.mergedOne" : "profile.merged", { count: formats.number(metric.sources.length) })}</p>
      <ProfileGrid
        ariaLabel={t("profile.fieldSources")}
        className="profile-grid--trace"
        rows={metric.sources}
        columns={[
          { key: "partition", label: t("profile.columnPartition"), align: "end", render: (position) => <PartitionText partition={model.observation(position).partition ?? null} /> },
          { key: "labels", label: t("profile.columnLabels"), render: (position) => <LabelsText labels={model.observation(position).labels} /> },
          { key: "value", label: t("profile.columnValue"), align: "end", render: (position) => {
            const observation = model.observation(position);
            return <MetricValueText value={observation.value} nativeDisplay={observation.nativeDisplay} />;
          } },
        ]}
        selected={null}
        onPick={onPick}
        windowLabel={(first, last, total) => total === 0 ? t("profile.windowNoObservations")
          : t("profile.windowObservations", { first: formats.number(first), last: formats.number(last), total: formats.number(total) })}
        emptyLabel={t("profile.windowNoObservations")}
      />
    </div>
  );
}

/** The reading a reader picked, beside or under what they picked it from, with its own close. */
export function ReadingDrawer({ model, reading, onRead, onClose, className }: {
  model: RunProfileModel;
  reading: Exclude<ProfileReading, null>;
  onRead(next: ProfileReading): void;
  onClose(): void;
  className: string;
}) {
  const { t } = useI18n();
  const metric = reading.kind === "metric" ? model.metricList[reading.metric] ?? null : null;
  const title = reading.kind === "observation" ? t("profile.detailObservation")
    : metric?.kind === "native" ? t("profile.detailNative") : t("profile.detailSummary");
  return (
    <aside className={cx("profile-drawer", className)} aria-label={t("profile.detailAria")}>
      <header className="profile-drawer__head">
        <strong>{title}</strong>
        <button type="button" className="profile-icon-button" aria-label={t("profile.detailClose")}
          title={t("profile.detailClose")} onClick={onClose}>
          <WorkbenchIcon name="close" />
        </button>
      </header>
      {reading.kind === "observation"
        ? <ObservationDetail model={model} position={reading.position}
          onShowMetric={(id) => onRead({ kind: "metric", metric: id })} />
        : metric !== null && <MetricDetail model={model} metric={metric}
          onPick={(position) => onRead({ kind: "observation", position })} />}
    </aside>
  );
}
