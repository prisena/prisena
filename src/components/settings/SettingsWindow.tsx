import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react";
import { useI18n, type MessageKey } from "../../i18n";
import { BUILD_QUERY } from "../../buildSelection";
import { cx } from "../../shared/classNames";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import {
  readEngineOptions,
  SettingsMutationError,
  type ApplicationSettingsView,
  type EngineOption,
  type EngineOptionDisposition,
  type SettingsDomain,
} from "../../applicationSettings";
import {
  formatSettingValue,
  SETTINGS_CATALOG,
  SETTINGS_DOMAINS,
  settingLabel,
  TIMING_BADGE,
  type SettingDescriptor,
} from "./settingsCatalog";
import {
  filterSettings,
  parseNumberField,
  type CategoryFilter,
  type NumberFieldError,
} from "./settingsSearchModel";
import { PendingCommit } from "./pendingCommit";
import { PluginCapabilityMatrix } from "./PluginCapabilityMatrix";
import { createSettingsViewSource } from "./settingsViewSource";
import { WorkerQueryResources } from "./WorkerQueryResources";
import { HighRefreshRateStatus } from "./HighRefreshRateStatus";
import { RunMetricsBudgetInEffect } from "./RunMetricsBudgetInEffect";
import {
  moveSettingsWindow,
  resizeSettingsWindow,
  settingsWindowFrame,
  type SettingsWindowArea,
  type SettingsWindowEdges,
  type SettingsWindowFrame,
  type SettingsWindowGeometry,
} from "./settingsWindowFrame";
import { beginPointerDrag, type PointerDragOptions } from "../workbench/sashDrag";

const GUARDED_DOMAINS: ReadonlySet<SettingsDomain> = new Set(
  SETTINGS_DOMAINS.filter((domain) => domain.guarded).map((domain) => domain.id),
);

/**
 * How long a typed value rests before it commits on its own. Matches the
 * upstream settings editor's slow-update tier, which is what makes a Save
 * button unnecessary without ever losing what the user typed.
 */
const TYPED_COMMIT_DEBOUNCE_MS = 1000;

/**
 * Where the reader last left the window, for as long as the process runs:
 * Code-OSS reopens a modal editor at its last size, and so does this.
 */
let rememberedGeometry: SettingsWindowGeometry | null = null;

/** Every edge and corner resizes the window, as upstream's resizable modal does. */
const SETTINGS_WINDOW_EDGES: readonly {
  readonly id: string;
  readonly edges: SettingsWindowEdges;
  readonly cursor: PointerDragOptions["cursor"];
}[] = [
  { id: "n", edges: { north: true }, cursor: "row-resize" },
  { id: "s", edges: { south: true }, cursor: "row-resize" },
  { id: "e", edges: { east: true }, cursor: "col-resize" },
  { id: "w", edges: { west: true }, cursor: "col-resize" },
  { id: "nw", edges: { north: true, west: true }, cursor: "nwse-resize" },
  { id: "se", edges: { south: true, east: true }, cursor: "nwse-resize" },
  { id: "ne", edges: { north: true, east: true }, cursor: "nesw-resize" },
  { id: "sw", edges: { south: true, west: true }, cursor: "nesw-resize" },
];

/**
 * The application settings surface: one floating window layered over the
 * Workbench, carrying its own maximize/restore and close controls. Every value
 * it shows comes from the Application Settings Document, and every change it
 * makes travels one typed mutation.
 */
