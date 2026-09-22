import { useEffect, useRef } from "react";
import { isTauri, type CredentialVaultAction, type CredentialVaultProjection } from "../../api";
import { useI18n, type MessageKey } from "../../i18n";

export function credentialProtectionLabel(
  vault: CredentialVaultProjection | null,
  t: (key: MessageKey) => string,
): string {
  if (!vault) return t("connections.vaultLoading");
  if (vault.cleanupRequired) return t("connections.vaultCleanupLabel");
  if (vault.state === "unavailable") return t("connections.vaultUnavailableLabel");
  if (vault.mode === "masterPassword") return t("connections.vaultMasterLabel");
  if (vault.mode === "defaultKey") return t("connections.vaultDefaultLabel");
  return t("connections.vaultUninitializedLabel");
}

export function CredentialVaultControls({
  vault, busy, failure, notice, onManage, onRefresh,
}: {
  vault: CredentialVaultProjection | null;
  busy: boolean;
  failure: string | null;
  notice: string | null;
  onManage(action: CredentialVaultAction): Promise<void>;
  onRefresh(): Promise<void>;
}) {
  const { t } = useI18n();
  const failureRef = useRef<HTMLDivElement>(null);
  useEffect(() => { if (failure) failureRef.current?.focus(); }, [failure]);
  const action = (id: CredentialVaultAction, label: MessageKey) => (
    <button type="button" key={id} disabled={busy} onClick={() => void onManage(id)}>
      {t(label)}
    </button>
  );
  return (
    <section className="connections-vault" aria-label={t("connections.vaultTitle")}>
      <div className={`connections-sidebar__notice${vault?.mode === "defaultKey" || vault?.cleanupRequired ? " is-warning" : ""}`}>
        <strong>{t("connections.vaultTitle")}</strong>
        <span data-vault-state={vault?.state ?? "loading"} data-vault-mode={vault?.mode ?? "none"}>
          {credentialProtectionLabel(vault, t)}
        </span>
        {vault?.mode === "defaultKey" && <span>{t("connections.vaultWeakWarning")}</span>}
        {vault?.cleanupRequired && <span>{t("connections.vaultCleanupWarning")}</span>}
        {vault?.state === "locked" && <span>{t("connections.vaultLockedNotice")}</span>}
        {vault?.state === "unlocked" && <span>{t("connections.vaultUnlockedNotice")}</span>}
        {vault?.state === "uninitialized" && <span>{t("connections.vaultSetupNotice")}</span>}
        <small>{t("connections.vaultRunningTasks")}</small>
        {!isTauri() && <small>{t("connections.vaultBrowserMock")}</small>}
      </div>
      {failure && <div ref={failureRef} className="connections-sidebar__notice is-error" role="alert" tabIndex={-1}>{failure}</div>}
      {notice && <div className="connections-sidebar__notice" role="status">{notice}</div>}
      <div className="connections-sidebar__actions">
        {vault?.state === "uninitialized" && action("initialize", "connections.vaultInitialize")}
        {vault?.state === "locked" && action("unlock", "connections.vaultUnlock")}
        {vault?.state === "unlocked" && vault.mode === "masterPassword" && <>
          {action("lock", "connections.vaultLock")}
          {action("changePassword", "connections.vaultChangePassword")}
          {action("useDefaultKey", "connections.vaultUseDefaultKey")}
        </>}
        {vault?.state === "unlocked" && vault.mode === "defaultKey"
          && action("enableMasterPassword", "connections.vaultEnableMasterPassword")}
        {vault && vault.state !== "uninitialized" && action("reset", "connections.vaultReset")}
        {vault?.state === "unlocked" && vault.cleanupRequired
          && action("retryCleanup", "connections.vaultRetryCleanup")}
        {vault?.state === "unavailable" && (
          <button type="button" disabled={busy} onClick={() => void onRefresh()}>{t("connections.refresh")}</button>
        )}
      </div>
    </section>
  );
}
