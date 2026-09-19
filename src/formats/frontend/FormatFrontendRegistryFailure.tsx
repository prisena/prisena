import { useI18n } from "../../i18n";
import { WarningGlyph } from "../../components/primitives/Glyphs";
import { FormatFrontendError } from "./types";

/**
 * The one full-screen failure the frontend keeps: its own compiled registry
 * disagrees with the generated catalog, so no route meaning can be trusted.
 * Native package, Worker or directory failures never reach this surface; they
 * stay in the Status Bar while the rest of the host remains usable.
 */
export function FormatFrontendRegistryFailure({ error }: { error: unknown }) {
  const { t } = useI18n();
  const code = error instanceof FormatFrontendError ? error.code : "invalidModule";
  const detail = error instanceof Error ? error.message : String(error);
  return (
    <main
      className="format-plugin-startup-failure"
      role="alert"
      aria-labelledby="format-frontend-registry-failure-title"
    >
      <WarningGlyph />
      <h1 id="format-frontend-registry-failure-title">
        {t("formatFrontend.registryFailureTitle")}
      </h1>
      <p>{t("formatFrontend.registryFailureBody")}</p>
      <ul aria-label={t("formatFrontend.registryDiagnosticsLabel")}>
        <li>
          <code>{code}</code>
          <span>{detail}</span>
        </li>
      </ul>
      <p>{t("formatFrontend.registryRebuildGuidance")}</p>
    </main>
  );
}
