import { useDeferredValue, useId, useMemo, useState, type ReactNode } from "react";
import { useI18n } from "../../../i18n";
import { cx } from "../../../shared/classNames";
import type { RunProfileDisclosure } from "../../../types";
import { Popover } from "../../overlays/Popover";
import { WorkbenchIcon } from "../../primitives/WorkbenchIcon";
import {
  LabelsText,
  MetricExactText,
  MetricValueText,
  OperatorLabel,
  PartitionText,
  ReadingDrawer,
  RecordedNote,
  RepeatMark,
  SummaryValueText,
} from "./ProfileParts";
import { ProfileSearchField } from "./ProfileSearchField";
import { ProfileGrid, type ProfileGridColumn } from "./ProfileGrid";
import {
  metricRows,
  metricTableSort,
  profileListing,
  profileSearch,
  sortObservations,
  type ProfileFlag,
  type ProfileSort,
  type ProfileSortKey,
  type RunProfileModel,
} from "./profileModel";
import type { ProfilePageReading, ProfilePageState } from "./profileState";

const FLAGS: readonly { readonly flag: ProfileFlag; readonly label: "profile.flagNotRecorded" | "profile.flagRepeated" | "profile.flagNative" }[] = [
  { flag: "notRecorded", label: "profile.flagNotRecorded" },
  { flag: "repeated", label: "profile.flagRepeated" },
  { flag: "native", label: "profile.flagNative" },
];

/**
 * Profile's Observations (#655 Q4, Q5): one table of every observation of
 * the Run. Folded, one row per metric — its engine summary and how many of
 * its observations are listed ("listed 3 / 12"); after its one toggle,
 * every observation, virtualized, "a–b of N", never paged or capped. A
 * search over operators, metrics, labels and the engine's display, facets
 * with counts and three toggles narrow what is listed, never what a summary
 * covers. Plan order by default; by value, metric or partition on a header.
 */
