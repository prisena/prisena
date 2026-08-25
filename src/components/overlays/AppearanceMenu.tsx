import { useId, type KeyboardEvent } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import { useTheme, type ThemeMode } from "../../theme";
import { Popover } from "./Popover";
import { cx } from "../../shared/classNames";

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
                <svg viewBox="0 0 16 16">
                  <path d="m4 8.2 2.4 2.4L12 5" />
                </svg>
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

function AppearanceGlyph({ mode }: { mode: ThemeMode }) {
  if (mode === "system") {
    return (
      <svg className="appearance-glyph" viewBox="0 0 16 16" aria-hidden="true">
        <rect x="2.3" y="3" width="11.4" height="8" rx="1.2" />
        <path d="M6 13h4M8 11v2" />
      </svg>
    );
  }

  return mode === "dark" ? (
    <svg className="appearance-glyph" viewBox="0 0 16 16" aria-hidden="true">
      <path className="is-filled" d="M12.8 10.5A5.7 5.7 0 0 1 5.5 3.2 5.4 5.4 0 1 0 12.8 10.5Z" />
    </svg>
  ) : (
    <svg className="appearance-glyph" viewBox="0 0 16 16" aria-hidden="true">
      <circle cx="8" cy="8" r="2.7" />
      <path d="M8 1.4v1.4M8 13.2v1.4M1.4 8h1.4M13.2 8h1.4M3.3 3.3l1 1M11.7 11.7l1 1M12.7 3.3l-1 1M4.3 11.7l-1 1" />
    </svg>
  );
}
