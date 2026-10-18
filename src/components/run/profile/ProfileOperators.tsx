import {
  useDeferredValue,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { useI18n } from "../../../i18n";
import { cx } from "../../../shared/classNames";
import type { RunProfileDisclosure } from "../../../types";
import { metricQuantity } from "../../../workbench/runMetrics";
import { OperatorGlyph } from "../../primitives/Glyphs";
import { WorkbenchIcon } from "../../primitives/WorkbenchIcon";
import { dataFusionPresentationTone } from "../../plan/planModel";
import {
  LabelsText,
  labelsText,
  MetricExactText,
  MetricValueText,
  OperatorLabel,
  PartitionText,
  ReadingDrawer,
  RecordedNote,
  RepeatMark,
  SummaryValueText,
} from "./ProfileParts";
import { summaryText } from "./metricText";
import { ProfileSearchField } from "./ProfileSearchField";
import { ProfileGrid, nextRowIndex, useScrollView, useVirtualWindow } from "./ProfileGrid";
import { axisGeometry, revealScrollTop, rowTop, virtualRows } from "./virtualWindow";
import {
  heatGrid,
  inspectorObservations,
  metricLabelNames,
  metricLabelling,
  observationNotRecorded,
  operatorMatches,
  partitionStrip,
  profileSearch,
  type ProfileHeatGrid,
  type ProfileMetric,
  type ProfileSearch,
  type ProfileStrip,
  type ProfileTreeRow,
  type RunProfileModel,
} from "./profileModel";
import type { ProfilePageReading, ProfilePageState } from "./profileState";

const TREE_ROW_HEIGHT = 44;

/**
 * Profile's Operators (#655 Q1, Q7): the executed tree with each operator's
 * share of the Run's summed engine `elapsed_compute` summaries and its rows,
 * in plan order or by that share, the hottest operator chosen on open; a
 * search marks the operators with a match and dims the rest, never changing
 * the tree. Beside it (under it below 760px, D5) the inspector reads the
 * chosen operator: one line per metric — its engine summary with its rule
 * and a strip of one real observation per partition — or, after its one
 * toggle, all of its observations, a labelled metric as heat cells.
 */
export function ProfileOperators({
  model, selected, onSelect, onShowInPlan, drawn, disclosure, onDisclosure, page, onPage,
}: {
  model: RunProfileModel;
  /** The operator the inspector reads. */
  selected: number;
  onSelect(instance: number): void;
  /** Show the operator in Plan, the same instance selected; `null` without an Executed phase. */
  onShowInPlan: ((instance: number) => void) | null;
  /** Whether the Executed phase's Map draws an instance. */
  drawn(instance: number): boolean;
  disclosure: RunProfileDisclosure["inspector"];
  onDisclosure(next: RunProfileDisclosure["inspector"]): void;
  page: ProfilePageState;
  onPage(next: (current: ProfilePageState) => ProfilePageState): void;
}) {
  const { formats, t } = useI18n();
  const treeId = useId().replaceAll(":", "");
  const deferredQuery = useDeferredValue(page.operatorQuery);
  const search = useMemo(() => profileSearch(model, deferredQuery), [model, deferredQuery]);
  const rows = useMemo<readonly ProfileTreeRow[]>(() => (page.layout === "plan" ? model.tree
    : model.timeOrder.map((instance) => ({ instance, depth: 0, repeat: false }))), [model, page.layout]);
  const frame = useVirtualWindow(rows.length, TREE_ROW_HEIGHT);
  // The row the keyboard stands on: an operator listed under two parents has
  // two rows, and moving onto its second one must not jump back to its first.
  const [cursor, setCursor] = useState<number | null>(null);
  const selectedRow = cursor !== null && rows[cursor]?.instance === selected ? cursor
    : rows.findIndex((row) => row.instance === selected && !row.repeat);
  // An operator chosen elsewhere (Plan's "See all in Profile") is brought into view.
  useEffect(() => { if (selectedRow >= 0) frame.reveal(selectedRow); }, [selectedRow, frame.reveal]);
  const choose = (instance: number) => {
    if (instance === selected) return;
    onSelect(instance);
    onPage((current) => ({ ...current, inspectorMetric: null, inspectorReading: null }));
  };
  const onTreeKey = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (event.target !== event.currentTarget) return;
    const next = nextRowIndex(selectedRow, event.key, rows.length, frame.pageSize);
    if (next === null) return;
    event.preventDefault();
    setCursor(next);
    choose(rows[next]!.instance);
    frame.reveal(next);
  };
  const visible: { row: ProfileTreeRow; index: number }[] = [];
  for (let index = frame.start; index < frame.end; index += 1) visible.push({ row: rows[index]!, index });
  const operator = model.operator(selected);
  return (
    <div className="profile-operators">
      <section className="profile-operators__tree" aria-label={t("profile.operatorsAria")}>
        <div className="profile-toolbar">
          <div className="segmented-control" role="group" aria-label={t("profile.layoutAria")}>
            {(["plan", "time"] as const).map((layout) => (
              <button key={layout} type="button" aria-pressed={page.layout === layout}
                className={cx(page.layout === layout && "is-active")}
                onClick={() => onPage((current) => ({ ...current, layout }))}>
                {t(layout === "plan" ? "profile.layoutPlan" : "profile.layoutTime")}
              </button>
            ))}
          </div>
          <ProfileSearchField
            value={page.operatorQuery}
            onChange={(operatorQuery) => onPage((current) => ({ ...current, operatorQuery }))}
            placeholder={t("profile.searchOperatorsPlaceholder")}
            ariaLabel={t("profile.searchOperatorsAria")}
            controls={treeId}
          />
        </div>
        <div
          ref={frame.ref}
          id={treeId}
          className="profile-tree"
          role="tree"
          aria-label={t("profile.treeAria")}
          aria-activedescendant={selectedRow >= frame.start && selectedRow < frame.end ? `${treeId}-row-${selectedRow}` : undefined}
          tabIndex={0}
          onKeyDown={onTreeKey}
        >
          <div className="profile-tree__body" style={{ height: frame.bodyHeight }}>
            {visible.map(({ row, index }) => (
              <TreeRow key={`${row.instance}:${index}`} id={`${treeId}-row-${index}`} model={model} row={row}
                top={frame.top(index)} selected={row.instance === selected} search={search} drawn={drawn(row.instance)}
                onSelect={() => { setCursor(index); choose(row.instance); }} />
            ))}
          </div>
        </div>
        <TreeFoot model={model} search={search} />
      </section>
      {operator && (
        <Inspector model={model} instance={selected} onShowInPlan={onShowInPlan}
          disclosure={disclosure} onDisclosure={onDisclosure} page={page} onPage={onPage} />
      )}
    </div>
  );
}

