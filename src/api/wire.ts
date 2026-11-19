/**
 * The one way a value from the native boundary becomes a typed value
 * (ADR-0155 decision 6).
 *
 * Every type that crosses the WebView boundary is defined once in Rust; its
 * TypeScript type and standalone validator are generated into
 * `src/generated/wire/` (`bun run wire:write`). A reply is proven by its
 * generated validator, then by the explicit bounds JSON Schema cannot state
 * (UTF-8 byte lengths, cross-field and cross-reference rules, request
 * correlation), and only then used. Nothing here performs I/O.
 */
import type { DeveloperDetailV1 } from "../generated/wire/types";
import type { WireValidationIssue, WireValidator } from "../generated/wire/validators";
import { measurePluginPerformance, type PluginPayloadPerformance } from "./pluginPerformance";

export type { WireValidationIssue, WireValidator } from "../generated/wire/validators";

export function developerDetailWithinBounds(detail: DeveloperDetailV1): boolean {
  return utf8ByteLength(detail.message) <= 2 * 1024
    && (!detail.unclassified || !/[\t\r\n]/u.test(detail.message));
}

/** A reply that does not match its Rust type, or one of its explicit bounds. */
export class WireValidationError extends Error {
  /** What was being decoded, e.g. "Job snapshot". */
  readonly subject: string;
  /** The generated validator's first failure; `null` for an explicit bound. */
  readonly issue: WireValidationIssue | null;

  constructor(subject: string, detail: string, issue: WireValidationIssue | null = null) {
    super(`${subject} ${detail}`);
    this.name = "WireValidationError";
    this.subject = subject;
    this.issue = issue;
  }
}

/** One schema failure as a sentence: what the schema required, and where. */
export function describeWireIssue(issue: WireValidationIssue | null | undefined): string {
  if (!issue) return "does not match its schema";
  const where = issue.instancePath === "" ? "" : ` at ${issue.instancePath}`;
  const params = issue.params;
  const value = (name: string) => String(params[name]);
  let detail: string;
  switch (issue.keyword) {
    case "type": detail = `must be ${value("type")}`; break;
    case "required": detail = `is missing ${value("missingProperty")}`; break;
    case "additionalProperties": detail = `has the undeclared field ${value("additionalProperty")}`; break;
    case "enum": detail = "is not one of its allowed values"; break;
    case "const": detail = `must be ${JSON.stringify(params.allowedValue)}`; break;
    case "maxLength": detail = `must have at most ${value("limit")} characters`; break;
    case "minLength": detail = `must have at least ${value("limit")} characters`; break;
    case "maxItems": detail = `exceeds its bound of ${value("limit")} items`; break;
    case "minItems": detail = `must have at least ${value("limit")} items`; break;
    case "maximum": detail = `must be at most ${value("limit")}`; break;
    case "minimum": detail = `must be at least ${value("limit")}`; break;
    case "pattern": detail = "does not match its pattern"; break;
    case "discriminator":
      detail = params.error === "tag"
        ? `has no string ${value("tag")}`
        : `names an unknown ${value("tag")} ${JSON.stringify(params.tagValue)}`;
      break;
    case "oneOf":
    case "anyOf": detail = "matches none of its allowed shapes"; break;
    default: detail = `fails ${issue.keyword}`;
  }
  return `${detail}${where}`;
}

/** Explicit bounds a generated validator cannot state. */
export interface WireBounds<T> {
  /** UTF-8 bytes the encoded payload may occupy; checked before parsing. */
  readonly maxBytes?: number;
  /** Cross-field, cross-reference and correlation rules; throw to refuse. */
  readonly check?: (value: T) => void;
}

/** The generated-validator call alone; bounds and model work remain separate. */
export interface WireValidationPerformance extends PluginPayloadPerformance {
  readonly stage: "envelopeValidate" | "pluginValidate";
}

/**
 * Prove `value` is a `T`: its generated validator, then `bounds.check`.
 * Returns the same value, typed; a refusal throws `WireValidationError`.
 */
export function validateWire<T>(
  value: unknown,
  validator: WireValidator<T>,
  subject: string,
  bounds: WireBounds<T> = {},
  performance?: WireValidationPerformance,
): T {
  let issue: WireValidationIssue | null = null;
  const accepted = measurePluginPerformance(performance, performance?.stage ?? "pluginValidate", () => {
    const valid = validator(value);
    // Preserve the refusal before a diagnostic sink can reenter this validator.
    if (!valid) issue = validator.errors?.[0] ?? null;
    return valid;
  }, (valid) => valid ? {} : { outcome: "failed" });
  if (!accepted) {
    throw new WireValidationError(subject, describeWireIssue(issue), issue);
  }
  const checked = value as T;
  if (bounds.maxBytes !== undefined) {
    const encoded = JSON.stringify(value);
    if (encoded === undefined || utf8ByteLength(encoded) > bounds.maxBytes) {
      throw new WireValidationError(subject, "exceeds its encoded byte bound");
    }
  }
  bounds.check?.(checked);
  return checked;
}

/**
 * Parse one UTF-8 JSON payload (text or bytes), refusing it before parsing
 * when it exceeds `bounds.maxBytes`, then validate it as `validateWire` does.
 */
export function parseWire<T>(
  payload: string | Uint8Array,
  validator: WireValidator<T>,
  subject: string,
  bounds: WireBounds<T> = {},
): T {
  const bytes = typeof payload === "string" ? null : payload;
  if (bounds.maxBytes !== undefined) {
    const length = bytes === null ? utf8ByteLength(payload as string) : bytes.byteLength;
    if (length > bounds.maxBytes) throw new WireValidationError(subject, "exceeds its encoded byte bound");
  }
  let value: unknown;
  try {
    value = JSON.parse(bytes === null
      ? payload as string
      : new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  } catch {
    throw new WireValidationError(subject, "is not UTF-8 JSON");
  }
  return validateWire(value, validator, subject, { check: bounds.check });
}

/** Recursively freeze a validated payload the Workbench keeps as evidence. */
export function freezeWire<T>(value: T): T {
  if (typeof value === "object" && value !== null && !Object.isFrozen(value)) {
    Object.freeze(value);
    for (const child of Object.values(value)) freezeWire(child);
  }
  return value;
}

/** UTF-8 byte length, counted as the Rust producer counts it. */
export function utf8ByteLength(value: string): number {
  let bytes = 0;
  for (let index = 0; index < value.length; index += 1) {
    const code = value.charCodeAt(index);
    if (code < 0x80) bytes += 1;
    else if (code < 0x800) bytes += 2;
    else if (code >= 0xd800 && code <= 0xdbff && index + 1 < value.length) {
      const next = value.charCodeAt(index + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        bytes += 4;
        index += 1;
      } else bytes += 3;
    } else bytes += 3;
  }
  return bytes;
}
