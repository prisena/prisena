import { FormatJobFailure, hostRefusal } from "./formatOperation";

/** Copy refusals before dispatch wrap the capture code in SelectedHostError. */
export function openCopyFailureCode(error: unknown): string {
  if (error instanceof FormatJobFailure) return error.code ?? "";
  const refusal = hostRefusal(error);
  return refusal?.operationFailure?.code ?? refusal?.code ?? "";
}