/**
 * The tree's foot: how many operators, then what their share is of — or how
 * many a search matched. Narrow, what the share is of gives way whole and
 * the count ellipsizes last; the foot's title always holds all of it.
 */
function TreeFoot({ model, search }: { model: RunProfileModel; search: ProfileSearch | null }) {
  const { formats, t } = useI18n();
  const count = formats.number(model.operatorCount);
  if (search !== null) {
    const matches = t("profile.treeFootMatches", { count: formats.number(search.operatorMatches), total: count });
    return <div className="profile-foot" title={matches}><span>{matches}</span></div>;
  }
  const one = model.operatorCount === 1;
  return (
    <div className="profile-foot" title={t(one ? "profile.treeFootOne" : "profile.treeFoot", { count })}>
      <span>{t(one ? "profile.treeFootCountOne" : "profile.treeFootCount", { count })}</span>
      <span>{t("profile.treeFootShare")}</span>
    </div>
  );
}

/** One operator on the tree: its kind, its share of time and summed time, its rows and its marks. */
function TreeRow({ id, model, row, top, selected, search, drawn, onSelect }: {
  id: string;
  model: RunProfileModel;
  row: ProfileTreeRow;
  /** Where the row is laid out in the tree's body. */
  top: number;
  selected: boolean;
  search: ProfileSearch | null;
  drawn: boolean;
  onSelect(): void;
}) {
  const { formats, t } = useI18n();
  const operator = model.operator(row.instance)!;
  const share = model.share(row.instance);
  const elapsed = model.elapsed(row.instance);
  const outputRows = model.outputRows(row.instance);
  const rowsCount = outputRows ? metricQuantity(outputRows.value) : null;
  const match = search !== null && operatorMatches(search, row.instance);
  const dimmed = search !== null && !match;
  const repeats = model.operatorRepeats(row.instance);
  const natives = model.operatorNatives(row.instance);
  const shareWords = share === null ? t("profile.shareNone") : t("profile.treeItemShare", { share: formats.percent(share) });
  return (
    <div
      id={id}
      className={cx("profile-tree__row", `plan-node-tone--${dataFusionPresentationTone(operator.nativeKind)}`,
        selected && "is-selected", dimmed && "is-dimmed", match && "is-match", row.repeat && "is-repeat")}
      role="treeitem"
      aria-level={row.depth + 1}
      aria-selected={selected}
      style={{ height: TREE_ROW_HEIGHT, transform: `translateY(${top}px)` }}
      title={operator.nativeLabel.trimEnd()}
      onClick={onSelect}
    >
      <span className="profile-tree__indent" style={{ width: Math.min(row.depth, 16) * 14 }} aria-hidden="true" />
      <span className="plan-node-symbol" aria-hidden="true"><OperatorGlyph /></span>
      <span className="profile-tree__label">
        {/* Narrow, the id and the repeat mark give way whole after the name ellipsizes. */}
        <span className="profile-tree__kind"
          title={[`${operator.nativeKind} #${operator.instance}`, row.repeat ? t("profile.treeRepeat") : null]
            .filter((part) => part !== null).join(" · ")}>
          <span className="profile-tree__name">{operator.nativeKind}</span>
          <span className="profile-operator__id">{`#${operator.instance}`}</span>
          {row.repeat && <span className="profile-chip" title={t("profile.treeRepeatHint")}>{t("profile.treeRepeat")}</span>}
        </span>
        {/* Narrow, the rows give way, then the summed time; the share stays (#656 scenario 37). */}
        <span className="profile-tree__reading" title={[
          shareWords,
          elapsed ? t("profile.treeElapsed", { summary: summaryText(elapsed, formats, t) }) : null,
          rowsCount !== null ? t("profile.rows", { rows: formats.wholeNumber(rowsCount) }) : null,
        ].filter((part) => part !== null).join(" ")}>
          <span className="profile-tree__share">
            <span className="profile-share" aria-hidden="true">
              <span style={{ width: `${share === null ? 0 : Math.max(share > 0 ? 1.5 : 0, Math.min(100, share * 100))}%` }} />
            </span>
            <span className="profile-share__text" title={shareWords}>{share === null ? "—" : formats.percent(share)}</span>
          </span>
          {elapsed && <SummaryValueText summary={elapsed} />}
          {rowsCount !== null && <span className="profile-muted">{t("profile.rows", { rows: formats.wholeNumber(rowsCount) })}</span>}
        </span>
      </span>
      <span className="profile-chips">
        {!drawn && <span className="profile-chip is-coverage" title={t("profile.chipNotDrawnHint")}>{t("profile.chipNotDrawn")}</span>}
        {operator.implicit && <span className="profile-chip" title={t("plan.profileImplicitOperator")}>{t("profile.chipImplicit")}</span>}
        {repeats > 0 && <span className="profile-chip" title={t("profile.chipRepeatedHint")}>{t("profile.chipRepeated", { count: formats.number(repeats) })}</span>}
        {natives > 0 && <span className="profile-chip" title={t("profile.chipNativeHint")}>{t("profile.chipNative", { count: formats.number(natives) })}</span>}
      </span>
    </div>
  );
}