export function SettingsWindow({ onClose }: { onClose(): void }) {
  const { t } = useI18n();
  const [view, setView] = useState<ApplicationSettingsView | null>(null);
  const [viewSource] = useState(() => createSettingsViewSource(setView));
  const [unavailable, setUnavailable] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [maximized, setMaximized] = useState(false);
  const [text, setText] = useState("");
  const [modifiedOnly, setModifiedOnly] = useState(false);
  const [category, setCategory] = useState<CategoryFilter>("all");
  const [revealed, setRevealed] = useState<ReadonlySet<SettingsDomain>>(new Set());
  const dialogRef = useRef<HTMLElement | null>(null);
  const blockRef = useRef<HTMLDivElement | null>(null);
  const [geometry, setGeometry] = useState<SettingsWindowGeometry | null>(() => rememberedGeometry);
  const [area, setArea] = useState<SettingsWindowArea | null>(null);
  // The area the window may take: the viewport below the title bar, which the
  // block keeps clear with its top padding.
  const measureArea = useCallback((): SettingsWindowArea | null => {
    const block = blockRef.current;
    if (!block) return null;
    return {
      width: block.clientWidth,
      height: block.clientHeight,
      top: Number.parseFloat(getComputedStyle(block).paddingTop) || 0,
    };
  }, []);
  useLayoutEffect(() => {
    const measure = () => setArea(measureArea());
    measure();
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, [measureArea]);
  const frame = !maximized && geometry && area ? settingsWindowFrame(geometry, area) : null;
  const placeWindow = (next: SettingsWindowGeometry | null) => {
    rememberedGeometry = next;
    setGeometry(next);
  };
  /** Follow one resize or move from where the window stands now. */
  const beginFrameDrag = (
    event: ReactPointerEvent<HTMLElement>,
    cursor: PointerDragOptions["cursor"],
    next: (start: SettingsWindowFrame, deltaX: number, deltaY: number, zone: SettingsWindowArea) => SettingsWindowGeometry,
  ) => {
    const bounds = dialogRef.current?.getBoundingClientRect();
    const zone = measureArea();
    if (!bounds || !zone) return;
    event.preventDefault();
    const start = { left: bounds.left, top: bounds.top, width: bounds.width, height: bounds.height };
    beginPointerDrag({
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      cursor,
      sash: event.currentTarget,
      onMove: (deltaX, deltaY) => placeWindow(next(start, deltaX, deltaY, zone)),
    });
  };

  useEffect(() => {
    viewSource.start();
    let active = true;
    let unlisten: (() => void) | undefined;
    viewSource.read()
      .catch(() => {
        if (active) setUnavailable(true);
      });
    viewSource.connect()
      .then((dispose) => {
        if (active) unlisten = dispose;
        else dispose();
      })
      .catch(() => undefined);
    return () => {
      active = false;
      viewSource.stop();
      unlisten?.();
    };
  }, [viewSource]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        onClose();
      }
    };
    const node = dialogRef.current;
    node?.addEventListener("keydown", onKeyDown);
    node?.focus();
    return () => node?.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  const commit = useCallback(
    (descriptor: SettingDescriptor, value: string | number | boolean | null) => {
      if (!view) return;
      setNotice(null);
      viewSource.mutate(
        view.documentRevision,
        descriptor.mutate(value),
      )
        .catch((error: unknown) => {
          if (error instanceof SettingsMutationError && error.stale) {
            setNotice(t("settings.staleRetry"));
            viewSource.read().catch(() => undefined);
            return;
          }
          const reason = error instanceof Error ? error.message : String(error);
          setNotice(t("settings.mutationRefused", { reason }));
        });
    },
    [t, view, viewSource],
  );

  const searchText = useCallback(
    (descriptor: SettingDescriptor) =>
      [
        descriptor.id,
        settingLabel(descriptor, t),
        t(descriptor.description),
        t(domainLabel(descriptor.domain)),
      ].join(" "),
    [t],
  );

  const result = useMemo(
    () =>
      view
        ? filterSettings(
          SETTINGS_CATALOG,
          view,
          { text, modifiedOnly, category },
          GUARDED_DOMAINS,
          revealed,
          searchText,
        )
        : null,
    [category, modifiedOnly, revealed, searchText, text, view],
  );

  const clearFilters = () => {
    setText("");
    setModifiedOnly(false);
    setCategory("all");
  };

  return (
    <div
      ref={blockRef}
      className="settings-modal-block"
      // Clicking the dimmed Workbench behind the window dismisses it, the way
      // the surrounding block behaves upstream.
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <section
        className={cx("settings-window", maximized && "is-maximized", frame && "is-placed")}
        role="dialog"
        aria-modal="false"
        aria-label={t("settings.title")}
        tabIndex={-1}
        ref={(node) => {
          dialogRef.current = node;
        }}
        style={frame
          ? { left: frame.left, top: frame.top, width: frame.width, height: frame.height }
          : undefined}
      >
      {!maximized && SETTINGS_WINDOW_EDGES.map(({ id, edges, cursor }) => (
        <div
          key={id}
          className={`settings-window__edge is-${id}`}
          aria-hidden="true"
          onPointerDown={(event) => {
            if (event.button !== 0) return;
            beginFrameDrag(event, cursor, (start, deltaX, deltaY, zone) => (
              resizeSettingsWindow(start, edges, deltaX, deltaY, zone)
            ));
          }}
          // Upstream's sash reset: back to the default size, centred.
          onDoubleClick={() => placeWindow(null)}
        />
      ))}
      <header
        className="settings-window__header"
        onDoubleClick={() => setMaximized((previous) => !previous)}
        onPointerDown={(event) => {
          // The header moves the window, as upstream's modal header does;
          // its buttons stay buttons and a maximized window stays put.
          if (event.button !== 0 || maximized) return;
          if (event.target instanceof Element && event.target.closest("button")) return;
          beginFrameDrag(event, "grabbing", moveSettingsWindow);
        }}
      >
        <span className="settings-window__title">
          <WorkbenchIcon name="settings" />
          {t("settings.title")}
        </span>
        <span className="settings-window__controls">
          <button
            type="button"
            aria-pressed={maximized}
            title={t(maximized ? "settings.restore" : "settings.maximize")}
            aria-label={t(maximized ? "settings.restore" : "settings.maximize")}
            onClick={() => setMaximized((previous) => !previous)}
          >
            <WorkbenchIcon name={maximized ? "restore" : "maximize"} />
          </button>
          <button
            type="button"
            title={t("settings.close")}
            aria-label={t("settings.close")}
            onClick={onClose}
          >
            <WorkbenchIcon name="close" />
          </button>
        </span>
      </header>

      {unavailable || !view || !result ? (
        <div className="settings-window__empty">
          <p>{unavailable ? t("settings.unavailable") : ""}</p>
        </div>
      ) : (
        <div className="settings-editor">
          {/* The count and the filter toggle live inside the search field's
              right edge, the way the upstream search container composes them,
              rather than as separate boxes beside it. */}
          <div className="settings-editor__header">
            <div className="settings-search">
              <input
                className="settings-search__input"
                type="search"
                aria-label={t("settings.search")}
                placeholder={t("settings.search")}
                value={text}
                onChange={(event) => setText(event.target.value)}
              />
              <div className="settings-search__widgets">
                {result.searching ? (
                  <span className="settings-search__count" role="status">
                    {result.visible.length === 1
                      ? t("settings.resultCountOne")
                      : t("settings.resultCount", {
                        count: result.visible.length,
                      })}
                  </span>
                ) : null}
                <button
                  type="button"
                  className="settings-search__action"
                  disabled={!result.searching}
                  aria-label={t("settings.clearFilters")}
                  title={t("settings.clearFilters")}
                  onClick={clearFilters}
                >
                  <WorkbenchIcon name="clearAll" />
                </button>
                <button
                  type="button"
                  className={cx(
                    "settings-search__action",
                    modifiedOnly && "is-selected",
                  )}
                  aria-pressed={modifiedOnly}
                  aria-label={t("settings.modifiedFilterTitle")}
                  title={t("settings.modifiedFilterTitle")}
                  onClick={() => setModifiedOnly((previous) => !previous)}
                >
                  <WorkbenchIcon name="filter" />
                </button>
              </div>
            </div>
          </div>

          {notice ? (
            <p className="settings-editor__notice" role="alert">{notice}</p>
          ) : null}

          <div className="settings-editor__body">
            <nav className="settings-toc" aria-label={t("settings.allSettings")}>
              <CategoryButton
                selected={category === "all"}
                label={t("settings.allSettings")}
                onSelect={() => setCategory("all")}
              />
              {SETTINGS_DOMAINS.map((domain) => (
                <CategoryButton
                  key={domain.id}
                  selected={category === domain.id}
                  label={t(domain.label)}
                  guarded={domain.guarded ? t("settings.advancedTag") : undefined}
                  count={
                    result.searching
                      ? result.visible.filter((row) => row.domain === domain.id)
                        .length
                      : undefined
                  }
                  onSelect={() => setCategory(domain.id)}
                />
              ))}
            </nav>

            <main className="settings-list">
              {result.visible.length === 0 && result.hiddenByGuard === 0 ? (
                <div className="settings-list__empty">
                  <p>{t("settings.noResults")}</p>
                  <button type="button" onClick={clearFilters}>
                    {t("settings.clearFilters")}
                  </button>
                </div>
              ) : (
                SETTINGS_DOMAINS.map((domain) => {
                  if (category !== "all" && category !== domain.id) return null;
                  const rows = result.visible.filter(
                    (row) => row.domain === domain.id,
                  );
                  const hidden = result.matched.filter(
                    (row) => row.domain === domain.id,
                  ).length;
                  const isGuarded = domain.guarded && !revealed.has(domain.id);
                  if (!isGuarded && rows.length === 0) return null;

                  return (
                    <section
                      className="settings-group"
                      key={domain.id}
                      aria-label={t(domain.label)}
                    >
                      <h2 className="settings-group__title">{t(domain.label)}</h2>
                      {isGuarded ? (
                        <div className="settings-guard" role="note">
                          <p className="settings-guard__title">
                            {t("settings.guard.title")}
                          </p>
                          <p>{t("settings.guard.body")}</p>
                          <button
                            type="button"
                            onClick={() =>
                              setRevealed((previous) =>
                                new Set(previous).add(domain.id))}
                          >
                            {result.searching && hidden > 0
                              ? t("settings.guard.hiddenMatches", { count: hidden })
                              : t("settings.guard.reveal")}
                          </button>
                        </div>
                      ) : (
                        <>
                          {domain.id === "openBudget"
                            ? <>{!BUILD_QUERY && <WorkerJobApplicationNotice view={view} />}{BUILD_QUERY && <WorkerQueryResources view={view} policyNotice={<WorkerJobApplicationNotice view={view} />} onRefresh={async () => {
                              try {
                                await viewSource.read();
                              } catch (error) {
                                setNotice(t("settings.unavailable"));
                                throw error;
                              }
                            }} />}</>
                            : null}
                          {rows.map((descriptor) => (
                            <SettingRow
                              key={descriptor.id}
                              descriptor={descriptor}
                              view={view}
                              onCommit={commit}
                              onRefresh={() => viewSource.read()}
                            />
                          ))}
                          {domain.id === "pluginDefaults"
                            ? Object.entries(view.pluginDefaults).map(([formatId, projection]) => (
                              <PluginCapabilityMatrix key={formatId} formatId={formatId} selected={projection.value} />
                            ))
                            : null}
                        </>
                      )}
                    </section>
                  );
                })
              )}

              {BUILD_QUERY && (category === "all" || category === "queryEngine")
                && !result.searching
                ? <EngineOptionInventory />
                : null}

              {category === "all" && !result.searching ? (
                <section
                  className="settings-group settings-group--connections"
                  aria-label={t("settings.connections.title")}
                >
                  <h2 className="settings-group__title">
                    {t("settings.connections.title")}
                  </h2>
                  <p>{t("settings.connections.body")}</p>
                </section>
              ) : null}
            </main>
          </div>
        </div>
      )}
      </section>
    </div>
  );
}

