import { useId } from "react";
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

export function WorkbenchLayoutControls({
  projection,
  onTransition,
}: {
  projection: WorkbenchLayoutProjection;
  onTransition(transition: WorkbenchLayoutTransition): void;
}) {
  const { t } = useI18n();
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
      {titleBarRegionControls.map((item) => (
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
          ariaLabelledBy={titleId}
          ariaDescribedBy={descriptionId}
          contentClassName="customize-layout-popover"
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

          <fieldset className="customize-layout-visibility">
            <legend>{t("layout.visibility")}</legend>
            <div className="customize-layout-visibility__options">
              {customizeLayoutRegionControls.map((item) => (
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
  item: (typeof regionControlById)[keyof typeof regionControlById];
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
      <WorkbenchIcon name={item.icon} />
      {!toolbar && (
        <span className="customize-layout-visibility__copy">
          <strong>{t(item.label)}</strong>
          <small>{stateLabel}</small>
        </span>
      )}
    </button>
  );
}
