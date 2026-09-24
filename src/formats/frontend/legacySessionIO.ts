import type { InspectionRoute } from "../../types";
import type { InspectorWorkspaceState } from "../../workbench/workspaceState";
import type { WorkspaceDispatch } from "../../workbench/useWorkspaceReducer";
import type {
  FormatFrontendModule,
  FormatSessionIOContribution,
  ParquetScopedSessionIORuntime,
} from "./types";

/** Development formats and table-owned children retain this named adapter. */
export interface LegacyFormatSessionIORuntime extends ParquetScopedSessionIORuntime {
  readonly getWorkspace: () => InspectorWorkspaceState;
  readonly dispatch: WorkspaceDispatch;
  /** Hydrate a table-owned Parquet member under its table producer. */
  readonly ensurePrivateParquetRoute: (sessionId: string, route: InspectionRoute) => Promise<void>;
}

export interface LegacyFormatFrontendModule extends FormatFrontendModule {
  createSessionIO?(runtime: LegacyFormatSessionIORuntime): FormatSessionIOContribution;
}

/** The Workbench crosses this seam only for a development-format Module. */
export function createLegacySessionIO(
  module: FormatFrontendModule,
  runtime: LegacyFormatSessionIORuntime,
): FormatSessionIOContribution | undefined {
  if (module.descriptor.pluginId !== undefined) return undefined;
  return (module as LegacyFormatFrontendModule).createSessionIO?.(runtime);
}
