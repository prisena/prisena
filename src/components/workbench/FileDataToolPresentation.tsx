import {
  createContext,
  useContext,
  useMemo,
  type ReactNode,
} from "react";
import { useI18n } from "../../i18n";
import {
  usePresentationInteger,
  usePresentationSwitch,
  type PresentationMemory,
} from "../../shared/presentationMemory";
import { WORKBENCH_PRESENTATION } from "../../workbenchState";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { DataToolFrame } from "./DataToolFrame";
import { ToolPage } from "./ToolPage";

const DEFAULT_METADATA_WIDTH = 280;
/**
 * What a remembered rail width may be. The frame still bounds the rail to its
 * own limits and to the room the Tool has when it draws.
 */
const REMEMBERED_METADATA_WIDTH = { minimum: 1, maximum: 4096 } as const;
export type FileDataToolViewId = "preview" | "physicalEntries";

function metadataControlId(
  control: "columns" | "toggle",
  view: FileDataToolViewId,
) {
  return `file-data-tool-metadata-${control}-${view}`;
}

export function scheduleFileDataToolFocus(
  elementId: string,
  schedule: (callback: () => void) => void = (callback) => {
    window.requestAnimationFrame(callback);
  },
  find: (id: string) => { focus(): void } | null = (id) => (
    document.getElementById(id)
  ),
) {
  schedule(() => find(elementId)?.focus());
}

export interface FileDataToolPresentationState {
  readonly metadataVisible: boolean;
  readonly metadataColumnsVisible: boolean;
  readonly metadataWidth: number;
}

const INITIAL_PRESENTATION: FileDataToolPresentationState = {
  metadataVisible: true,
  metadataColumnsVisible: true,
  metadataWidth: DEFAULT_METADATA_WIDTH,
};

interface FileDataToolPresentation extends FileDataToolPresentationState {
  readonly setMetadataVisible: (visible: boolean) => void;
  readonly setMetadataColumnsVisible: (visible: boolean) => void;
  readonly resizeMetadata: (width: number) => void;
}

const FileDataToolPresentationContext = createContext<
  FileDataToolPresentation | null
>(null);

/**
 * Owns the render preferences shared by the File-owned Preview and Physical
 * entries Tool Views: whether the metadata rail and the metadata columns show,
 * and the rail's requested width. Each is a remembered presentation choice
 * (ADR-0173), so they hold across restarts and in every window; the three are
 * independent, so hiding the rail keeps its width for when it returns. It
 * never owns evidence, route identity, Tool placement or a read's lifecycle.
 */
export function FileDataToolPresentationProvider({
  children,
  initial = INITIAL_PRESENTATION,
  memory = WORKBENCH_PRESENTATION,
}: {
  children: ReactNode;
  /** The preferences that stand in while nothing is remembered. */
  initial?: FileDataToolPresentationState;
  /** Where the choices are remembered: the Workbench's own, by default. */
  memory?: PresentationMemory;
}) {
  const [metadataVisible, setMetadataVisible] = usePresentationSwitch(
    memory,
    "data-tool.metadata",
    initial.metadataVisible,
  );
  const [metadataColumnsVisible, setMetadataColumnsVisible] = usePresentationSwitch(
    memory,
    "data-tool.metadata-columns",
    initial.metadataColumnsVisible,
  );
  const [metadataWidth, resizeMetadata] = usePresentationInteger(
    memory,
    "data-tool.metadata-width",
    REMEMBERED_METADATA_WIDTH,
    initial.metadataWidth,
  );
  const value = useMemo<FileDataToolPresentation>(() => ({
    metadataVisible,
    metadataColumnsVisible,
    metadataWidth,
    setMetadataVisible,
    setMetadataColumnsVisible,
    resizeMetadata,
  }), [
    metadataColumnsVisible,
    metadataVisible,
    metadataWidth,
    resizeMetadata,
    setMetadataColumnsVisible,
    setMetadataVisible,
  ]);

  return (
    <FileDataToolPresentationContext.Provider value={value}>
      {children}
    </FileDataToolPresentationContext.Provider>
  );
}

/**
 * Controlled frame shared by the File-owned Preview and Physical entries.
 *
 * The metadata choices are one segmented group (`.segmented-control`), the
 * middle page's own vocabulary for what can be chosen and what is chosen.
 * Each toggle keeps one name and states its choice with `aria-pressed`; only
 * its tooltip names the action a click would take. It keeps its id across
 * the move between the rail and the compact strip, so focus follows it.
 */
export function FileDataToolFrame({
  view,
  kind,
  title,
  dismiss,
  rail,
  children,
}: {
  view: FileDataToolViewId;
  kind: string;
  title: string;
  dismiss?: ReactNode;
  rail: ReactNode;
  children: ReactNode;
}) {
  const { t } = useI18n();
  const presentation = useFileDataToolPresentation();
  const metadataLabel = t("dataTool.metadata");
  const metadataTitle = t(presentation.metadataVisible ? "dataTool.hideMetadata" : "dataTool.showMetadata");
  const columnsLabel = t("dataTool.metadataColumns");
  const columnsTitle = t(presentation.metadataColumnsVisible
    ? "dataTool.hideMetadataColumns"
    : "dataTool.showMetadataColumns");
  return (
    <ToolPage
      icon={view === "preview" ? "preview" : "introspect"}
      tone={view === "preview" ? "data" : "page"}
      kind={kind}
      title={title}
      dismiss={dismiss}
      actions={(
        <div className="segmented-control" {...(view === "preview"
          ? { role: "group", "aria-label": t("dataTool.metadataDisplay") }
          : {})}>
          <button
            id={metadataControlId("toggle", view)}
            type="button"
            className="file-data-tool-metadata-toggle"
            aria-label={metadataLabel}
            aria-pressed={presentation.metadataVisible}
            title={metadataTitle}
            onClick={() => {
              presentation.setMetadataVisible(!presentation.metadataVisible);
              scheduleFileDataToolFocus(metadataControlId("toggle", view));
            }}
          >
            <WorkbenchIcon name="secondarySidebar" />
            <span>{metadataLabel}</span>
          </button>
          {view === "preview" && <button
            id={metadataControlId("columns", view)}
            type="button"
            className="file-data-tool-metadata-columns-toggle"
            aria-pressed={presentation.metadataColumnsVisible}
            aria-label={columnsLabel}
            title={columnsTitle}
            onClick={() => presentation.setMetadataColumnsVisible(
              !presentation.metadataColumnsVisible,
            )}
          >
            <WorkbenchIcon name="columnChunk" />
            <span>{columnsLabel}</span>
          </button>}
        </div>
      )}
    >
      {(header) => (
        <DataToolFrame
          railHeader={header}
          rail={rail}
          railVisible={presentation.metadataVisible}
          requestedRailWidth={presentation.metadataWidth}
          onRailWidthChange={presentation.resizeMetadata}
          resizeLabel={t("dataTool.resizeContext")}
        >
          {children}
        </DataToolFrame>
      )}
    </ToolPage>
  );
}

export function useFileDataToolPresentation(): FileDataToolPresentation {
  const value = useContext(FileDataToolPresentationContext);
  if (!value) {
    throw new Error("File data Tool presentation is unavailable");
  }
  return value;
}