/** The chosen operator, read through its metrics, and every observation after its one toggle. */
function Inspector({ model, instance, onShowInPlan, disclosure, onDisclosure, page, onPage }: {
  model: RunProfileModel;
  instance: number;
  onShowInPlan: ((instance: number) => void) | null;
  disclosure: RunProfileDisclosure["inspector"];
  onDisclosure(next: RunProfileDisclosure["inspector"]): void;
  page: ProfilePageState;
  onPage(next: (current: ProfilePageState) => ProfilePageState): void;
}) {
  const { formats, t } = useI18n();
  const operator = model.operator(instance)!;
  const metrics = model.operatorMetrics(instance);
  const observations = model.operatorObservations(instance);
  const chosen = page.inspectorMetric === null ? null : model.metricList[page.inspectorMetric] ?? null;
  const chip = chosen !== null && chosen.instance === instance ? chosen : null;
  const reading = belongsTo(model, page.inspectorReading, instance) ? page.inspectorReading : null;
  const read = (next: ProfilePageReading) => onPage((current) => ({ ...current, inspectorReading: next }));
  // A metric's name lists its observations under a chip, its heat cells first;
  // its summary reads in full only when asked, so nothing covers them.
  const open = (metric: ProfileMetric) => {
    onDisclosure("observations");
    onPage((current) => ({ ...current, inspectorMetric: metric.id, inspectorReading: null }));
  };
  const partitions = BigInt(operator.outputPartitions);
  return (
    <section className="profile-inspector" aria-label={t("profile.inspectorAria", { operator: operator.nativeKind, instance: formats.number(instance) })}>
      <header className="profile-inspector__head">
        <OperatorLabel operator={operator} strong />
        <span className="profile-spacer" />
        {onShowInPlan && (
          <button type="button" className="control-button" onClick={() => onShowInPlan(instance)}>{t("plan.showInPlan")}</button>
        )}
      </header>
      {/* A narrow page folds it to one line: focus unfolds its scrolling block, its hover holds it whole. */}
      <code className="profile-inspector__label" tabIndex={0} title={operator.nativeLabel.trimEnd()}>{operator.nativeLabel.trimEnd()}</code>
      {operator.implicit && <p className="profile-inspector__note">{t("plan.profileImplicitOperator")}</p>}
      <div className="profile-inspector__bar">
        <div className="segmented-control" role="group" aria-label={t("profile.inspectorToggleAria")}>
          <button type="button" aria-pressed={disclosure === "metrics"} className={cx(disclosure === "metrics" && "is-active")}
            disabled={observations.length === 0}
            onClick={() => { onDisclosure("metrics"); onPage((current) => ({ ...current, inspectorMetric: null })); }}>
            {t(metrics.length === 1 ? "profile.inspectorMetricsOne" : "profile.inspectorMetrics", { count: formats.number(metrics.length) })}
          </button>
          <button type="button" aria-pressed={disclosure === "observations"} className={cx(disclosure === "observations" && "is-active")}
            disabled={observations.length === 0}
            onClick={() => onDisclosure("observations")}>
            {t(observations.length === 1 ? "profile.inspectorAllOne" : "profile.inspectorAll", { count: formats.number(observations.length) })}
          </button>
        </div>
        {disclosure === "observations" && chip !== null && <>
          <span className="profile-filter-chip" title={t("profile.metricChip", { metric: chip.name })}>
            <code>{chip.name}</code>
            <button type="button" aria-label={t("profile.metricChipRemove", { metric: chip.name })}
              onClick={() => onPage((current) => ({ ...current, inspectorMetric: null }))}>
              <WorkbenchIcon name="close" />
            </button>
          </span>
          {chip.kind === "summary" && (
            <button type="button" className="profile-link" title={t("profile.readSummary", { metric: chip.name })}
              aria-label={t("profile.readSummary", { metric: chip.name })} onClick={() => read({ kind: "metric", metric: chip.id })}>
              <SummaryValueText summary={chip.summary} />
            </button>
          )}
        </>}
        <span className="profile-spacer" />
        <span className="profile-muted">{t(partitions === 1n ? "profile.partitionsOne" : "profile.partitions", { count: formats.wholeNumber(partitions) })}</span>
      </div>
      <div className="profile-inspector__body">
        {observations.length === 0 ? (
          <p className="profile-empty">{t(operator.metrics === "notExposed" ? "plan.profileMetricsNotExposed" : "profile.noObservations")}</p>
        ) : disclosure === "metrics" ? (
          <ul className="profile-metric-lines">
            {metrics.map((metric) => (
              <MetricLine key={metric.id} model={model} metric={metric} reading={reading}
                onOpen={() => open(metric)} onRead={read} />
            ))}
          </ul>
        ) : (
          <InspectorAll model={model} instance={instance} metric={chip} byValue={page.inspectorByValue}
            onByValue={(inspectorByValue) => onPage((current) => ({ ...current, inspectorByValue }))}
            reading={reading} onRead={read} />
        )}
      </div>
      {reading !== null && (
        <ReadingDrawer className="profile-drawer--inspector" model={model} reading={reading} onRead={read}
          onClose={() => read(null)} />
      )}
    </section>
  );
}