function WorkerJobApplicationNotice({ view }: { view: ApplicationSettingsView }) {
  const { formats, t } = useI18n();
  const application = view.workerJobs.application;
  const pendingKey: MessageKey = application.constraint === "workerUnavailable"
    ? "settings.workerJobs.policyWorkerUnavailable"
    : application.constraint === "acknowledgementTimedOut"
      ? "settings.workerJobs.policyAcknowledgementTimedOut"
      : application.constraint === "policyRejected"
        ? "settings.workerJobs.policyRejected"
        : application.constraint === "workerProtocolFailed"
          ? "settings.workerJobs.policyProtocolFailed"
          : "settings.workerJobs.policyAcknowledgementPending";
  const message = application.policyState === "applied"
    ? t("settings.workerJobs.policyApplied", {
      revision: formats.number(
        application.appliedDocumentRevision ?? view.documentRevision,
      ),
    })
    : application.policyState === "unresolved"
      ? t("settings.workerJobs.policyCatalogUnresolved")
      : t(pendingKey, {
        revision: formats.number(view.documentRevision),
        appliedRevision: formats.number(application.appliedDocumentRevision ?? 0),
      });
  return (
    <p
      className={cx(
        "settings-row__note",
        application.policyState !== "applied" && "settings-editor__notice",
      )}
      role="status"
      data-worker-policy-state={application.policyState}
    >
      {message}
    </p>
  );
}

