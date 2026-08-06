import { useI18n, type MessageKey } from "../i18n";
import {
  accentOptions,
  useTheme,
  type ThemeAccent,
  type ThemeMode,
} from "../theme";
import { Popover } from "./overlays/Popover";

const modes: Array<{ value: ThemeMode; label: MessageKey }> = [
  { value: "system", label: "appearance.system" },
  { value: "light", label: "appearance.light" },
  { value: "dark", label: "appearance.dark" },
];

const accentLabels: Record<ThemeAccent, MessageKey> = {
  blue: "appearance.accentBlue",
  cyan: "appearance.accentCyan",
  violet: "appearance.accentViolet",
  amber: "appearance.accentAmber",
};

export function AppearanceMenu() {
  const { t } = useI18n();
  const { mode, resolvedMode, accent, setMode, setAccent } = useTheme();

  return (
    <div className="appearance-menu">
      <Popover
        ariaLabel={t("appearance.ariaLabel")}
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
        <div className="appearance-popover__header">
          <strong>{t("appearance.title")}</strong>
          <span>{t("appearance.sessionOnly")}</span>
        </div>
        <fieldset>
          <legend>{t("appearance.mode")}</legend>
          <div className="appearance-mode-control">
            {modes.map((item) => (
              <button
                key={item.value}
                className={mode === item.value ? "is-active" : ""}
                aria-pressed={mode === item.value}
                onClick={() => setMode(item.value)}
              >
                {t(item.label)}
              </button>
            ))}
          </div>
        </fieldset>
        <fieldset>
          <legend>{t("appearance.accent")}</legend>
          <div className="appearance-accents">
            {(Object.keys(accentOptions) as ThemeAccent[]).map((option) => (
              <button
                key={option}
                className={accent === option ? "is-active" : ""}
                aria-label={t(accentLabels[option])}
                aria-pressed={accent === option}
                title={t(accentLabels[option])}
                onClick={() => setAccent(option)}
              >
                <i style={{ background: accentOptions[option].preview }} />
              </button>
            ))}
          </div>
        </fieldset>
        <div className="appearance-language">
          <span>{t("appearance.language")}</span>
          <strong>{t("appearance.english")}</strong>
        </div>
      </Popover>
    </div>
  );
}

function AppearanceGlyph({ mode }: { mode: "light" | "dark" }) {
  return mode === "dark" ? (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <path d="M12.8 10.5A5.7 5.7 0 0 1 5.5 3.2 5.4 5.4 0 1 0 12.8 10.5Z" />
    </svg>
  ) : (
    <svg viewBox="0 0 16 16" aria-hidden="true">
      <circle cx="8" cy="8" r="2.7" />
      <path d="M8 1.4v1.4M8 13.2v1.4M1.4 8h1.4M13.2 8h1.4M3.3 3.3l1 1M11.7 11.7l1 1M12.7 3.3l-1 1M4.3 11.7l-1 1" />
    </svg>
  );
}
