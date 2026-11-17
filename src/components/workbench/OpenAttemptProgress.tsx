import { measureUiAction } from "../../performance/uiActionPerformance";
import { isMessageKey, useI18n, type MessageKey } from "../../i18n";
import { FailureDetails, failureHeadline } from "./FailureDetails";
import { selectedManifestForPlugin, selectedManifestForTargetKind } from "../../formats/frontend/catalog";
import { useLayoutEffect, useRef } from "react";
import { pluginRenderPerformance } from "../../api/pluginRenderPerformance";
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
import { metricVisual } from "../document/documentIcons";
import { navigationScrollKey } from "../../workbench/navigationScroll";
import { useWorkbenchPane } from "./WorkbenchProjectionContext";
import { useNavigationScroll } from "./useNavigationScroll";

/**
 * The unit the Open's producing plugin declares its local metadata capture
 * counts in (`open.progress` in its `plugin.json`), or `null` when it names
 * none this build can say. The producer is the plugin the attempt reports,
 * else the target kind's selected plugin.
 */
function openProgressUnit(tab: OpeningTabBinding): { label: MessageKey; detail: MessageKey; icon: string } | null {
  const producer = tab.attempt?.snapshot?.plugin?.pluginId;
  const manifest = (producer === undefined ? undefined : selectedManifestForPlugin(producer))
    ?? (tab.target.targetKind === null ? undefined : selectedManifestForTargetKind(tab.target.targetKind));
  const progress: { readonly label: string; readonly detail: string; readonly icon: string } | null | undefined
    = manifest?.open.progress;
  if (!progress || !isMessageKey(progress.label) || !isMessageKey(progress.detail)) return null;
  return { label: progress.label, detail: progress.detail, icon: progress.icon };
}