export function ProfileObservations({ model, disclosure, onDisclosure, page, onPage }: {
  model: RunProfileModel;
  disclosure: RunProfileDisclosure["table"];
  onDisclosure(next: RunProfileDisclosure["table"]): void;
  page: ProfilePageState;
  onPage(next: (current: ProfilePageState) => ProfilePageState): void;
}) {
  const { formats, t } = useI18n();
  const tableId = useId().replaceAll(":", "");
  const deferredQuery = useDeferredValue(page.tableQuery);
  const search = useMemo(() => profileSearch(model, deferredQuery), [model, deferredQuery]);
  const chosen = page.tableMetric === null ? null : model.metricList[page.tableMetric] ?? null;
  const listing = useMemo(() => profileListing(model, {
    search,
    flags: page.flags,
    operators: page.operators,
    names: page.names,
    partitions: page.partitions,
    labels: page.labels,
    metric: chosen?.id ?? null,
  }), [model, search, page.flags, page.operators, page.names, page.partitions, page.labels, chosen]);
  const all = disclosure === "observations";
  const observationRows = useMemo(() => (all ? sortObservations(model, listing.listed, page.sort) : null),
    [all, model, listing, page.sort]);
  const summaryRows = useMemo(() => (all ? null : metricRows(model, listing, page.sort)), [all, model, listing, page.sort]);
  const reading = page.tableReading;
  const read = (next: ProfilePageReading) => onPage((current) => ({ ...current, tableReading: next }));
  // A header asks for the next order after the one its table shows.
  const sortBy = (key: ProfileSortKey, shown: (sort: ProfileSort) => ProfileSort = (sort) => sort) => onPage((current) => {
    const now = shown(current.sort);
    return { ...current, sort: now.key === key ? { key, descending: !now.descending } : { key, descending: key === "value" } };
  });
  const toggle = <K extends "operators" | "names" | "partitions" | "labels">(facet: K, id: number) => onPage((current) => {
    const next = new Set(current[facet]);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    return { ...current, [facet]: next };
  });
  const clear = (facet: "operators" | "names" | "partitions" | "labels") => onPage((current) => ({ ...current, [facet]: new Set<number>() }));
  const filtered = page.tableQuery.trim() !== "" || page.flags.size + page.operators.size + page.names.size
    + page.partitions.size + page.labels.size > 0 || chosen !== null;
  const clearAll = () => onPage((current) => ({
    ...current, tableQuery: "", flags: new Set(), operators: new Set(), names: new Set(),
    partitions: new Set(), labels: new Set(), tableMetric: null,
  }));
  const metricCount = summaryRows?.length ?? null;
  // A narrow toolbar ellipsizes its count; its hover keeps it whole (#659 D2).
  const countTitle = [
    t("profile.listedObservations", { listed: formats.number(listing.listed.length), total: formats.number(model.observationCount) }),
    metricCount === null ? null : t(metricCount === 1 ? "profile.listedMetricsOne" : "profile.listedMetrics", { count: formats.number(metricCount) }),
  ].filter((part) => part !== null).join(" ");
  const operatorColumn: ProfileGridColumn = {
    key: "operator", label: t("profile.columnOperator"), sort: "plan",
    render: (position) => <OperatorLabel operator={model.operator(model.observation(position).instance)!} />,
  };
  const observationColumns: ProfileGridColumn[] = [
    operatorColumn,
    { key: "metric", label: t("profile.columnMetric"), sort: "metric", render: (position) => (
      <span className="profile-cell-metric"><code className="profile-metric">{model.observation(position).name}</code><RepeatMark model={model} position={position} /></span>
    ) },
    { key: "partition", label: t("profile.columnPartition"), sort: "partition", align: "end",
      render: (position) => <PartitionText partition={model.observation(position).partition ?? null} /> },
    { key: "labels", label: t("profile.columnLabels"), render: (position) => <LabelsText labels={model.observation(position).labels} /> },
    { key: "value", label: t("profile.columnValue"), sort: "value", align: "end", render: (position) => {
      const observation = model.observation(position);
      return <MetricValueText value={observation.value} nativeDisplay={observation.nativeDisplay} />;
    } },
    { key: "exact", label: t("profile.columnExact"), align: "end", render: (position) => <MetricExactText value={model.observation(position).value} /> },
    { key: "kind", label: t("profile.columnKind"), render: (position) => {
      const observation = model.observation(position);
      return <span className="profile-muted">{t("profile.kindShort", { variant: observation.value.variant, type: observation.metricType })}</span>;
    } },
  ];
  const metricColumns: ProfileGridColumn[] = [
    { key: "operator", label: t("profile.columnOperator"), sort: "plan",
      render: (id) => <OperatorLabel operator={model.operator(model.metricList[id]!.instance)!} /> },
    { key: "metric", label: t("profile.columnMetric"), sort: "metric",
      render: (id) => <code className="profile-metric">{model.metricList[id]!.name}</code> },
    { key: "summary", label: t("profile.columnSummary"), sort: "value", align: "end", render: (id) => {
      const metric = model.metricList[id]!;
      return metric.kind === "summary"
        ? <span className="profile-cell-summary"><SummaryValueText summary={metric.summary} /><RecordedNote summary={metric.summary} /></span>
        : <span className="profile-native">{t("plan.metricNativeOnly")}</span>;
    } },
    { key: "listed", label: t("profile.columnListed"), align: "end", render: (id) => {
      const metric = model.metricList[id]!;
      const listed = listing.metricListed[id]!;
      const total = metric.sources.length;
      const params = { listed: formats.number(listed), total: formats.number(total) };
      // The row opens every observation of its metric: its chevron says so.
      return <span className="profile-cell-listed">
        {listed === total ? <span className="profile-count">{formats.number(total)}</span>
          : <span className="profile-count is-partial" title={t("profile.listedHint", params)}>{t("profile.listed", params)}</span>}
        <span aria-hidden="true"><WorkbenchIcon name="chevron" /></span>
      </span>;
    } },
  ];
  const windowLabel = (first: number, last: number, total: number) => (all
    ? total === 0 ? t("profile.windowNoObservations")
      : t("profile.windowObservations", { first: formats.number(first), last: formats.number(last), total: formats.number(total) })
    : total === 0 ? t("profile.windowNoMetrics")
      : t("profile.windowMetrics", { first: formats.number(first), last: formats.number(last), total: formats.number(total) }));
  // A metric's row lists its observations under a chip; its summary reads in
  // full from the chip, so nothing covers the list it asked for.
  const openMetric = (id: number) => {
    onDisclosure("observations");
    onPage((current) => ({ ...current, tableMetric: id, tableReading: null }));
  };
  return (
    <section className="profile-observations" aria-label={t("run.partObservations")}>
      <div className="profile-toolbar">
        <div className="segmented-control" role="group" aria-label={t("profile.tableModeAria")}>
          <button type="button" aria-pressed={!all} className={cx(!all && "is-active")}
            onClick={() => { onDisclosure("metrics"); onPage((current) => ({ ...current, tableMetric: null })); }}>
            {t("profile.tableMetrics")}
          </button>
          <button type="button" aria-pressed={all} className={cx(all && "is-active")} onClick={() => onDisclosure("observations")}>
            {t("profile.tableAll")}
          </button>
        </div>
        {all && chosen !== null && <>
          <span className="profile-filter-chip" title={t("profile.metricChip", { metric: chosen.name })}>
            <code>{chosen.name}</code>
            <span className="profile-operator__id">{`#${chosen.instance}`}</span>
            <button type="button" aria-label={t("profile.metricChipRemove", { metric: chosen.name })}
              onClick={() => onPage((current) => ({ ...current, tableMetric: null }))}>
              <WorkbenchIcon name="close" />
            </button>
          </span>
          {chosen.kind === "summary" && (
            <button type="button" className="profile-link" title={t("profile.readSummary", { metric: chosen.name })}
              aria-label={t("profile.readSummary", { metric: chosen.name })} onClick={() => read({ kind: "metric", metric: chosen.id })}>
              <SummaryValueText summary={chosen.summary} />
            </button>
          )}
        </>}
        <ProfileSearchField
          value={page.tableQuery}
          onChange={(tableQuery) => onPage((current) => ({ ...current, tableQuery }))}
          placeholder={t("profile.searchTablePlaceholder")}
          ariaLabel={t("profile.searchTableAria")}
          controls={tableId}
        />
        <span className="profile-spacer" />
        <span className="profile-muted profile-toolbar__count" title={countTitle}>
          {t("profile.listedObservations", { listed: formats.number(listing.listed.length), total: formats.number(model.observationCount) })}
          {metricCount !== null && <> {t(metricCount === 1 ? "profile.listedMetricsOne" : "profile.listedMetrics", { count: formats.number(metricCount) })}</>}
        </span>
      </div>
      <div className="profile-toolbar profile-facets" role="group" aria-label={t("profile.facetsAria")}>
        <FacetMenu label={t("profile.facetOperator")} chosen={page.operators} onToggle={(id) => toggle("operators", id)}
          onClear={() => clear("operators")}
          items={model.tree.filter((row) => !row.repeat).map((row) => {
            const operator = model.operator(row.instance)!;
            return { id: row.instance, text: `${operator.nativeKind} #${row.instance}`, label: <OperatorLabel operator={operator} />,
              count: listing.operatorCounts[row.instance]! };
          })} />
        <FacetMenu label={t("profile.facetMetric")} chosen={page.names} onToggle={(id) => toggle("names", id)}
          onClear={() => clear("names")}
          items={model.names.map((name, id) => ({ id, text: name, label: <code>{name}</code>, count: listing.nameCounts[id]! }))
            .sort((left, right) => left.text.localeCompare(right.text))} />
        <FacetMenu label={t("profile.facetPartition")} chosen={page.partitions} onToggle={(id) => toggle("partitions", id)}
          onClear={() => clear("partitions")}
          items={model.partitions.map((partition, id) => {
            const text = partition === null ? t("profile.partitionAll") : formats.number(partition);
            return { id, text, label: <span className="profile-partition">{text}</span>, count: listing.partitionCounts[id]! };
          })} />
        <FacetMenu label={t("profile.facetLabel")} chosen={page.labels} onToggle={(id) => toggle("labels", id)}
          onClear={() => clear("labels")}
          items={model.labels.map((label, id) => ({ id, text: label, label: <code>{label}</code>, count: listing.labelCounts[id]! }))} />
        <span className="profile-divider" aria-hidden="true" />
        <div className="profile-flags" role="group" aria-label={t("profile.flagsAria")}>
          {FLAGS.map(({ flag, label }) => {
            const on = page.flags.has(flag);
            return (
              <button key={flag} type="button" className={cx("control-button profile-toggle", on && "is-on")} aria-pressed={on}
                disabled={model.flagCounts[flag] === 0 && !on}
                onClick={() => onPage((current) => {
                  const flags = new Set(current.flags);
                  if (flags.has(flag)) flags.delete(flag);
                  else flags.add(flag);
                  return { ...current, flags };
                })}>
                <span>{t(label)}</span>
                <span className="profile-count">{formats.number(model.flagCounts[flag])}</span>
              </button>
            );
          })}
        </div>
        <span className="profile-spacer" />
        {filtered && <button type="button" className="profile-link" onClick={clearAll}>{t("profile.clearAll")}</button>}
      </div>
      <div className={cx("profile-observations__body", reading !== null && "has-reading")} id={tableId}>
        {/* Each list is its own grid: no scroll offset or active row carries from one to the other. */}
        {observationRows !== null ? (
          <ProfileGrid
            key="observations"
            ariaLabel={t("profile.tableAria")}
            className="profile-grid--observations"
            rows={observationRows}
            columns={observationColumns}
            sort={page.sort}
            onSort={sortBy}
            selected={reading?.kind === "observation" ? reading.position : null}
            onPick={(position) => read({ kind: "observation", position })}
            windowLabel={windowLabel}
            emptyLabel={t("profile.noMatch")}
          />
        ) : (
          <ProfileGrid
            key="metrics"
            ariaLabel={t("profile.metricTableAria")}
            className="profile-grid--metrics"
            rowHeight={30}
            rows={summaryRows ?? new Int32Array(0)}
            columns={metricColumns}
            sort={metricTableSort(page.sort)}
            onSort={(key) => sortBy(key, metricTableSort)}
            selected={reading?.kind === "metric" ? reading.metric : null}
            onPick={openMetric}
            windowLabel={windowLabel}
            emptyLabel={t("profile.noMatch")}
          />
        )}
        {reading !== null && (
          <ReadingDrawer className="profile-drawer--table" model={model} reading={reading} onRead={read} onClose={() => read(null)} />
        )}
      </div>
    </section>
  );
}

