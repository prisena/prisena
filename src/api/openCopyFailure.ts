import { validateSelectedHostError } from "../generated/wire/validators";
import { FormatJobFailure, hostRefusalCode } from "./formatOperation";
import { validateWire } from "./wire";

/** Copy refusals before dispatch wrap the capture code in SelectedHostError. */
export function openCopyFailureCode(error: unknown): string {
  if (error instanceof FormatJobFailure) return error.code ?? "";
  const raw = error instanceof Error && error.cause !== undefined ? error.cause : error;
  const text = typeof raw === "string" ? raw : raw instanceof Error ? raw.message : null;
  if (text?.trimStart().startsWith("{")) {
    try {
      const refusal = validateWire(JSON.parse(text), validateSelectedHostError, "Open Copy refusal");
      return refusal.operationFailure?.code ?? refusal.code;
    } catch { return ""; }
  }
  return hostRefusalCode(error) ?? "";
}