/** One source Open, inside its own Tab. Unknown readings stay unknown. */
export function OpenAttemptProgress({ tab, onCancel, onClose, onRetry }: {
  tab: OpeningTabBinding;
  onCancel(): void;
  onClose(): void;
  onRetry(): void;
}) {
  const { t, formats } = useI18n();
  const { scrollMemory } = useWorkbenchPane();
  const scrollRef = useRef<HTMLDivElement>(null);
  useNavigationScroll(scrollRef, scrollMemory, navigationScrollKey(tab));
  const failed = tab.failure !== null;
  const feedbackKey = !failed && tab.target.targetKind !== null
    ? `feedback:${tab.openRequestId}` : undefined;
  useLayoutEffect(() => feedbackKey
    ? pluginRenderPerformance.committed(feedbackKey) : undefined, [feedbackKey]);
  const snapshot = tab.attempt?.snapshot;
  const copy = snapshot?.sourceCopyProgress;
  const copiedBytes = copy?.completed
    ?? (copy?.state !== "copyingSource" && copy?.state !== "canceling" ? copy?.total : undefined);
  const openingCopy = tab.target.copyServer !== undefined || copy !== undefined;
  const progress = snapshot?.progress ?? undefined;
  const queued = snapshot?.status === "queued";
  // Which readings this Open *has* is declared by whoever asked for it; what
  // they currently say arrives a poll later. Keying the set on the ledger made
  // every remote Open draw three claims and then four part-way through the same
  // read, moving the page's one control out from under the pointer — so the set
  // is fixed from the first frame and an unread value is `—`, exactly as it is
  // for every other reading here.
  const isRemote = tab.target.remote && !openingCopy;
  const remote = isRemote ? snapshot?.remoteReadProgress : undefined;
  const canceling = tab.closing || progress?.cancelRequested || snapshot?.status === "canceling";
  const awaitingSelection = awaitsNativeSelection(tab.target);
  const phase = failed ? t("workspace.openFailed")
    : canceling ? t("workspace.openPhaseCanceling")
    : openingCopy ? copy?.state === "copyingSource" && (copy.completed === undefined || copy.total === undefined || copy.completed !== copy.total)
      ? t("storageBrowser.copy.copying", {
          server: tab.target.copyServer || t("storageBrowser.copy.serverUnknown"),
          done: copy.completed === undefined ? "—" : formats.bytes(Number(copy.completed)),
          total: copy.total === undefined ? "—" : formats.bytes(Number(copy.total)),
        })
      : t("storageBrowser.copy.opening")
    : queued ? t("workspace.openQueued")
    : progress ? t(openPhaseLabels[progress.phase])
    : t(awaitingSelection ? "workspace.openWaiting" : "workspace.openConnecting");
  const named = tab.target.sourceName;
  const title = named ?? t(openingTargetLabel(tab.target));
  const speed = averageOpenDownloadSpeed(remote);
  // The held reading and which one it was both arrive from the reducer, which
  // is where ADR-0116's "hold the last count that meant something" now lives.
  const held = tab.heldPhaseUnits;
  // A local metadata capture's count is in the unit its plugin declares for
  // its Open (Row Groups for Parquet), under that level's icon and tone; any
  // other count is the phase's processed items.
  const unit = held?.metadataCapture ? openProgressUnit(tab) : null;
  const unitsClaim: AccountClaim = unit !== null
    ? {
        id: "items", ...metricVisual(unit.icon, { icon: "schema", tone: "file" }),
        label: t(unit.label),
        value: unitsText(held, formats),
        of: t(unit.detail),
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
  const message = tab.failure ? failureHeadline(tab.failure, t, snapshot?.plugin?.pluginId)
    : (canceling ? t("workspace.openCancelDraining")
    : tab.attempt?.cancelRequest === "rejected" ? t("workspace.openCancelRejected")
    : openingCopy ? t("storageBrowser.copy.help")
    : queued ? t(snapshot?.waitReason === "query" ? "workspace.openQueuedQuery" : "workspace.openQueuedReaders")
    : progress ? t("workspace.openReadingHelp")
    : t(awaitingSelection ? "workspace.openWaitingHelp" : "workspace.openConnectingHelp"));

  const report = (
    <>
      <div className={`opening-page__status-heading${openingCopy ? " is-copy" : ""}`}>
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
      {tab.failure && <FailureDetails failure={tab.failure} />}
    </>
  );

  return (
    <div
      ref={scrollRef}
      className={`opening-page session-page-scroll is-flow ${isRemote ? "is-remote" : "is-local"}`}
      data-open-request-id={tab.openRequestId}
      aria-busy={failed ? undefined : true}
    >
      <div className="session-page-content is-flow">
        <AccountGridPage
          className="opening-page__account"
          identity={<AccountSubjectBar
            icon={tab.target.targetKind ? targetKindIcon(tab.target.targetKind) : "dataFile"}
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
              onClick={(event) => measureUiAction(failed ? "tab" : "cancel",event.nativeEvent,failed ? onClose : onCancel)}
            >
              <span className="account-action__icon" aria-hidden="true"><WorkbenchIcon name="close" /></span>
              <span className="account-action__label">{t(failed ? "workspace.openClose" : canceling ? "workspace.openCanceling" : "workspace.openCancel")}</span>
            </button>
          </>}
          claims={failed ? undefined : openingCopy ? [
            { id: "copy-bytes", icon: "dataFile", tone: "file", label: t("storageBrowser.copy.bytes"),
              value: copiedBytes === undefined ? "—" : formats.bytes(Number(copiedBytes)),
              of: t("storageBrowser.copy.bytesDetail") },
          ] : queued ? [
            { id: "position", icon: "outline", tone: "file", label: t("workspace.openQueuePosition"), value: snapshot.queuePosition === undefined ? "—" : formats.number(snapshot.queuePosition), of: t("workspace.openQueuePositionDetail") },
            { id: "wait", icon: "run", tone: "file", label: t("workspace.openQueueWait"), value: snapshot.waitingMillis === undefined ? "—" : openElapsedText(snapshot.waitingMillis, formats), of: t("workspace.openQueueWaitDetail") },
          ] : claims}
        >
          <section className="opening-page__status" aria-label={t("workspace.openStatus")}>
            {/* A failed Open states its reason here but does not announce it
              * here: the page only exists while its Tab is the active one, and
              * the shell's own alert is what reaches a reader who took the
              * page's advice and switched Tabs while it opened. */}
            {failed ? report
              : <div role="status" aria-live="polite" aria-atomic="true">{report}</div>}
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
