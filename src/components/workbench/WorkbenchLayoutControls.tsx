import { useId, useState, type FocusEvent } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type {
  WorkbenchLayoutProjection,
  WorkbenchLayoutTransition,
  WorkbenchPanelAlignment,
  WorkbenchRegionId,
} from "../../workbenchLayout";
import { Popover } from "../overlays/Popover";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";
import { cx } from "../../shared/classNames";
import { WORKBENCH_VIEW_PRESENTATION } from "./workbenchViewPresentation";

const regionControlById = {
  primarySidebar: {
    region: "primarySidebar",
    label: "shell.primarySidebar",
    toggleLabel: "shell.togglePrimarySidebar",
    icon: "primarySidebar",
  },
  secondarySidebar: {
    region: "secondarySidebar",
    label: "shell.secondarySidebar",
    toggleLabel: "shell.toggleSecondarySidebar",
    icon: "secondarySidebar",
  },
  bottomPanel: {
    region: "bottomPanel",
    label: "shell.bottomPanel",
    toggleLabel: "shell.toggleBottomPanel",
    icon: "bottomPanel",
  },
} as const satisfies Record<WorkbenchRegionId, {
  readonly region: WorkbenchRegionId;
  readonly label: MessageKey;
  readonly toggleLabel: MessageKey;
  readonly icon: WorkbenchIconName;
}>;

const titleBarRegionControls = [
  regionControlById.primarySidebar,
  regionControlById.bottomPanel,
  regionControlById.secondarySidebar,
] as const;

const customizeLayoutRegionControls = [
  regionControlById.primarySidebar,
  regionControlById.secondarySidebar,
  regionControlById.bottomPanel,
] as const;

const panelAlignments = [
  {
    alignment: "left",
    label: "layout.panelAlignLeft",
    icon: "panelAlignLeft",
  },
  {
    alignment: "center",
    label: "layout.panelAlignCenter",
    icon: "panelAlignCenter",
  },
  {
    alignment: "right",
    label: "layout.panelAlignRight",
    icon: "panelAlignRight",
  },
  {
    alignment: "justify",
    label: "layout.panelAlignJustify",
    icon: "panelAlignJustify",
  },
] as const satisfies ReadonlyArray<{
  readonly alignment: WorkbenchPanelAlignment;
  readonly label: MessageKey;
  readonly icon: WorkbenchIconName;
}>;

type RegionControl = (typeof regionControlById)[keyof typeof regionControlById];

/**
 * A Region this window can give no View is not offered a switch. An Editor
 * Window has no Explorer, so its Primary Side Bar would open on nothing but
 * the empty drop destination — and the same control would be the only way
 * back out of it.
 */
function availableRegionControls(
  items: readonly RegionControl[],
  projection: WorkbenchLayoutProjection,
): readonly RegionControl[] {
  return items.filter((item) => projection.regions[item.region].available);
}

