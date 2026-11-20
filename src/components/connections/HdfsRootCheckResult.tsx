import type { HdfsRootCheckResponse } from "../../generated/wire/types";
import { HdfsCheckFacts } from "./HdfsCheckResult";

export function HdfsRootCheckResult({ response }: { response: HdfsRootCheckResponse }) {
  return <HdfsCheckFacts outcome={response.outcome} verified="connections.hdfs.rootCheck.directory" />;
}
