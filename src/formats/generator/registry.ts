import type { GenerationFormat } from "../../types";
import { BUNDLED_FORMAT_GENERATOR_CONTRIBUTIONS } from "./bundled.generated";
import type {
  AnyFormatGeneratorContribution,
  FormatGeneratorContribution,
} from "./types";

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

export function bundledFormatGeneratorContribution<Format extends GenerationFormat>(
  format: Format,
): FormatGeneratorContribution<Format> | undefined {
  return contributions.get(format) as FormatGeneratorContribution<Format> | undefined;
}
