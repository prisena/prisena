import type { Formatters } from "../format";
import type { MessageKey } from "../i18n";
import { targetKindLabelKey } from "../formats/frontend/targetPresentation";
import type { OpenAttemptPhase, OpeningTarget, RemoteReadProgress } from "../types";

export const openPhaseLabels: Record<OpenAttemptPhase, MessageKey> = {
  bindingRevision: "workspace.openPhaseBinding",
  capturingMetadata: "workspace.openPhaseMetadata",
  capturingChildren: "workspace.openPhaseChildren",
  finalValidation: "workspace.openPhaseValidation",
  admission: "workspace.openPhaseAdmission",
  publishing: "workspace.openPhasePublishing",
  canceling: "workspace.openPhaseCanceling",
};

/**
 * What to call a target that has no name yet: its plugin manifest's name for
 * its kind, or a bare "Opening…".
 */
export function openingTargetLabel(target: OpeningTarget): MessageKey {
  return (target.targetKind ? targetKindLabelKey(target.targetKind) : null) ?? "workspace.openingTab";
}

/**
 * Whether a native file dialog is still choosing this Open's source.
 *
 * The distinction is the copy's, not decoration: only a picker Open is waiting
 * on the *user*, and only it should say so. A picker is exactly the Open that
 * nothing named and nothing can replay — its request is the dialog itself.
 */
export function awaitsNativeSelection(target: OpeningTarget): boolean {
  return target.sourceName === null && target.replay === null;
}

/** Same operation's delivered wire bytes and clock; never a budget limit or retained memory. */
export function averageOpenDownloadSpeed(remote: RemoteReadProgress | undefined): number | null {
  if (!remote || remote.elapsedMillis < 250) return null;
  const speed = remote.wireBodyBytes.completed * 1000 / remote.elapsedMillis;
  return Number.isFinite(speed) && speed >= 0 ? speed : null;
}

/**
 * Elapsed at a resolution a reader can follow.
 *
 * The shared `duration` prints hundredths, and this page repaints at up to
 * 4 Hz — so the one reading that proves an Open is still alive spent its
 * precision on a digit that flickers four times a second while the reader is
 * trying to decide whether anything is happening. The Open deadline caps at
 * 120 s, so whole seconds past ten cover the whole range this reading has.
 */
export function openElapsedText(millis: number, formats: Formatters): string {
  if (millis < 1_000) return formats.duration(millis);
  const seconds = millis / 1_000;
  return seconds < 10
    ? `${formats.decimal(seconds, 1)} s`
    : `${formats.number(Math.round(seconds))} s`;
}
