import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactElement,
} from "react";
import { useI18n } from "../../i18n";
import { cx } from "../../shared/classNames";
import { Popover } from "../overlays/Popover";
import type { InspectionRoute, InspectionSessionBinding } from "../../types";
import { inspectionRouteKey } from "../../workbench/inspectionRoute";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { HighlightedText } from "./CommandCenter";
import { inspectionNavigationLabels } from "./inspectionNavigationLabels";
import {
  projectQuickInspectionNavigation,
} from "./inspectionNavigationModel";
import { workbenchTabTitle } from "./workbenchTabPresentation";
import { useAdmittedFormatFunctions } from "../../formats/frontend";

export function nextStructuralNavigationIndex(
  key: string,
  current: number,
  count: number,
): number | null {
  if (count === 0) return null;
  if (key === "ArrowDown") return (current + 1) % count;
  if (key === "ArrowUp") return (current - 1 + count) % count;
  if (key === "Home") return 0;
  if (key === "End") return count - 1;
  return null;
}

/**
 * A Pane-local picker over the same typed route projection used by the shared
 * Outline and Command Center. It owns only transient picker interaction state.
 */
export function StructuralQuickNavigation({
  session,
  onNavigate,
  renderTrigger,
}: {
  session: InspectionSessionBinding;
  onNavigate(route: InspectionRoute): void;
  /** Must return a single element: it becomes the popover trigger itself. */
  renderTrigger?(open: boolean): ReactElement;
}) {
  const { t } = useI18n();
  const admittedFormatFunctions = useAdmittedFormatFunctions();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [highlighted, setHighlighted] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const listboxId = `${useId()}-structure-results`;
  const identity = `${session.tab.tabId}:${inspectionRouteKey(session.route)}`;
  const items = useMemo(() => projectQuickInspectionNavigation(
    session,
    inspectionNavigationLabels(session, t),
    admittedFormatFunctions,
  ), [admittedFormatFunctions, session, t]);
  const normalizedQuery = query.trim().toLocaleLowerCase();
  const filtered = useMemo(() => items.filter((item) => (
    !normalizedQuery
    || `${item.label} ${item.path}`.toLocaleLowerCase().includes(normalizedQuery)
  )).slice(0, 32), [items, normalizedQuery]);
  const selectedIndex = Math.min(highlighted, Math.max(filtered.length - 1, 0));
  const selected = filtered[selectedIndex] ?? null;

  useEffect(() => {
    setOpen(false);
    setQuery("");
  }, [identity]);
  useEffect(() => setHighlighted(0), [normalizedQuery, open]);

  const execute = (route: InspectionRoute | null) => {
    if (!route) return;
    setOpen(false);
    setQuery("");
    onNavigate(route);
  };
  const onInputKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      setOpen(false);
      return;
    }
    const next = nextStructuralNavigationIndex(
      event.key,
      selectedIndex,
      filtered.length,
    );
    if (next !== null) {
      event.preventDefault();
      setHighlighted(next);
    } else if (event.key === "Enter") {
      event.preventDefault();
      execute(selected?.route ?? null);
    }
  };

  return (
    <Popover
      open={open}
      onOpenChange={setOpen}
      modal
      contentClassName="quick-input quick-input--anchored"
      ariaLabel={t("workspace.structureNavigationAria", {
        name: workbenchTabTitle(session.tab, t),
      })}
      side="bottom"
      align="center"
      sideOffset={5}
      initialFocusRef={inputRef}
      onClosed={() => setQuery("")}
      trigger={renderTrigger?.(open) ?? (
        <button
          type="button"
          className="inspection-session-outline__toggle"
          aria-label={t("workspace.structureNavigationAria", {
            name: workbenchTabTitle(session.tab, t),
          })}
          aria-expanded={open}
        >
          <WorkbenchIcon name="outline" />
          <span>{t("workspace.openOutline")}</span>
        </button>
      )}
    >
      <div className="quick-input__header">
        <div className="quick-input__filter">
          <input
            className="quick-input__input"
            ref={inputRef}
            value={query}
            role="combobox"
            aria-autocomplete="list"
            aria-controls={listboxId}
            aria-expanded="true"
            aria-activedescendant={selected
              ? `${listboxId}-${selected.id}`
              : undefined}
            placeholder={t("workspace.structureNavigationPlaceholder")}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={onInputKeyDown}
          />
        </div>
      </div>
      <div id={listboxId} className="quick-input__list" role="listbox">
        {filtered.length === 0 ? (
          <div className="quick-input__row is-empty" role="option" aria-disabled="true">
            <span className="quick-input__label">
              <span className="quick-input__name">
                {t("workspace.structureNavigationNoResults")}
              </span>
            </span>
          </div>
        ) : filtered.map((item, index) => (
          <button
            key={item.id}
            id={`${listboxId}-${item.id}`}
            type="button"
            role="option"
            tabIndex={-1}
            aria-selected={index === selectedIndex}
            className={cx(
              "quick-input__row",
              index === selectedIndex && "is-focused",
            )}
            onPointerMove={() => setHighlighted(index)}
            onClick={() => execute(item.route)}
          >
            <span className="quick-input__icon" aria-hidden="true">
              <WorkbenchIcon name="navigate" />
            </span>
            <span className="quick-input__label">
              <span className="quick-input__name">
                <HighlightedText text={item.label} query={query} />
              </span>
              <span className="quick-input__description">
                <HighlightedText text={item.path} query={query} />
              </span>
            </span>
          </button>
        ))}
      </div>
      <span className="quick-input__visible-count visually-hidden" aria-live="polite">
        {t("commandCenter.resultCount", { count: filtered.length })}
      </span>
    </Popover>
  );
}

/**
 * Quick navigation is a stable route picker, not a second retained-evidence
 * tree. Account occurrences and identities arrive only after an Outline/Editor
 * page is loaded, so admitting them made the picker change shape as the reader
 * moved. The complete lazy account tree remains available in Outline.
 */
export function isStructuralQuickNavigationItem(
  item: { id: string },
): boolean {
  return !item.id.startsWith("manifest-artifact-view:");
}
