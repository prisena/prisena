import { useId, type KeyboardEvent } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import { useTheme, type ThemeMode } from "../../theme";
import { Popover } from "./Popover";
import { cx } from "../../shared/classNames";
import { AppearanceGlyph } from "../primitives/Glyphs";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";

const modes: ReadonlyArray<{
  value: ThemeMode;
  label: MessageKey;
  detail: MessageKey;
}> = [
  {
    value: "system",
    label: "appearance.system",
    detail: "appearance.systemDetail",
  },
  {
    value: "light",
    label: "appearance.light",
    detail: "appearance.lightDetail",
  },
  {
    value: "dark",
    label: "appearance.dark",
    detail: "appearance.darkDetail",
  },
];

const modeValues = modes.map((item) => item.value);

export function AppearanceMenu({
  onOpenSettings,
}: {
  onOpenSettings?: () => void;
} = {}) {
  const { t } = useI18n();
  const { mode, resolvedMode, setMode } = useTheme();
  const titleId = useId();
  const descriptionId = useId();

  return (
    <div className="appearance-menu">
      <Popover
        ariaLabelledBy={titleId}
        ariaDescribedBy={descriptionId}
        contentClassName="appearance-popover"
        trigger={(
          <button
            type="button"
            aria-label={t("appearance.ariaLabel")}
            title={`${t("appearance.title")} · ${t(`appearance.${mode}` as MessageKey)}`}
          >
            <AppearanceGlyph mode={resolvedMode} />
          </button>
        )}
      >
        <AppearancePanel
          mode={mode}
          resolvedMode={resolvedMode}
          titleId={titleId}
          descriptionId={descriptionId}
          onModeChange={setMode}
          onOpenSettings={onOpenSettings}
        />
      </Popover>
    </div>
  );
}

export function AppearancePanel({
  mode,
  resolvedMode,
  titleId,
  descriptionId,
  onModeChange,
  onOpenSettings,
}: {
  mode: ThemeMode;
  resolvedMode: Exclude<ThemeMode, "system">;
  titleId: string;
  descriptionId: string;
  onModeChange(mode: ThemeMode): void;
  onOpenSettings?: () => void;
}) {
  const { t } = useI18n();

  return (
    <>
      <div className="appearance-popover__header">
        <span className="appearance-popover__header-icon" aria-hidden="true">
          <AppearanceGlyph mode={resolvedMode} />
        </span>
        <div>
          <h2 id={titleId}>{t("appearance.title")}</h2>
          <p id={descriptionId}>{t("appearance.description")}</p>
        </div>
      </div>
      <fieldset className="appearance-mode-fieldset">
        <legend>{t("appearance.mode")}</legend>
        <div className="appearance-mode-options">
          {modes.map((item) => (
            <label
              className={cx("appearance-mode-option", mode === item.value && "is-active")}
              key={item.value}
            >
              <input
                checked={mode === item.value}
                name="appearance-color-mode"
                onChange={() => onModeChange(item.value)}
                onKeyDown={(event) => handleModeKeyDown(event, item.value, onModeChange)}
                type="radio"
                value={item.value}
              />
              <span className="appearance-mode-option__icon" aria-hidden="true">
                <AppearanceGlyph mode={item.value} />
              </span>
              <strong>{t(item.label)}</strong>
              <small>{t(item.detail)}</small>
              <span className="appearance-mode-option__check" aria-hidden="true">
                <WorkbenchIcon name="check" />
              </span>
            </label>
          ))}
        </div>
      </fieldset>
      {onOpenSettings ? (
        <p className="appearance-popover__footer">
          <button type="button" onClick={onOpenSettings}>
            {t("appearance.allSettings")}
          </button>
        </p>
      ) : null}
    </>
  );
}

export function appearanceModeAfterKey(
  current: ThemeMode,
  key: string,
): ThemeMode | null {
  if (key === "Home") return modeValues[0];
  if (key === "End") return modeValues[modeValues.length - 1];

  const direction = key === "ArrowRight" || key === "ArrowDown"
    ? 1
    : key === "ArrowLeft" || key === "ArrowUp"
      ? -1
      : 0;
  if (direction === 0) return null;

  const currentIndex = modeValues.indexOf(current);
  return modeValues[(currentIndex + direction + modeValues.length) % modeValues.length];
}

function handleModeKeyDown(
  event: KeyboardEvent<HTMLInputElement>,
  current: ThemeMode,
  onModeChange: (mode: ThemeMode) => void,
) {
  const next = appearanceModeAfterKey(current, event.key);
  if (!next) return;

  event.preventDefault();
  onModeChange(next);
  event.currentTarget
    .closest(".appearance-mode-options")
    ?.querySelector<HTMLInputElement>(`input[value="${next}"]`)
    ?.focus();
}

