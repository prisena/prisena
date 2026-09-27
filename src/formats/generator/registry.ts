import type { GenerationFormat } from "../../types";
import { BUNDLED_FORMAT_GENERATOR_CONTRIBUTIONS } from "./bundled.generated";
import type { AnyFormatGeneratorContribution } from "./types";

const contributions = new Map<GenerationFormat, AnyFormatGeneratorContribution>();
for (const contribution of BUNDLED_FORMAT_GENERATOR_CONTRIBUTIONS) {
  if (contributions.has(contribution.format)) {
    throw new Error(`Duplicate Generator contribution for ${contribution.format}`);
  }
  contributions.set(
    contribution.format,
    Object.freeze({ ...contribution }),
  );
}

/** The selected Generate formats, in the generated registration's order. */
export const BUNDLED_GENERATION_FORMATS: readonly GenerationFormat[] = Object.freeze([...contributions.keys()]);

export function bundledFormatGeneratorContribution(
  format: GenerationFormat,
): AnyFormatGeneratorContribution | undefined {
  return contributions.get(format);
}
