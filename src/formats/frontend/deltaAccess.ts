import { deltaPageKindFromParentReference } from "../../api/deltaDecode";
import type { DeltaPageRequest } from "../../types";
import { FormatFrontendError, type DeltaFunctionId } from "./types";

/** The same retained-page owner used by the native Delta decoder/transport. */
export function deltaAccountFunctionId(request: DeltaPageRequest): DeltaFunctionId {
  switch (deltaPageKindFromParentReference(request.parentRef)) {
    case "logArtifacts":
    case "actionOccurrences": return "delta.log";
    case "activeFiles": return "delta.files";
    case "tombstones": return "delta.tombstones";
    case "providerInventory": return "delta.provider-inventory";
    case null:
      throw new FormatFrontendError("invalidProjection", "Delta page has no known section owner");
  }
}
