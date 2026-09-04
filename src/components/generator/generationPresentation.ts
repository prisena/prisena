import type { MessageKey } from "../../i18n";
import type { GenerationFormat, GenerationPhase, GenerationScaleFactor, GenerationSnapshot } from "../../types";
import { GENERATION_FORMAT_LABELS } from "../../generator/formatOptions";

/**
 * The words every generation surface shares — the sidebar flow, the
 * generation Tab, the Tab strip and the Command Center — so a phase or a
 * format cannot be named two ways depending on which of them is reading it.
 */
export const GENERATION_PHASE_LABELS: Record<GenerationPhase, MessageKey> = {
  preparing: "generator.preparing",
  generating: "generator.generating",
  finalizing: "generator.finalizing",
  completed: "generator.completed",
  canceling: "generator.canceling",
  canceled: "generator.canceled",
  failed: "generator.failed",
};

export const GENERATION_SCALE_LABELS: Record<GenerationScaleFactor, MessageKey> = {
  "0.001": "generator.scaleTiny",
  "0.01": "generator.scaleSmall",
  "0.1": "generator.scaleMedium",
  "1": "generator.scaleLarge",
};

export function generationPhaseLabelKey(phase: GenerationPhase): MessageKey {
  return GENERATION_PHASE_LABELS[phase];
}

export function generationFormatLabelKey(format: GenerationFormat): MessageKey {
  return GENERATION_FORMAT_LABELS[format];
}

/**
 * The four steps a generation walks, and the one this snapshot is on.
 *
 * Cancellation and failure are not steps: they are how a walk ends early, so
 * the rail keeps the step the walk had reached and the phase tag says how it
 * ended. `completed` is past the last step, which is why it maps to `4`.
 */
export const GENERATION_STEPS = ["prepare", "generate", "finalize", "publish"] as const;
export type GenerationStep = (typeof GENERATION_STEPS)[number];

export const GENERATION_STEP_LABELS: Record<GenerationStep, MessageKey> = {
  prepare: "generator.step.prepare",
  generate: "generator.step.generate",
  finalize: "generator.step.finalize",
  publish: "generator.step.publish",
};

export function generationStepIndex(snapshot: GenerationSnapshot): number {
  switch (snapshot.phase) {
    case "preparing": return 0;
    case "generating": return 1;
    case "finalizing": return 2;
    case "completed": return 4;
    case "canceling":
    case "canceled":
    case "failed":
      // The step the walk had reached when it stopped, read from what it had
      // done rather than from the phase, which no longer names a step.
      return snapshot.completedOutputs >= snapshot.totalOutputs && snapshot.totalOutputs > 0
        ? 2
        : snapshot.currentTable !== null || snapshot.completedOutputs > 0 ? 1 : 0;
  }
}

/** Whether the walk ended without publishing: a rail drawn in the warning tone. */
export function generationEndedEarly(phase: GenerationPhase): boolean {
  return phase === "canceling" || phase === "canceled" || phase === "failed";
}
