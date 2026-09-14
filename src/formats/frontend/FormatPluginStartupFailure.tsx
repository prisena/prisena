import { useI18n } from "../../i18n";
import { WarningGlyph } from "../../components/primitives/Glyphs";
import type { BlockedFormatPluginStartup } from "./formatPluginStartupDecode";

/** Host-owned failure UI; it never imports or executes presentation from a rejected package. */
export function FormatPluginStartupFailure({
  startup,
}: {
  startup: BlockedFormatPluginStartup;
}) {
  const { t } = useI18n();
  return (
    <main
      className="format-plugin-startup-failure"
      role="alert"
      aria-labelledby="format-plugin-startup-failure-title"
    >
      <WarningGlyph />
      <h1 id="format-plugin-startup-failure-title">
        {t("formatPluginStartup.failureTitle")}
      </h1>
      <p>{t("formatPluginStartup.failureBody")}</p>
      <ul aria-label={t("formatPluginStartup.diagnosticsLabel")}>
        {startup.diagnostics.map((diagnostic, index) => (
          <li key={`${index}:${diagnostic.code}:${diagnostic.subject}`}>
            <code>{diagnostic.code}</code>
            <span>{diagnostic.subject}</span>
          </li>
        ))}
      </ul>
      <p>{t("formatPluginStartup.restartGuidance")}</p>
    </main>
  );
}
