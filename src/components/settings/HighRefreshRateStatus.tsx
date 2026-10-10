import { useEffect, useState } from "react";
import type { ApplicationSettingsView } from "../../applicationSettings";
import { useI18n, type MessageKey } from "../../i18n";

const STATUS_MESSAGES: Record<ApplicationSettingsView["appearance"]["highRefreshRateApplication"], MessageKey> = {
  pending: "settings.appearance.highRefreshRatePending",
  applied: "settings.appearance.highRefreshRateApplied",
  restartRequired: "settings.appearance.highRefreshRateRestartRequired",
  unavailable: "settings.appearance.highRefreshRateUnavailable",
  failed: "settings.appearance.highRefreshRateFailed",
};

/** Saved intent and the last native policy check are separate observations. */
export function HighRefreshRateStatus({ appearance, onRefresh }: {
  appearance: ApplicationSettingsView["appearance"];
  onRefresh(): Promise<void>;
}) {
  const { t } = useI18n();
  const [refreshing, setRefreshing] = useState(false);
  const [refreshFailed, setRefreshFailed] = useState(false);
  useEffect(() => { setRefreshFailed(false); }, [appearance]);
  return <div data-high-refresh-rate-status={appearance.highRefreshRateApplication}>
    <p className="settings-row__note">
      {t(appearance.highRefreshRate.value ? "settings.appearance.highRefreshRateSavedOn" : "settings.appearance.highRefreshRateSavedOff")}
    </p>
    <p className="settings-row__note" role="status">
      {t(refreshFailed ? "settings.appearance.highRefreshRateRefreshFailed" : STATUS_MESSAGES[appearance.highRefreshRateApplication])}
    </p>
    <button type="button" disabled={refreshing} aria-label={t("settings.appearance.highRefreshRateRefreshLabel")}
      onClick={async () => {
        setRefreshing(true);
        setRefreshFailed(false);
        try { await onRefresh(); } catch { setRefreshFailed(true); }
        finally { setRefreshing(false); }
      }}>{t("settings.appearance.highRefreshRateRefresh")}</button>
  </div>;
}
