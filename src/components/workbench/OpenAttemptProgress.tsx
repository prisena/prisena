import { useI18n } from "../../i18n";
import { useLayoutEffect, type ComponentType } from "react";
import { pluginRenderPerformance } from "../../api/pluginRenderPerformance";
import type { PluginOpenLoadingPresentation } from "../../formats/frontend/pluginCapabilities";
import type { OpeningPhaseUnits, OpeningTabBinding } from "../../types";
import {
  averageOpenDownloadSpeed,
  awaitsNativeSelection,
  openElapsedText,
  openingTargetLabel,
  openPhaseLabels,
} from "../../workbench/openAttemptPresentation";
import { AccountGridPage, AccountSubjectBar } from "../primitives/AccountGridPage";
import { AccountAction } from "../primitives/AccountAction";
import type { AccountClaim } from "../primitives/accountEvidence";
import { Spinner } from "../primitives/Spinner";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { targetKindIcon } from "../primitives/targetKindIcon";

/** One source Open, inside its own Tab. Unknown readings stay unknown. */
export function OpenAttemptProgress({ tab, onCancel, onClose, onRetry, StatusContent }: {
  tab: OpeningTabBinding;
  onCancel(): void;
  onClose(): void;
  onRetry(): void;
  StatusContent?: ComponentType<PluginOpenLoadingPresentation>;
}) {
  const { t, formats } = useI18n();
  const failed = tab.failure !== null;
  const feedbackKey = !failed && tab.target.targetKind === "parquetFile"
    ? `feedback:${tab.openRequestId}` : undefined;
  useLayoutEffect(() => feedbackKey
    ? pluginRenderPerformance.committed(feedbackKey) : undefined, [feedbackKey]);
  const snapshot = tab.attempt?.snapshot;
  const progress = snapshot?.progress ?? undefined;
  const queued = snapshot?.status === "queued";
  // Which readings this Open *has* is declared by whoever asked for it; what
  // they currently say arrives a poll later. Keying the set on the ledger made
  // every remote Open draw three claims and then four part-way through the same
  // read, moving the page's one control out from under the pointer — so the set
  // is fixed from the first frame and an unread value is `—`, exactly as it is
  // for every other reading here.
  const isRemote = tab.target.remote;
  const remote = isRemote ? snapshot?.remoteReadProgress : undefined;
  const canceling = tab.closing || progress?.cancelRequested || snapshot?.status === "canceling";
  const awaitingSelection = awaitsNativeSelection(tab.target);
  const phase = failed ? t("workspace.openFailed")
    : canceling ? t("workspace.openPhaseCanceling")
    : queued ? t("workspace.openQueued")
    : progress ? t(openPhaseLabels[progress.phase])
    : t(awaitingSelection ? "workspace.openWaiting" : "workspace.openConnecting");
  const named = tab.target.sourceName;
  const title = named ?? t(openingTargetLabel(tab.target));
  const speed = averageOpenDownloadSpeed(remote);
  // The held reading and which one it was both arrive from the reducer, which
  // is where ADR-0116's "hold the last count that meant something" now lives.
  const held = tab.heldPhaseUnits;
  const unitsClaim: AccountClaim = held?.rowGroups
    ? {
        id: "items", icon: "rowGroup", tone: "row-group",
        label: t("workspace.openRowGroups"),
        value: unitsText(held, formats),
        of: t("workspace.openRowGroupsDetail"),
      }
    : {
        id: "items", icon: "schema", tone: "file",
        label: t("workspace.openPhaseItems"),
        value: unitsText(held, formats),
        of: t("workspace.openPhaseItemsDetail"),
      };
  const claims: AccountClaim[] = [
    {
      id: "read-bytes", icon: "dataFile", tone: "file",
      label: t(isRemote ? "workspace.openDownloaded" : "workspace.openMetadataRequested"),
      value: isRemote
        ? remote ? formats.bytes(remote.wireBodyBytes.completed) : "—"
        : progress && progress.metadataSourceReadBytes !== null
          ? formats.bytes(progress.metadataSourceReadBytes)
          : "—",
      of: t(isRemote ? "workspace.openDownloadedDetail" : "workspace.openMetadataRequestedDetail"),
    },
    // `arrowDown` rather than a second `run`: `workbench.run` means "Run the
    // query", and one strip printing the same play triangle for download speed
    // and for a stopwatch says neither.
    ...(isRemote ? [{
      id: "read-speed", icon: "arrowDown" as const, tone: "file" as const,
      label: t("workspace.openAverageSpeed"),
      value: speed === null ? "—" : t("workspace.openBytesPerSecond", { bytes: formats.bytes(speed) }),
      of: t("workspace.openAverageSpeedDetail"),
    }] : []),
    unitsClaim,
    {
      id: "elapsed", icon: "run", tone: "file",
      label: t("workspace.openElapsed"),
      value: progress ? openElapsedText(progress.elapsedMillis, formats) : "—",
      // The Open deadline is the one whole an elapsed reading genuinely has:
      // an attempt that reaches it fails rather than loading partially. It is
      // the setting this attempt started under, never a later edit.
      of: tab.deadlineSeconds === null
        ? t("workspace.openElapsedDetail")
        : t("workspace.openElapsedBudget", {
            budget: openElapsedText(tab.deadlineSeconds * 1000, formats),
          }),
    },
  ];
  const message = tab.failure ?? (canceling ? t("workspace.openCancelDraining")
    : tab.attempt?.cancelRequest === "rejected" ? t("workspace.openCancelRejected")
    : queued ? t(snapshot?.waitReason === "query" ? "workspace.openQueuedQuery" : "workspace.openQueuedReaders")
    : progress ? t("workspace.openReadingHelp")
    : t(awaitingSelection ? "workspace.openWaitingHelp" : "workspace.openConnectingHelp"));

  const report = (
    <>
      <div className="opening-page__status-heading">
        <span className="opening-page__indicator" aria-hidden="true">
          {failed ? <WorkbenchIcon name="error" /> : queued ? <span className="opening-queued-icon" /> : <Spinner />}
        </span>
        <strong>{phase}</strong>
        {/* Ambient, and deliberately outside what the live region announces:
          * a constant inside an atomic region is re-read on every phase
          * change, and during a drain it also contradicts the heading. */}
        {!failed && !canceling && !queued && (
          <span className="opening-page__live" aria-hidden="true">
            {t("workspace.openInProgress")}
          </span>
        )}
      </div>
      {!failed && !queued && <div className="opening-page__activity" aria-hidden="true"><span /></div>}
      <p className={failed ? "opening-page__failure" : undefined}>{message}</p>
    </>
  );

  return (
    <div
      className={`opening-page session-page-scroll is-flow ${isRemote ? "is-remote" : "is-local"}`}
      data-open-request-id={tab.openRequestId}
      aria-busy={failed ? undefined : true}
    >
      <div className="session-page-content is-flow">
        <AccountGridPage
          className="opening-page__account"
          identity={<AccountSubjectBar
            icon={tab.target.targetKind ? targetKindIcon[tab.target.targetKind] : "dataFile"}
            tone="file"
            // Once the source has a name, the band's eyebrow is free to say what
            // *kind* of thing it is, which is what every peer identity bar puts
            // there. Only an unnamed Open spends it on the activity, because
            // there the label is already carrying the heading.
            kind={named ? t(openingTargetLabel(tab.target)) : t("workspace.openingSource")}
            name={title}
            address={tab.target.sourcePath ?? undefined}
          />}
          actions={<>
            {failed && tab.target.replay !== null && (
              <AccountAction
                kind="retry"
                label={t("workspace.openRetry")}
                onInvoke={onRetry}
              />
            )}
            <button
              type="button"
              className="account-action"
              disabled={!failed && !tab.cancellable}
              title={!failed && !tab.cancellable ? t("workspace.openCancelUnavailable") : undefined}
              onClick={failed ? onClose : onCancel}
            >
              <span className="account-action__icon" aria-hidden="true"><WorkbenchIcon name="close" /></span>
              <span className="account-action__label">{t(failed ? "workspace.openClose" : canceling ? "workspace.openCanceling" : "workspace.openCancel")}</span>
            </button>
          </>}
          claims={failed ? undefined : queued ? [
            { id: "position", icon: "outline", tone: "file", label: t("workspace.openQueuePosition"), value: snapshot.queuePosition === undefined ? "—" : formats.number(snapshot.queuePosition), of: t("workspace.openQueuePositionDetail") },
            { id: "wait", icon: "run", tone: "file", label: t("workspace.openQueueWait"), value: snapshot.waitingMillis === undefined ? "—" : openElapsedText(snapshot.waitingMillis, formats), of: t("workspace.openQueueWaitDetail") },
          ] : claims}
        >
          <section className="opening-page__status" aria-label={t("workspace.openStatus")}>
            {/* A failed Open states its reason here but does not announce it
              * here: the page only exists while its Tab is the active one, and
              * the shell's own alert is what reaches a reader who took the
              * page's advice and switched Tabs while it opened. */}
            {failed ? StatusContent
              ? <StatusContent phase={phase} message={message} state="failed" /> : report
              : <div role="status" aria-live="polite" aria-atomic="true">
                {StatusContent
                  ? <StatusContent phase={phase} message={message}
                    state={canceling ? "canceling" : queued ? "queued" : "running"} />
                  : report}
              </div>}
            {isRemote && !queued && <dl className="opening-page__details">
              <div>
                <dt>{t("workspace.openRequests")}</dt>
                <dd>{remote ? formats.number(remote.logicalRequests.completed) : "—"}</dd>
              </div>
              <div>
                <dt>{t("workspace.openCacheHits")}</dt>
                <dd>{remote ? formats.number(remote.cacheHitRequests) : "—"}</dd>
              </div>
            </dl>}
          </section>
        </AccountGridPage>
      </div>
    </div>
  );
}

function unitsText(
  held: OpeningPhaseUnits | null,
  formats: ReturnType<typeof useI18n>["formats"],
): string {
  if (!held) return "—";
  return held.totalUnits === null
    ? formats.number(held.completedUnits)
    : `${formats.number(held.completedUnits)} / ${formats.number(held.totalUnits)}`;
}
