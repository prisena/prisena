import { invoke } from "@tauri-apps/api/core";
import type { WorkerLogReadRequest } from "../generated/wire/types";
import { validateWorkerLogExportOutcomeV1, validateWorkerLogWindowV1 } from "../generated/wire/validators";
import { developerDetailWithinBounds, validateWire, WireValidationError } from "./wire";
import type { FormatOperationTransport } from "./formatOperation";

const MAX_LOG_COUNTER = (1n << 64n) - 1n;

/** One explicit read of one attempt. No Worker or Job is started by this command. */
export async function readWorkerLog(request: WorkerLogReadRequest, transport: FormatOperationTransport = invoke) {
  const raw = await transport<unknown>("read_worker_log", { request });
  return validateWire(raw, validateWorkerLogWindowV1, "Worker log", {
    check: (page) => {
      const after = BigInt(request.afterSequence ?? "0");
      const attempt = BigInt(page.attempt);
      const latest = BigInt(page.latestAttempt);
      const previous = page.previousAttempt === undefined ? null : BigInt(page.previousAttempt);
      const next = BigInt(page.nextSequence);
      if ((request.attempt !== undefined && page.attempt !== request.attempt)
        || (request.epochReference !== undefined && request.epochReference !== page.epochReference)
        || (page.epochReference !== undefined && !page.epochReference.startsWith(`${request.entryReference}:`))
        || (attempt !== latest && attempt !== previous) || (previous !== null && previous >= latest)
        || latest > MAX_LOG_COUNTER || next > MAX_LOG_COUNTER || BigInt(page.lostRecords) > MAX_LOG_COUNTER
        || next < after || (page.hasMore && next === after)) {
        throw new WireValidationError("Worker log", "page disagrees with its attempt or cursor");
      }
      let last = after;
      for (const row of page.records) {
        const sequence = BigInt(row.sequence);
        if (row.kind === "developmentNote"
          && (!row.developerDetail?.unclassified || !row.operation || page.epochReference === undefined)) {
          throw new WireValidationError("Worker log", "development note lacks scope or detail");
        }
        if (sequence <= last || sequence > next
          || (row.developerDetail && !developerDetailWithinBounds(row.developerDetail))) {
          throw new WireValidationError("Worker log", "invalid record order or detail bound");
        }
        last = sequence;
      }
    },
  });
}

/** The Host presents its own save panel and rechecks the selected attempt. */
export async function exportWorkerLog(request: Omit<WorkerLogReadRequest, "afterSequence">, transport: FormatOperationTransport = invoke) {
  return validateWire(await transport<unknown>("export_worker_log", { request }),
    validateWorkerLogExportOutcomeV1, "Worker log export");
}
