import type { GenerationFormatOptions } from "../types";
import { createDefaultGenerationFormatOptions, generationOptionProblems } from "../generator/formatOptions";
import { BUNDLED_GENERATION_FORMATS } from "../formats/generator/registry";

/** Prove the complete fixed shape before checking field and cross-field constraints. */
export function decodeGenerationFormatOptions(value: unknown): GenerationFormatOptions {
  const decoded = decodeShape(value, createDefaultGenerationFormatOptions(), "formatOptions") as GenerationFormatOptions;
  const invalid = generationOptionProblems(decoded, BUNDLED_GENERATION_FORMATS)[0];
  if (invalid) throw new Error(`Invalid generator option: ${invalid.format}.${invalid.key}`);
  return decoded;
}

function decodeShape(value: unknown, template: unknown, label: string): unknown {
  if (typeof template === "number") {
    if (typeof value !== "number" || !Number.isFinite(value)) throw new Error(`Invalid ${label}`);
    return value;
  }
  if (typeof template === "boolean" || typeof template === "string") {
    if (typeof value !== typeof template) throw new Error(`Invalid ${label}`);
    return value;
  }
  if (!value || typeof value !== "object" || Array.isArray(value) || !template || typeof template !== "object") throw new Error(`Invalid ${label}`);
  const raw = value as Record<string, unknown>;
  const schema = template as Record<string, unknown>;
  const fields = Object.keys(schema);
  if (Object.keys(raw).length !== fields.length || fields.some((field) => !Object.hasOwn(raw, field))) throw new Error(`Invalid ${label} fields`);
  return Object.fromEntries(fields.map((field) => [field, decodeShape(raw[field], schema[field], `${label}.${field}`)]));
}
