/**
 * The derivation moved to the compiler.
 *
 * `scripts/semantic-marks/oklab.ts` is where it lives now, because it is the
 * algorithm that produces the shipped colour tokens and ADR-0098 wants one
 * truth per thing. The prototypes keep importing it from here so the sketches
 * and the product cannot disagree about what a seed derives to.
 */
export { deriveTargetColour, contrastRatio, hexToRgb } from "../../scripts/semantic-marks/oklab";