const DISPOSITION_LABEL: Record<EngineOptionDisposition, MessageKey> = {
  editable: "settings.engineOptions.editable",
  unreachableUnderGuard: "settings.engineOptions.unreachableUnderGuard",
  notConsulted: "settings.engineOptions.notConsulted",
  correctnessHazard: "settings.engineOptions.correctnessHazard",
  fixedPolicy: "settings.engineOptions.fixedPolicy",
};

/**
 * Displays a complete engine inventory only when the native source provides it;
 * an unavailable inventory is not zero options. Values/descriptions are engine
 * evidence and remain verbatim. The editable settings catalog above is separate.
 */
function EngineOptionInventory() {
  const { t } = useI18n();
  const [options, setOptions] = useState<readonly EngineOption[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [filter, setFilter] = useState("");

  useEffect(() => {
    let active = true;
    readEngineOptions()
      .then((next) => {
        if (active) setOptions(next);
      })
      .catch(() => {
        if (active) setFailed(true);
      });
    return () => {
      active = false;
    };
  }, []);

  const matched = useMemo(() => {
    if (!options) return [];
    const query = filter.trim().toLowerCase();
    if (!query) return options;
    return options.filter((option) =>
      `${option.key} ${option.value ?? ""} ${option.description}`
        .toLowerCase()
        .includes(query));
  }, [filter, options]);

  if (failed) {
    return (
      <section className="settings-group" aria-label={t("settings.engineOptions.title")}>
        <h2 className="settings-group__title">{t("settings.engineOptions.title")}</h2>
        <p className="settings-engine__note">{t("settings.engineOptions.unavailable")}</p>
      </section>
    );
  }
  if (!options) return null;

  return (
    <section className="settings-group" aria-label={t("settings.engineOptions.title")}>
      <h2 className="settings-group__title">{t("settings.engineOptions.title")}</h2>
      <details className="settings-engine">
        <summary>
          {t("settings.engineOptions.summary", { count: options.length })}
        </summary>
        <p className="settings-engine__note">{t("settings.engineOptions.body")}</p>
        <input
          type="search"
          className="settings-engine__filter"
          aria-label={t("settings.engineOptions.filter")}
          placeholder={t("settings.engineOptions.filter")}
          value={filter}
          onChange={(event) => setFilter(event.target.value)}
        />
        {matched.length === 0 ? (
          <p className="settings-engine__note">{t("settings.engineOptions.noMatch")}</p>
        ) : (
          <ul className="settings-engine__list">
            {matched.map((option) => (
              <li key={option.key} className="settings-engine__option">
                <div className="settings-engine__head">
                  <code className="settings-engine__key">{option.key}</code>
                  <code className="settings-engine__value">
                    {option.value ?? t("common.nullValue")}
                  </code>
                  <span
                    className={cx(
                      "settings-engine__disposition",
                      option.disposition === "correctnessHazard" && "is-hazard",
                      option.disposition === "editable" && "is-editable",
                    )}
                  >
                    {t(DISPOSITION_LABEL[option.disposition])}
                  </span>
                </div>
                <p className="settings-engine__description">{option.description}</p>
              </li>
            ))}
          </ul>
        )}
      </details>
    </section>
  );
}

function CategoryButton({
  selected,
  label,
  guarded,
  count,
  onSelect,
}: {
  selected: boolean;
  label: string;
  guarded?: string;
  count?: number;
  onSelect(): void;
}) {
  return (
    <button
      type="button"
      className={cx(selected && "is-selected")}
      aria-pressed={selected}
      onClick={onSelect}
    >
      <span className="settings-toc__label">{label}</span>
      {guarded ? <span className="settings-toc__tag">{guarded}</span> : null}
      {count === undefined ? null : (
        <span className="settings-toc__count">({count})</span>
      )}
    </button>
  );
}

function SettingRow({
  descriptor,
  view,
  onCommit,
  onRefresh,
}: {
  descriptor: SettingDescriptor;
  view: ApplicationSettingsView;
  onRefresh(): Promise<void>;
  onCommit(
    descriptor: SettingDescriptor,
    value: string | number | boolean | null,
  ): void;
}) {
  const { t } = useI18n();
  const projection = descriptor.read(view);
  const badge = TIMING_BADGE[descriptor.timing];

  return (
    <article
      className={cx("settings-row", projection.modified && "is-modified")}
      aria-label={descriptor.id}
    >
      <div className="settings-row__head">
        <span className="settings-row__title">{settingLabel(descriptor, t)}</span>
        {descriptor.engineKey ? (
          <code className="settings-row__key">{descriptor.engineKey}</code>
        ) : null}
        {badge ? (
          <span className="settings-row__timing" title={t(badge.title)}>
            {t(badge.label)}
          </span>
        ) : null}
        <span
          className="settings-row__tools"
          role="toolbar"
          aria-label={settingLabel(descriptor, t)}
        >
          <button
            type="button"
            title={t("settings.copyIdTitle")}
            onClick={() => {
              void navigator.clipboard?.writeText(descriptor.id).catch(() => undefined);
            }}
          >
            {t("settings.copyId")}
          </button>
        </span>
      </div>
      {descriptor.control.kind === "boolean" ? (
        // A checkbox setting reads as one line: the box labels the description
        // rather than sitting under it with a redundant On/Off caption.
        <label className="settings-row__description settings-row__description--bool">
          <input
            type="checkbox"
            className="settings-row__checkbox"
            checked={projection.value === true}
            onChange={(event) => onCommit(descriptor, event.target.checked)}
          />
          <span>{t(descriptor.description)}</span>
        </label>
      ) : (
        <>
          <p className="settings-row__description">{t(descriptor.description)}</p>
          <SettingControl
            descriptor={descriptor}
            value={projection.value as unknown}
            defaultValue={projection.default as unknown}
            onCommit={onCommit}
          />
        </>
      )}
      {/* Only a setting the document actually stores needs its default spelled
          out, and only then is restoring it an action worth offering. */}
      {projection.modified ? (
        <p className="settings-row__default">
          <span>
            {t("settings.defaultValue", {
              value: formatSettingValue(descriptor, projection.default, t),
            })}
          </span>
          <button
            type="button"
            className="settings-row__restore"
            title={t("settings.resetTitle")}
            onClick={() => onCommit(descriptor, null)}
          >
            {t("settings.restoreDefault")}
          </button>
        </p>
      ) : null}
      {descriptor.scopeNote ? (
        <p className="settings-row__note">{t(descriptor.scopeNote)}</p>
      ) : null}
      {descriptor.id === "appearance.highRefreshRate"
        ? <HighRefreshRateStatus appearance={view.appearance} onRefresh={onRefresh} />
        : null}
      {descriptor.id === "workerJobs.runMetricsMib"
        ? <RunMetricsBudgetInEffect workerJobs={view.workerJobs} />
        : null}
    </article>
  );
}

function SettingControl({
  descriptor,
  value,
  defaultValue,
  onCommit,
}: {
  descriptor: SettingDescriptor;
  value: unknown;
  defaultValue: unknown;
  onCommit(
    descriptor: SettingDescriptor,
    next: string | number | boolean | null,
  ): void;
}) {
  const { t } = useI18n();
  const control = descriptor.control;

  if (control.kind === "boolean") {
    const checked = value === true;
    return (
      <label className="settings-control settings-control--boolean">
        <input
          type="checkbox"
          checked={checked}
          aria-label={settingLabel(descriptor, t)}
          onChange={(event) => onCommit(descriptor, event.target.checked)}
        />
        <span>{t(checked ? "settings.value.on" : "settings.value.off")}</span>
      </label>
    );
  }

  if (control.kind === "enum") {
    // Upstream decorates the default option so it is identifiable while
    // choosing, not only after a change has been made.
    return (
      <select
        className="settings-control settings-control--enum"
        aria-label={settingLabel(descriptor, t)}
        value={String(value)}
        onChange={(event) => onCommit(descriptor, event.target.value)}
      >
        {!control.options.some(option => option.value === value) && (
          <option value={String(value)} disabled>{t("settings.plugins.missingChoice", { plugin: String(value) })}</option>
        )}
        {control.options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.value === defaultValue
              ? t("settings.optionDefault", { label: "label" in option ? t(option.label) : option.literalLabel })
              : "label" in option ? t(option.label) : option.literalLabel}
          </option>
        ))}
      </select>
    );
  }

  return (
    <NumberControl
      descriptor={descriptor}
      control={control}
      value={value as number | null}
      onCommit={onCommit}
    />
  );
}

