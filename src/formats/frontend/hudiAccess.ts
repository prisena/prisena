import type { HudiPageRequest } from "../../types";
import type { HudiFunctionId } from "./types";

export function hudiAccountFunctionId(request: HudiPageRequest): HudiFunctionId {
  switch (request.kind) {
    case "timelineOccurrences":
    case "instantMetadata": return "hudi.timeline";
    case "partitions":
    case "fileGroups":
    case "fileSlices": return "hudi.layout";
    case "artifacts":
    case "logBlocks":
    case "activeBaseFiles": return "hudi.artifacts";
    case "rawValues": return "hudi.raw-values";
  }
}
