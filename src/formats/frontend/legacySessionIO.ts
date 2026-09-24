import type { InspectionRoute, InspectorData, SectionKey } from "../../types";
import type { InspectionSessionMetadataState, InspectionSessionState, InspectorWorkspaceState } from "../../workbench/workspaceState";
import type { WorkspaceDispatch } from "../../workbench/useWorkspaceReducer";
import type {
  FormatFrontendModule,
  FormatSessionDataProjectionInput,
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
  projectLegacyData?(input: LegacyFormatSessionDataProjectionInput): InspectorData;
  projectLegacySectionRoute?(
    session: InspectionSessionState,
    route: InspectionRoute,
    section: SectionKey,
  ): InspectionRoute;
}

/** Only development formats receive the old Workspace-backed projection. */
export interface LegacyFormatSessionDataProjectionInput extends Omit<FormatSessionDataProjectionInput, "parquet"> {
  readonly session: InspectionSessionState;
  readonly route: InspectionRoute;
  readonly metadata: InspectionSessionMetadataState;
}

/** The Workbench crosses this seam only for a development-format Module. */
export function createLegacySessionIO(
  module: FormatFrontendModule,
  runtime: LegacyFormatSessionIORuntime,
): FormatSessionIOContribution | undefined {
  if (module.descriptor.pluginId !== undefined) return undefined;
  return (module as LegacyFormatFrontendModule).createSessionIO?.(runtime);
}