function NumberControl({
  descriptor,
  control,
  value,
  onCommit,
}: {
  descriptor: SettingDescriptor;
  control: Extract<SettingDescriptor["control"], { kind: "number" }>;
  value: number | null;
  onCommit(
    descriptor: SettingDescriptor,
    next: string | number | boolean | null,
  ): void;
}) {
  const { t } = useI18n();
  const committed = value === null ? "" : String(value);
  const [draft, setDraft] = useState(committed);
  const [error, setError] = useState<NumberFieldError | null>(null);
  const allowEmpty = control.emptyLabel !== undefined;

  useEffect(() => {
    setDraft(committed);
    setError(null);
  }, [committed]);

  const attemptCommit = useCallback(
    (next: string) => {
      if (next === committed) {
        setError(null);
        return;
      }
      const parsed = parseNumberField(next, {
        min: control.min,
        max: control.max,
        allowEmpty,
      });
      if (!parsed.ok) {
        setError(parsed.error);
        return;
      }
      setError(null);
      onCommit(descriptor, parsed.value);
    },
    [allowEmpty, committed, control.max, control.min, descriptor, onCommit],
  );

  // Settings auto-commit; a typed value commits on its own after a pause, so
  // closing the window or clicking elsewhere can never silently discard it.
  // Enter and blur simply flush the same pending commit early.
  const commitRef = useRef(attemptCommit);
  commitRef.current = attemptCommit;
  const pending = useRef<PendingCommit<string> | null>(null);
  if (!pending.current) {
    pending.current = new PendingCommit<string>(
      (next) => commitRef.current(next),
      TYPED_COMMIT_DEBOUNCE_MS,
    );
  }
  const flush = useCallback(() => pending.current?.flush(), []);
  const schedule = (next: string) => pending.current?.schedule(next);

  useEffect(() => flush, [flush]);

  return (
    <span className="settings-control settings-control--number">
      <input
        type="text"
        inputMode="numeric"
        aria-label={settingLabel(descriptor, t)}
        aria-invalid={error !== null}
        placeholder={control.emptyLabel ? t(control.emptyLabel) : undefined}
        value={draft}
        onChange={(event) => {
          setDraft(event.target.value);
          schedule(event.target.value);
        }}
        onBlur={flush}
        onKeyDown={(event) => {
          if (event.key === "Enter") flush();
        }}
      />
      {control.unit ? (
        <span className="settings-control__unit">{t(control.unit)}</span>
      ) : null}
      {control.automaticAt !== undefined && value === control.automaticAt ? (
        <span className="settings-control__unit">
          {t("settings.value.automatic")}
        </span>
      ) : null}
      {error ? (
        <span className="settings-control__error" role="alert">
          {numberErrorMessage(error, t)}
        </span>
      ) : null}
    </span>
  );
}

function numberErrorMessage(
  error: NumberFieldError,
  t: (key: MessageKey, values?: Record<string, string | number>) => string,
): string {
  if (error.kind === "wholeNumber") return t("settings.error.wholeNumber");
  if (error.kind === "atLeast") return t("settings.error.atLeast", { min: error.min });
  return t("settings.error.between", { min: error.min, max: error.max });
}

function domainLabel(domain: SettingsDomain): MessageKey {
  const found = SETTINGS_DOMAINS.find((entry) => entry.id === domain);
  return found ? found.label : "settings.title";
}