/** One facet's menu: each value with how many admitted observations carry it; any number chosen. */
function FacetMenu({ label, items, chosen, onToggle, onClear }: {
  label: string;
  items: readonly { readonly id: number; readonly text: string; readonly label: ReactNode; readonly count: number }[];
  chosen: ReadonlySet<number>;
  onToggle(id: number): void;
  onClear(): void;
}) {
  const { formats, t } = useI18n();
  const [open, setOpen] = useState(false);
  const single = chosen.size === 1 ? items.find((item) => chosen.has(item.id)) ?? null : null;
  const value = chosen.size === 0 ? t("profile.facetAll", { count: formats.number(items.length) })
    : single !== null ? single.text : t("profile.facetChosen", { count: formats.number(chosen.size) });
  return (
    <Popover
      open={open}
      onOpenChange={setOpen}
      side="bottom"
      align="start"
      contentClassName="profile-facet-menu"
      ariaLabel={t("profile.facetAria", { facet: label })}
      trigger={
        <button type="button" className={cx("control-button profile-facet", chosen.size > 0 && "is-set")} aria-haspopup="dialog"
          aria-expanded={open}>
          <span className="profile-muted">{label}</span>
          <span className="profile-facet__value">{value}</span>
          <WorkbenchIcon name="chevronDown" />
        </button>
      }
    >
      <div className="profile-facet-menu__head">
        <span>{label}</span>
        {chosen.size > 0 && <button type="button" className="profile-link" onClick={onClear}>{t("profile.facetClear")}</button>}
      </div>
      <div className="profile-facet-menu__list">
        {items.map((item) => (
          <label key={item.id} className={cx("profile-facet-menu__item", item.count === 0 && "is-empty")}>
            <input type="checkbox" checked={chosen.has(item.id)} onChange={() => onToggle(item.id)}
              aria-label={t("profile.facetOption", { label: item.text, count: formats.number(item.count) })} />
            <span className="profile-facet-menu__label">{item.label}</span>
            <span className="profile-count">{formats.number(item.count)}</span>
          </label>
        ))}
      </div>
    </Popover>
  );
}
