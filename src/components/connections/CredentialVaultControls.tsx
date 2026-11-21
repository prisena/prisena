import { useEffect, useId, useRef, useState } from "react";
import type { CredentialVaultAction, CredentialVaultProjection } from "../../generated/wire/types";
import { useI18n, type MessageKey } from "../../i18n";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import "./credentialVaultControls.css";

function credentialProtectionLabel(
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
  vault, native, busy, failure, notice, onManage, onRefresh,
}: {
  vault: CredentialVaultProjection | null;
  native: boolean;
  busy: boolean;
  failure: string | null;
  notice: string | null;
  onManage(action: CredentialVaultAction): Promise<void>;
  onRefresh(): Promise<void>;
}) {
  const { t } = useI18n();
  const [expanded, setExpanded] = useState(false);
  const managementId = useId();
  const disclosureRef = useRef<HTMLButtonElement>(null);
  const failureRef = useRef<HTMLDivElement>(null);
  useEffect(() => { if (failure) failureRef.current?.focus(); }, [failure]);
  const action = (id: CredentialVaultAction, label: MessageKey, className?: string) => (
    <button type="button" key={id} className={className} disabled={busy || !native} onClick={() => void onManage(id)}>
      {t(label)}
    </button>
  );
  const protectionLabel = credentialProtectionLabel(vault, t);
  const lockLabel = vault?.mode === "masterPassword" && (vault.state === "locked" || vault.state === "unlocked")
    ? t(vault.state === "locked" ? "connections.vaultLockedShort" : "connections.vaultUnlockedShort")
    : null;
  const cleanupAvailable = vault?.state === "unlocked" && (vault.cleanupRequired || vault.keytabCleanupPending);
  const primaryAction = vault?.state === "uninitialized"
    ? action("initialize", "connections.vaultInitialize", "is-primary")
    : vault?.state === "locked"
      ? action("unlock", "connections.vaultUnlock", "is-primary")
      : cleanupAvailable
        ? action("retryCleanup", vault.keytabCleanupPending ? "connections.vaultRetryCredentialCleanup" : "connections.vaultRetryCleanup", "is-primary")
        : vault?.state === "unlocked" && vault.mode === "defaultKey"
          ? action("enableMasterPassword", "connections.vaultEnableMasterPassword", "is-primary")
          : vault?.state === "unavailable"
            ? <button type="button" disabled={busy || !native} onClick={() => void onRefresh()}>{t("connections.vaultRefresh")}</button>
            : null;
  return (
    <section className="connections-vault" aria-label={t("connections.vaultTitle")} aria-busy={busy}>
      <button
        ref={disclosureRef}
        type="button"
        className="connections-vault__summary"
        aria-label={`${t("connections.vaultManage")} · ${protectionLabel}${lockLabel ? ` · ${lockLabel}` : ""}`}
        aria-expanded={expanded}
        aria-controls={managementId}
        onClick={() => setExpanded(!expanded)}
      >
        <span className="connections-vault__summary-copy">
          <span className="connections-vault__heading">
            <strong>{t("connections.vaultTitle")}</strong>
            {lockLabel && <span className="connections-vault__lock-state">{lockLabel}</span>}
          </span>
          <span
            className={`connections-vault__mode${vault?.mode === "defaultKey" || vault?.cleanupRequired ? " is-warning" : ""}`}
            data-vault-state={vault?.state ?? "loading"}
            data-vault-mode={vault?.mode ?? "none"}
          >{protectionLabel}</span>
        </span>
        <WorkbenchIcon name={expanded ? "chevronDown" : "chevron"} />
      </button>
      {(vault?.mode === "defaultKey" || vault?.cleanupRequired || vault?.keytabCleanupPending) && (
        <div className="connections-sidebar__notice is-warning">
          {vault.mode === "defaultKey" && <span>{t("connections.vaultWeakWarningCompact")}</span>}
          {vault.cleanupRequired && <span>{t("connections.vaultCleanupWarning")}</span>}
          {vault.keytabCleanupPending && <span>{t("connections.vaultKeytabCleanupPending")}</span>}
        </div>
      )}
      {failure && <div ref={failureRef} className="connections-sidebar__notice is-error" role="alert" tabIndex={-1}>{failure}</div>}
      {notice && <p className={expanded ? "connections-vault__feedback" : "visually-hidden"} role="status">{notice}</p>}
      {primaryAction && <div className="connections-sidebar__actions">{primaryAction}</div>}
      {expanded && (
        <div
          id={managementId}
          className="connections-vault__management"
          onKeyDown={(event) => {
            if (event.key !== "Escape") return;
            event.stopPropagation();
            setExpanded(false);
            disclosureRef.current?.focus();
          }}
        >
          <div className="connections-vault__explanation">
            {vault?.state === "locked" && <p>{t("connections.vaultLockedNotice")}</p>}
            {vault?.state === "unlocked" && <p>{t("connections.vaultUnlockedNotice")}</p>}
            {vault?.state === "uninitialized" && <p>{t("connections.vaultSetupNotice")}</p>}
            <p>{t("connections.vaultRunningTasks")}</p>
            {!native && <p>{t("connections.vaultBrowserMock")}</p>}
          </div>
          {vault?.state === "unlocked" && vault.mode === "masterPassword" && (
            <div className="connections-sidebar__actions connections-vault__secondary-actions">
              {action("lock", "connections.vaultLock")}
              {action("changePassword", "connections.vaultChangePassword")}
              {action("useDefaultKey", "connections.vaultUseDefaultKey")}
            </div>
          )}
          {cleanupAvailable && vault?.mode === "defaultKey" && (
            <div className="connections-sidebar__actions">
              {action("enableMasterPassword", "connections.vaultEnableMasterPassword")}
            </div>
          )}
          {(vault?.state === "locked" || vault?.state === "unlocked") && (
            <div className="connections-sidebar__actions connections-vault__reset">
              {action("reset", "connections.vaultReset", "is-danger")}
            </div>
          )}
        </div>
      )}
    </section>
  );
}
