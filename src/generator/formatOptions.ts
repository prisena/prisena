import type { MessageKey } from "../i18n";
import type {
  GenerationFormat,
  GenerationFormatOptions,
  GenerationOptionValues,
} from "../types";
import {
  BUNDLED_GENERATION_FORMATS,
  bundledFormatGeneratorContribution,
} from "../formats/generator/registry";
import type { GenerationOptionField } from "../formats/generator/types";
import { formatLabelKey } from "../formats/frontend/targetPresentation";

export type { GenerationOptionField } from "../formats/generator/types";

/**
 * Every Generate format's options come from its selected Generator
 * contribution: label, note, fields, defaults and cross-field validation.
 * Nothing here names a format; a format without a selected contribution has
 * no editable options.
 */
export function generationFormatLabelKey(format: GenerationFormat): MessageKey {
  return bundledFormatGeneratorContribution(format)?.label ?? formatLabelKey(format) ?? "generator.format";
}

export function generationOptionNoteKey(format: GenerationFormat): MessageKey | null {
  return bundledFormatGeneratorContribution(format)?.note ?? null;
}

/** Only these statically declared native options can be edited or projected. */
export function generationOptionFields(format: GenerationFormat): readonly GenerationOptionField[] {
  return bundledFormatGeneratorContribution(format)?.fields ?? [];
}

export function createDefaultGenerationFormatOptions(): GenerationFormatOptions {
  return Object.fromEntries(BUNDLED_GENERATION_FORMATS.flatMap((format) => {
    const contribution = bundledFormatGeneratorContribution(format);
    return contribution ? [[format, contribution.createDefaultOptions()]] : [];
  }));
}

export function generationOptionId(format: GenerationFormat, key: string): string { return `${format}.${key}`; }

export function readGenerationOption(options: GenerationFormatOptions, format: GenerationFormat, key: string): unknown {
  return options[format]?.[key];
}

/** Keys always come from the fixed field list, never from a native property map. */
export function setGenerationOption(options: GenerationFormatOptions, format: GenerationFormat, key: string, value: string | number | boolean): GenerationFormatOptions {
  if (!generationOptionFields(format).some((field) => field.key === key)) throw new Error("Unknown generation option");
  const values = options[format];
  if (values === undefined) throw new Error("Unknown generation format");
  const next: GenerationOptionValues = { ...values, [key]: value };
  return { ...options, [format]: next };
}

export interface GenerationOptionProblem {
  format: GenerationFormat;
  key: string;
  message: MessageKey;
  min?: number;
  max?: number;
  special?: number;
}

export function generationOptionProblems(options: GenerationFormatOptions, selected: readonly GenerationFormat[]): GenerationOptionProblem[] {
  const problems: GenerationOptionProblem[] = [];
  for (const format of selected) {
    for (const field of generationOptionFields(format)) {
      const value = readGenerationOption(options, format, field.key);
      if (field.kind === "number") {
        if (typeof value !== "number" || !Number.isFinite(value) || (field.integer && !Number.isSafeInteger(value))
          || value !== field.special && (value < field.min || value > field.max)) {
          problems.push({ format, key: field.key, message: field.special !== undefined ? "generator.options.specialRange" : field.integer ? "generator.options.integerRange" : "generator.options.decimalRange", min: field.min, max: field.max, special: field.special });
        }
      } else if (field.kind === "toggle" ? typeof value !== "boolean" : !field.choices.some((choice) => choice.value === value)) {
        problems.push({ format, key: field.key, message: "generator.options.invalidChoice" });
      }
    }
    const values = options[format];
    const contribution = bundledFormatGeneratorContribution(format);
    if (contribution && values) {
      problems.push(...contribution.validate(values).map((problem) => ({ format, ...problem })));
    }
  }
  return problems;
}

export function resolveGenerationFormatOptions(options: GenerationFormatOptions, numericInputs: Readonly<Record<string, string>>, selected: readonly GenerationFormat[]) {
  let resolved = createDefaultGenerationFormatOptions();
  for (const format of selected) {
    for (const field of generationOptionFields(format)) {
      let value = readGenerationOption(options, format, field.key);
      const input = numericInputs[generationOptionId(format, field.key)];
      if (field.kind === "number" && input !== undefined) {
        value = /^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i.test(input.trim()) ? Number(input.trim()) : Number.NaN;
      }
      if (typeof value === "string" || typeof value === "number" || typeof value === "boolean") resolved = setGenerationOption(resolved, format, field.key, value);
    }
  }
  return { options: resolved, problems: generationOptionProblems(resolved, selected) };
}

export function sameGenerationFormatOptions(left: GenerationFormatOptions, right: GenerationFormatOptions): boolean {
  return BUNDLED_GENERATION_FORMATS.every((format) => generationOptionFields(format).every((field) => Object.is(readGenerationOption(left, format, field.key), readGenerationOption(right, format, field.key))));
}