/** Whether a reading belongs to one operator: its observation's, or its metric's. */
function belongsTo(model: RunProfileModel, reading: ProfilePageReading, instance: number): boolean {
  if (reading === null) return false;
  if (reading.kind === "observation") return model.observation(reading.position)?.instance === instance;
  return model.metricList[reading.metric]?.instance === instance;
}

/** One metric of the chosen operator: its engine summary, then one real observation per partition. */
function MetricLine({ model, metric, reading, onOpen, onRead }: {
  model: RunProfileModel;
  metric: ProfileMetric;
  reading: ProfilePageReading;
  onOpen(): void;
  onRead(next: ProfilePageReading): void;
}) {
  const { formats, t } = useI18n();
  const strip = partitionStrip(model, metric);
  const labelling = metricLabelling(model, metric);
  const picked = reading?.kind === "observation" ? reading.position : null;
  return (
    <li className={cx("profile-metric-line", reading?.kind === "metric" && reading.metric === metric.id && "is-picked")}>
      <div className="profile-metric-line__head">
        <button type="button" className="profile-link profile-metric-line__name" title={t("profile.openMetric", { metric: metric.name })}
          aria-label={t("profile.openMetric", { metric: metric.name })} onClick={onOpen}>
          <code className="profile-metric">{metric.name}</code>
        </button>
        {metric.kind === "summary" ? <>
          <button type="button" className="profile-link" onClick={() => onRead({ kind: "metric", metric: metric.id })}>
            <SummaryValueText summary={metric.summary} />
          </button>
          <RecordedNote summary={metric.summary} />
        </> : <span className="profile-native">{t("plan.metricNativeOnly")}</span>}
        <span className="profile-spacer" />
        {strip?.allZero && <span className="profile-muted">{t("profile.allZero")}</span>}
        <span className="profile-muted">
          {labelling.labelled
            ? t("profile.observationsLabelled", { count: formats.number(metric.sources.length), values: formats.number(labelling.labelValues) })
            : t("profile.observationsShort", { count: formats.number(metric.sources.length) })}
        </span>
        {metric.kind === "native" && (
          <button type="button" className="profile-link" onClick={onOpen}>
            {t("profile.readAll", { count: formats.number(metric.sources.length) })}
          </button>
        )}
      </div>
      {strip !== null && !strip.allZero && (
        <PartitionStrip model={model} metric={metric} strip={strip} picked={picked}
          onPick={(position) => onRead({ kind: "observation", position })} />
      )}
    </li>
  );
}

/** The cells of one metric, one per partition, the highest marked; one tab stop, arrow keys between cells. */
function PartitionStrip({ model, metric, strip, picked, onPick }: {
  model: RunProfileModel;
  metric: ProfileMetric;
  strip: ProfileStrip;
  picked: number | null;
  onPick(position: number): void;
}) {
  const { formats, t } = useI18n();
  const id = useId().replaceAll(":", "");
  const [active, setActive] = useState(0);
  const operator = model.operator(metric.instance)!;
  // A cell names its observation whole: its partition and, for a labelled metric, its labels (#655 D2).
  const cellLabel = (position: number) => {
    const observation = model.observation(position);
    return cellText(t, formats, observation.partition ?? null, labelsText(observation.labels), observation.nativeDisplay);
  };
  const onKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    let next: number | null = null;
    if (event.key === "ArrowRight") next = Math.min(strip.cells.length - 1, active + 1);
    if (event.key === "ArrowLeft") next = Math.max(0, active - 1);
    if (event.key === "Home") next = 0;
    if (event.key === "End") next = strip.cells.length - 1;
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      onPick(strip.cells[active]!.observation);
      return;
    }
    if (next === null) return;
    event.preventDefault();
    setActive(next);
  };
  return (
    <div className="profile-strip-row">
      <div
        className={cx("profile-strip", `plan-node-tone--${dataFusionPresentationTone(operator.nativeKind)}`)}
        role="listbox"
        aria-orientation="horizontal"
        aria-label={t(strip.labelled ? "profile.stripAriaLabelled" : "profile.stripAria", { metric: metric.name })}
        aria-activedescendant={`${id}-${active}`}
        tabIndex={0}
        onKeyDown={onKeyDown}
        style={{ gridTemplateColumns: `repeat(${strip.cells.length}, minmax(3px, 1fr))` }}
      >
        {strip.cells.map((cell, index) => (
          <span
            key={index}
            id={`${id}-${index}`}
            role="option"
            aria-selected={cell.observation === picked}
            aria-label={cell.observation === strip.highest
              ? t("profile.cellHighest", { cell: cellLabel(cell.observation) })
              : cellLabel(cell.observation)}
            title={cellLabel(cell.observation)}
            className={cx("profile-strip__cell", !cell.recorded && "is-not-recorded",
              cell.observation === strip.highest && "is-highest", cell.observation === picked && "is-picked",
              index === active && "is-active")}
            style={shade(cell.recorded ? cell.strength : null)}
            onClick={() => { setActive(index); onPick(cell.observation); }}
          />
        ))}
      </div>
      {strip.highest !== null && <HighestButton model={model} position={strip.highest} onPick={onPick} />}
    </div>
  );
}