export function WorkbenchLayoutControls({
  projection,
  onTransition,
}: {
  projection: WorkbenchLayoutProjection;
  onTransition(transition: WorkbenchLayoutTransition): void;
}) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const suppressedViews = customizeLayoutRegionControls.flatMap(({ region }) => (
    projection.regions[region].suppressed
      ? projection.regions[region].views.map(({ id }) => ({ id, region }))
      : []
  ));
  const titleId = useId();
  const descriptionId = useId();
  const panelAlignmentNoteId = useId();
  const panelAlignmentName = useId();

  return (
    <div
      className="workbench-layout-controls"
      role="group"
      aria-label={t("layout.ariaLabel")}
    >
      {availableRegionControls(titleBarRegionControls, projection).map((item) => (
        <RegionVisibilityToggle
          key={item.region}
          item={item}
          projection={projection}
          presentation="toolbar"
          onToggle={() => onTransition({
            type: "region.toggle",
            region: item.region,
          })}
        />
      ))}
      <div className="customize-layout-menu">
        <Popover
          open={open}
          onOpenChange={setOpen}
          ariaLabelledBy={titleId}
          ariaDescribedBy={descriptionId}
          contentClassName="customize-layout-popover"
          onFocusCapture={scrollLayoutFocusIntoView}
          trigger={(
            <button
              className="workbench-layout-controls__customize"
              type="button"
              aria-haspopup="dialog"
              aria-label={t("layout.customize")}
              title={t("layout.customize")}
            >
              <WorkbenchIcon name="customizeLayout" />
            </button>
          )}
        >
          <div className="customize-layout-popover__header">
            <span
              className="customize-layout-popover__header-icon"
              aria-hidden="true"
            >
              <WorkbenchIcon name="customizeLayout" />
            </span>
            <div>
              <h2 id={titleId}>{t("layout.customize")}</h2>
              <p id={descriptionId}>{t("layout.description")}</p>
            </div>
          </div>

          {suppressedViews.length > 0 && (
            <fieldset className="customize-layout-recovery">
              <legend>{t("layout.suppressedTools")}</legend>
              <p className="customize-layout-alignment__note">{t("layout.suppressedToolsNote")}</p>
              <div className="customize-layout-recovery__actions">
                {suppressedViews.map(({ id, region }) => (
                  <button
                    key={id}
                    type="button"
                    data-recover-workbench-view={id}
                    onClick={() => {
                      // Explicit placement through the Dock's existing intents.
                      // A side-docked Panel first returns to the bottom; a View
                      // already in it keeps its order when selected again.
                      onTransition({ type: "panel.move", position: "bottom" });
                      onTransition(region === "bottomPanel"
                        ? { type: "view.reveal", view: id }
                        : { type: "view.move", view: id, toRegion: "bottomPanel" });
                      setOpen(false);
                    }}
                  >
                    <WorkbenchIcon name={WORKBENCH_VIEW_PRESENTATION[id].icon} />
                    <span>{t("shell.moveViewTo", {
                      view: t(WORKBENCH_VIEW_PRESENTATION[id].title),
                      region: t("shell.bottomPanel"),
                    })}</span>
                  </button>
                ))}
              </div>
            </fieldset>
          )}

          <fieldset className="customize-layout-visibility">
            <legend>{t("layout.visibility")}</legend>
            <div className="customize-layout-visibility__options">
              {availableRegionControls(customizeLayoutRegionControls, projection).map((item) => (
                <RegionVisibilityToggle
                  key={item.region}
                  item={item}
                  projection={projection}
                  presentation="popover"
                  onToggle={() => onTransition({
                    type: "region.toggle",
                    region: item.region,
                  })}
                />
              ))}
            </div>
          </fieldset>

          <fieldset
            className="customize-layout-alignment"
            aria-describedby={panelAlignmentNoteId}
          >
            <legend>{t("layout.panelAlignment")}</legend>
            <div className="customize-layout-alignment__options">
              {panelAlignments.map((item) => {
                const checked = projection.panelAlignment === item.alignment;
                const alignPanel = () => onTransition({
                  type: "panel.align",
                  alignment: item.alignment,
                });
                return (
                  <label
                    className={cx("customize-layout-alignment__option", checked && "is-active")}
                    key={item.alignment}
                  >
                    <input
                      type="radio"
                      name={panelAlignmentName}
                      value={item.alignment}
                      checked={checked}
                      onClick={checked ? alignPanel : undefined}
                      onChange={checked ? () => undefined : alignPanel}
                    />
                    <span
                      className="customize-layout-alignment__icon"
                      aria-hidden="true"
                    >
                      <WorkbenchIcon name={item.icon} />
                    </span>
                    <strong>{t(item.label)}</strong>
                  </label>
                );
              })}
            </div>
            <p
              className="customize-layout-alignment__note"
              id={panelAlignmentNoteId}
            >
              {t("layout.panelAlignmentNote")}
            </p>
          </fieldset>

          <div className="customize-layout-popover__footer">
            <button
              className="customize-layout-popover__reset"
              type="button"
              onClick={() => onTransition({ type: "reset" })}
            >
              {t("layout.reset")}
            </button>
          </div>
        </Popover>
      </div>
    </div>
  );
}

function RegionVisibilityToggle({
  item,
  projection,
  presentation,
  onToggle,
}: {
  item: RegionControl;
  projection: WorkbenchLayoutProjection;
  presentation: "toolbar" | "popover";
  onToggle(): void;
}) {
  const { t } = useI18n();
  const region = projection.regions[item.region];
  const stateLabel = region.suppressed
    ? t("layout.temporarilyUnavailable")
    : region.requestedVisible
      ? t("layout.visible")
      : t("layout.hidden");
  const toolbar = presentation === "toolbar";

  return (
    <button
      className={toolbar
        ? "workbench-layout-controls__region"
        : `customize-layout-visibility__option ${
          region.requestedVisible ? "is-active" : ""
        }`}
      type="button"
      aria-label={toolbar
        ? t(item.toggleLabel)
        : `${t(item.label)} · ${stateLabel}`}
      aria-pressed={region.requestedVisible}
      title={toolbar ? `${t(item.toggleLabel)} · ${stateLabel}` : undefined}
      data-region={item.region}
      onClick={onToggle}
    >
      {/* The title-bar toggle draws the part's state as Code-OSS's layout
          control does: the hidden part is its `off` mark. The dialog keeps the
          part's own mark beside a stated visibility, as the upstream picker
          keeps a fixed icon beside its check. */}
      <WorkbenchIcon
        name={item.icon}
        variant={toolbar && !region.requestedVisible ? "off" : undefined}
      />
      {!toolbar && (
        <span className="customize-layout-visibility__copy">
          <strong>{t(item.label)}</strong>
          <small>{stateLabel}</small>
        </span>
      )}
    </button>
  );
}

/** Radix loops focus with preventScroll; keep that focus inside this popup. */
function scrollLayoutFocusIntoView(event: FocusEvent<HTMLDivElement>) {
  const viewport = event.currentTarget;
  const target = event.target;
  if (!(target instanceof HTMLElement) || target === viewport || !viewport.contains(target)
    || viewport.clientHeight === 0) return;
  const bounds = viewport.getBoundingClientRect();
  const control = target.getBoundingClientRect();
  // Four pixels leave room for the existing focus ring and its offset.
  const top = bounds.top + viewport.clientTop + 4;
  const bottom = bounds.top + viewport.clientTop + viewport.clientHeight - 4;
  const delta = control.top < top ? control.top - top
    : control.bottom > bottom ? control.bottom - bottom : 0;
  if (delta !== 0) {
    viewport.scrollTop = Math.max(0, Math.min(
      viewport.scrollHeight - viewport.clientHeight,
      viewport.scrollTop + delta,
    ));
  }
}