type Translate = ReturnType<typeof useI18n>["t"];
type Formats = ReturnType<typeof useI18n>["formats"];

/**
 * Where a strip's or heat grid's cell is and what it holds, in words: its
 * partition and its labels in the engine's order, then the engine's display
 * — "partition 7, outputPartition=7: 25.21µs" (#655 D2).
 */
function cellText(t: Translate, formats: Formats, partition: number | null, labels: string, value: string): string {
  if (partition === null) return labels === "" ? t("profile.cellAll", { value }) : t("profile.cellAllLabelled", { labels, value });
  const at = formats.number(partition);
  return labels === "" ? t("profile.cell", { partition: at, value }) : t("profile.cellLabelled", { partition: at, labels, value });
}

/** "highest p7 · outputPartition=7 25.21 µs": the highest is one observation, named by its partition and labels (#655 D2). */
function HighestButton({ model, position, onPick }: {
  model: RunProfileModel;
  position: number;
  onPick(position: number): void;
}) {
  const { formats, t } = useI18n();
  const observation = model.observation(position);
  const labels = labelsText(observation.labels);
  const where = observation.partition === undefined
    ? labels === "" ? t("profile.highestAll") : t("profile.highestAllLabelled", { labels })
    : labels === "" ? t("profile.highest", { partition: formats.number(observation.partition) })
      : t("profile.highestLabelled", { partition: formats.number(observation.partition), labels });
  return (
    <button type="button" className="profile-link profile-strip__highest" onClick={() => onPick(position)}>
      <span>{where}</span>
      <MetricValueText value={observation.value} nativeDisplay={observation.nativeDisplay} />
    </button>
  );
}

/**
 * Scroll `scroller` the least that shows all of `rect` (in client pixels), as
 * "nearest" would, without moving any scroller around it.
 */
function revealWithin(scroller: HTMLElement, rect: { top: number; left: number; bottom: number; right: number }): void {
  const outer = scroller.getBoundingClientRect();
  const top = outer.top + scroller.clientTop;
  const left = outer.left + scroller.clientLeft;
  const bottom = top + scroller.clientHeight;
  const right = left + scroller.clientWidth;
  if (rect.top < top) scroller.scrollTop -= top - rect.top;
  else if (rect.bottom > bottom) scroller.scrollTop += Math.min(rect.bottom - bottom, rect.top - top);
  if (rect.left < left) scroller.scrollLeft -= left - rect.left;
  else if (rect.right > right) scroller.scrollLeft += Math.min(rect.right - right, rect.left - left);
}

/** A cell's shade in its operator's tone: a strength of a real observation, never a figure. */
function shade(strength: number | null): CSSProperties | undefined {
  if (strength === null) return undefined;
  return { background: `color-mix(in srgb, var(--plan-node-tone) ${Math.round(strength * 100)}%, var(--surface-raised))` };
}

/** The inspector's "All": heat cells for a chosen labelled metric, then every observation it lists. */
function InspectorAll({ model, instance, metric, byValue, onByValue, reading, onRead }: {
  model: RunProfileModel;
  instance: number;
  metric: ProfileMetric | null;
  byValue: boolean;
  onByValue(next: boolean): void;
  reading: ProfilePageReading;
  onRead(next: ProfilePageReading): void;
}) {
  const { formats, t } = useI18n();
  const operator = model.operator(instance)!;
  const rows = useMemo(() => inspectorObservations(model, instance, metric, byValue), [model, instance, metric, byValue]);
  const grid = metric !== null ? heatGrid(model, metric) : null;
  const picked = reading?.kind === "observation" ? reading.position : null;
  return (
    <div className={cx("profile-inspector__all", grid !== null && "has-heat")}>
      {grid !== null && metric !== null && (
        <HeatCells key={metric.id} model={model} metric={metric} grid={grid} picked={picked}
          onPick={(position) => onRead({ kind: "observation", position })} />
      )}
      <ProfileGrid
        key={`${instance}:${metric?.id ?? "all"}`}
        ariaLabel={t("profile.inspectorTableAria", { operator: operator.nativeKind, instance: formats.number(instance) })}
        className="profile-grid--inspector"
        rows={rows}
        sort={byValue ? { key: "value", descending: true } : null}
        onSort={() => onByValue(!byValue)}
        columns={[
          { key: "metric", label: t("profile.columnMetric"), render: (position) => (
            <span className="profile-cell-metric"><code className="profile-metric">{model.observation(position).name}</code><RepeatMark model={model} position={position} /></span>
          ) },
          { key: "partition", label: t("profile.columnPartition"), align: "end", render: (position) => <PartitionText partition={model.observation(position).partition ?? null} /> },
          { key: "labels", label: t("profile.columnLabels"), render: (position) => <LabelsText labels={model.observation(position).labels} /> },
          { key: "value", label: t("profile.columnValue"), align: "end", sort: "value", render: (position) => {
            const observation = model.observation(position);
            return <MetricValueText value={observation.value} nativeDisplay={observation.nativeDisplay} />;
          } },
          { key: "exact", label: t("profile.columnExact"), align: "end", render: (position) => <MetricExactText value={model.observation(position).value} /> },
        ]}
        selected={picked}
        onPick={(position) => onRead({ kind: "observation", position })}
        windowLabel={(first, last, total) => total === 0 ? t("profile.windowNoObservations")
          : t("profile.windowObservations", { first: formats.number(first), last: formats.number(last), total: formats.number(total) })}
        emptyLabel={t("profile.windowNoObservations")}
      />
    </div>
  );
}

const HEAT_KEYS = new Set(["ArrowRight", "ArrowLeft", "ArrowDown", "ArrowUp", "Home", "End"]);

/**
 * The heat cells' geometry (#655 D3), stated once for their layout and their
 * window: a 14 px cell, a 1 px gap, the partitions' 40 px heads beside the
 * cells and the label values' 14 px heads over them. The stylesheet reads
 * them from the grid.
 */
const HEAT_CELL = 14;
const HEAT_GAP = 1;
const HEAT_PITCH = HEAT_CELL + HEAT_GAP;
const HEAT_ROW_HEAD = 40;
const HEAT_COLUMN_HEAD = 14;
/** Where the first cell sits: after the partition heads, under the label heads. */
const HEAT_LEAD_X = HEAT_ROW_HEAD + HEAT_GAP;
const HEAT_LEAD_Y = HEAT_COLUMN_HEAD + HEAT_GAP;
/** Cells drawn past the view on every side, so a scroll meets cells already drawn. */
const HEAT_OVERSCAN = 6;
/** The view assumed before layout, and where nothing is laid out. */
const HEAT_FALLBACK_ROWS = 20;
const HEAT_FALLBACK_COLUMNS = 40;
/**
 * A label value's head is 11 px monospace: a character about 6.7 px wide,
 * with a space's room kept before the next head, and never more than eight
 * columns from it.
 */
const HEAT_HEAD_ADVANCE = 6.7;
const HEAT_HEAD_ROOM = 6;
const HEAT_HEAD_MOST_COLUMNS = 8;

/**
 * Every how many columns a label value's head is written (#655 D3): as few
 * as the grid's longest value needs to be read whole before the next one —
 * every column for values of a character — and never more than eight, so
 * whatever stretch of the grid its window draws, its head row reads. A head
 * spans the columns up to the next, the last one as many past the grid's
 * last column, and a longer value is cut in its middle to fit
 * (`heatHeadText`); every column's head holds its labels whole in its hover.
 */
export function heatHeadCadence(columns: readonly string[]): number {
  let longest = 0;
  for (const value of columns) longest = Math.max(longest, [...value].length);
  const needed = Math.ceil((longest * HEAT_HEAD_ADVANCE + HEAT_HEAD_ROOM + HEAT_GAP) / HEAT_PITCH);
  return Math.min(HEAT_HEAD_MOST_COLUMNS, Math.max(1, needed));
}

/**
 * A label value's words in a head `width` px wide: whole where they fit,
 * otherwise cut in their middle — a little of their start, more of their end,
 * where file names and paths differ — around an ellipsis; nothing where
 * fewer than three characters fit. The hover keeps the value whole.
 */
export function heatHeadText(value: string, width: number): string {
  const characters = [...value];
  const fit = Math.floor((width - HEAT_HEAD_ROOM) / HEAT_HEAD_ADVANCE);
  if (characters.length <= fit) return value;
  if (fit < 3) return "";
  const end = Math.ceil((fit - 1) * 0.75);
  return `${characters.slice(0, fit - 1 - end).join("")}…${characters.slice(characters.length - end).join("")}`;
}

const HEAT_GEOMETRY = {
  "--heat-cell": `${HEAT_CELL}px`,
  "--heat-row-head": `${HEAT_ROW_HEAD}px`,
  "--heat-column-head": `${HEAT_COLUMN_HEAD}px`,
} as CSSProperties;

function range(start: number, end: number): number[] {
  const items: number[] = [];
  for (let item = start; item < end; item += 1) items.push(item);
  return items;
}

/** `items` with `item` in its place, once. */
function including(items: readonly number[], item: number): number[] {
  if (items.includes(item)) return [...items];
  return [...items, item].sort((left, right) => left - right);
}

/**
 * A labelled metric's heat cells (#655 D3): partitions down, label values
 * across, each cell one observation. However many rows and columns it lays
 * out — thousands of label values over 64 partitions is some 190,000 cells —
 * it draws only those in and around the view, with their label and partition
 * heads, and always the active cell, so the keys reach every cell and the
 * active one is always there to be read. The heads stay put over and beside
 * the cells, a label value written every few columns wherever the view is
 * (`heatHeadCadence`); nothing is paged or capped.
 */
function HeatCells({ model, metric, grid, picked, onPick }: {
  model: RunProfileModel;
  metric: ProfileMetric;
  grid: ProfileHeatGrid;
  picked: number | null;
  onPick(position: number): void;
}) {
  const { formats, t } = useI18n();
  const id = useId().replaceAll(":", "");
  const width = grid.columns.length;
  const height = grid.rows.length;
  const [active, setActive] = useState(() => Math.max(0, grid.highestCell));
  const activeRow = Math.floor(active / width);
  const activeColumn = active % width;
  const labels = metricLabelNames(model, metric);
  const operator = model.operator(metric.instance)!;
  const cadence = useMemo(() => heatHeadCadence(grid.columns), [grid]);
  const frame = useScrollView();
  const rowAxis = axisGeometry(height, HEAT_PITCH, HEAT_LEAD_Y, frame.view.height, HEAT_FALLBACK_ROWS);
  const columnAxis = axisGeometry(width, HEAT_PITCH, HEAT_LEAD_X, frame.view.width, HEAT_FALLBACK_COLUMNS);
  const rowWindow = virtualRows(rowAxis, frame.view.top, HEAT_OVERSCAN);
  const columnWindow = virtualRows(columnAxis, frame.view.left, HEAT_OVERSCAN);
  const topOf = (row: number) => HEAT_LEAD_Y + rowTop(rowAxis, frame.view.top, row);
  const leftOf = (column: number) => HEAT_LEAD_X + rowTop(columnAxis, frame.view.left, column);
  const cellLabel = (row: number, column: number) => {
    const position = grid.cell(row, column);
    const value = position < 0 ? "—" : model.observation(position).nativeDisplay;
    const base = cellText(t, formats, grid.rows[row] ?? null, grid.columnLabels[column] ?? "", value);
    const count = grid.count(row, column);
    const repeated = count > 1 ? t("profile.heatCellRepeated", { cell: base, count: formats.number(count) }) : base;
    return position >= 0 && position === grid.highest ? t("profile.cellHighest", { cell: repeated }) : repeated;
  };
  // The active cell — the highest at first, then wherever the reader takes
  // it — is kept in view inside the cells' own scroller. One the reader
  // reached by a key, a click or Enter is brought into the inspector's view
  // too, a reading opening under the cells included, and nothing beyond it.
  // Both are worked out from the geometry, as the cell may not be drawn yet.
  const reach = useRef(false);
  const { element: scroller, sync } = frame;
  useLayoutEffect(() => {
    if (!scroller) return;
    const rows = axisGeometry(height, HEAT_PITCH, HEAT_LEAD_Y, scroller.clientHeight, HEAT_FALLBACK_ROWS);
    const columns = axisGeometry(width, HEAT_PITCH, HEAT_LEAD_X, scroller.clientWidth, HEAT_FALLBACK_COLUMNS);
    const top = revealScrollTop(rows, scroller.scrollTop, activeRow);
    const left = revealScrollTop(columns, scroller.scrollLeft, activeColumn);
    if (top !== scroller.scrollTop) scroller.scrollTop = top;
    if (left !== scroller.scrollLeft) scroller.scrollLeft = left;
    // The cells around it are drawn before the next paint.
    sync();
    const body = reach.current ? scroller.closest<HTMLElement>(".profile-inspector__body") : null;
    reach.current = false;
    if (!body) return;
    const box = scroller.getBoundingClientRect();
    const cellTop = box.top + scroller.clientTop - scroller.scrollTop + HEAT_LEAD_Y + rowTop(rows, scroller.scrollTop, activeRow);
    const cellLeft = box.left + scroller.clientLeft - scroller.scrollLeft + HEAT_LEAD_X + rowTop(columns, scroller.scrollLeft, activeColumn);
    revealWithin(body, { top: cellTop, left: cellLeft, bottom: cellTop + HEAT_CELL, right: cellLeft + HEAT_CELL });
  }, [active, activeColumn, activeRow, height, picked, scroller, sync, width]);
  const onKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    let next: number | null = null;
    if (event.key === "ArrowRight" && activeColumn < width - 1) next = active + 1;
    if (event.key === "ArrowLeft" && activeColumn > 0) next = active - 1;
    if (event.key === "ArrowDown" && activeRow < height - 1) next = active + width;
    if (event.key === "ArrowUp" && activeRow > 0) next = active - width;
    if (event.key === "Home") next = activeRow * width;
    if (event.key === "End") next = activeRow * width + width - 1;
    const position = grid.cell(activeRow, activeColumn);
    if ((event.key === "Enter" || event.key === " ") && position >= 0) {
      event.preventDefault();
      if (position !== picked) reach.current = true;
      onPick(position);
      return;
    }
    // At an edge an arrow moves nothing, and scrolls nothing either.
    if (next === null && !HEAT_KEYS.has(event.key)) return;
    event.preventDefault();
    if (next === null || next === active) return;
    reach.current = true;
    setActive(next);
  };
  // The window, and the active cell wherever it is. Past the most an engine
  // lays out a cell's place follows the scroll, so an active cell out of
  // view is left undrawn there rather than drawn where it is not.
  const exact = rowAxis.scale === 1 && columnAxis.scale === 1;
  const windowRows = range(rowWindow.start, rowWindow.end);
  const windowColumns = range(columnWindow.start, columnWindow.end);
  const drawnRows = exact ? including(windowRows, activeRow) : windowRows;
  const activeDrawn = drawnRows.includes(activeRow) && (exact || windowColumns.includes(activeColumn));
  // A written head spans the columns up to the next: the one the window starts inside is drawn too.
  // The last one keeps its whole span, the grid running on past its last column for it.
  const firstHead = columnWindow.start - (columnWindow.start % cadence);
  const headColumns = firstHead < columnWindow.start ? [firstHead, ...windowColumns] : windowColumns;
  const headWidth = cadence * HEAT_PITCH - HEAT_GAP;
  const headTail = (cadence - 1 - ((width - 1) % cadence)) * HEAT_PITCH;
  // Where the cells show, past the partition heads that stay put over the scrolled cells.
  const shownFrom = frame.view.left + HEAT_LEAD_X;
  /**
   * A written head's place and words. One that starts under the partition
   * heads is drawn from their edge over what is left of its span, with its
   * words only where they fit there as they do in the whole span — never a
   * stray end of them — and the next head follows within the span.
   */
  const headOf = (column: number) => {
    const left = leftOf(column);
    const words = heatHeadText(grid.columns[column] ?? "", headWidth);
    if (left >= shownFrom || left + headWidth <= shownFrom) return { left, width: headWidth, words };
    const rest = left + headWidth - shownFrom;
    return { left: shownFrom, width: rest, words: heatHeadText(words, rest) === words ? words : "" };
  };
  return (
    <section className="profile-heat" aria-label={t("profile.heatAria", { metric: metric.name, labels })}>
      <header className="profile-heat__head">
        <code className="profile-metric">{metric.name}</code>
        <span className="profile-muted">{t("profile.heatHead", { labels, count: formats.number(metric.sources.length) })}</span>
        {grid.highest !== null && <HighestButton model={model} position={grid.highest} onPick={onPick} />}
      </header>
      <div ref={frame.ref} className="profile-heat__scroll">
        <div
          className={cx("profile-heat__grid", `plan-node-tone--${dataFusionPresentationTone(operator.nativeKind)}`)}
          role="grid"
          aria-label={t("profile.heatAria", { metric: metric.name, labels })}
          aria-rowcount={height + 1}
          aria-colcount={width + 1}
          aria-activedescendant={activeDrawn ? `${id}-${active}` : undefined}
          tabIndex={0}
          onKeyDown={onKeyDown}
          style={{ ...HEAT_GEOMETRY, width: HEAT_ROW_HEAD + columnAxis.bodyHeight + headTail, height: HEAT_COLUMN_HEAD + rowAxis.bodyHeight }}
        >
          <div className="profile-heat__labels" role="row" aria-rowindex={1}>
            <span className="profile-heat__corner" role="columnheader" aria-colindex={1} aria-label={t("profile.columnPartition")} />
            {headColumns.map((column) => {
              const head = column % cadence === 0 ? headOf(column) : null;
              return (
                <span key={column} className={cx("profile-heat__column", head !== null && "is-written")} role="columnheader"
                  aria-colindex={column + 2} title={grid.columnLabels[column]}
                  style={head === null ? { left: leftOf(column) } : { left: head.left, width: head.width }}>
                  {head?.words ?? ""}
                </span>
              );
            })}
          </div>
          {drawnRows.map((row) => {
            const partition = grid.rows[row] ?? null;
            const columns = exact && row === activeRow ? including(windowColumns, activeColumn) : windowColumns;
            return (
              <div key={row} className="profile-heat__row" role="row" aria-rowindex={row + 2} style={{ top: topOf(row) }}>
                <span className="profile-heat__rowhead" role="rowheader" aria-colindex={1}>
                  {partition === null ? t("profile.partitionAll") : formats.number(partition)}
                </span>
                {columns.map((column) => {
                  const cell = row * width + column;
                  const position = grid.cell(row, column);
                  const notRecorded = position >= 0 && observationNotRecorded(model, position);
                  const label = cellLabel(row, column);
                  return (
                    <span
                      key={column}
                      id={`${id}-${cell}`}
                      data-heat-cell={cell}
                      role="gridcell"
                      aria-colindex={column + 2}
                      aria-selected={position >= 0 && position === picked}
                      aria-label={label}
                      title={label}
                      className={cx("profile-heat__cell", position < 0 && "is-empty", notRecorded && "is-not-recorded",
                        position >= 0 && position === grid.highest && "is-highest", position >= 0 && position === picked && "is-picked",
                        cell === active && "is-active")}
                      style={{ left: leftOf(column), ...(position >= 0 && !notRecorded ? shade(grid.strength(row, column)) : undefined) }}
                      onClick={() => {
                        // Flagged only when the click changes something; a flag no render reads would linger.
                        if (cell !== active || (position >= 0 && position !== picked)) reach.current = true;
                        setActive(cell);
                        if (position >= 0) onPick(position);
                      }}
                    />
                  );
                })}
              </div>
            );
          })}
        </div>
      </div>
    </section>
  );
}
