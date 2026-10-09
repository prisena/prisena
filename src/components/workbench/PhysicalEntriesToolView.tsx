import { useI18n } from "../../i18n";
import { useFormatCapabilities } from "../../formats/frontend";
import { targetKindIcon } from "../primitives/targetKindIcon";
import { AccountGridPage } from "../primitives/AccountGridPage";
import { DocumentBlockBody, documentBlockTitle } from "../document/DocumentRenderer";
import { useWorkbenchLayout } from "./WorkbenchProjectionContext";
import { projectActiveTabTools } from "./activeTabTools";
import { ToolPage } from "./ToolPage";

const NO_RENDERERS = Object.freeze({});

/**
 * The blocks the active page hands to the Physical entries Tool instead of
 * drawing them itself — format-native physical evidence such as decoded
 * Page entries, separate from the logical Preview. It reads nothing: the
 * page that carries the blocks was projected by the reader's explicit read.
 */
export function PhysicalEntriesToolView() {
  const { t } = useI18n();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;
  const capabilities = useFormatCapabilities();
  const tools = projectActiveTabTools(session, capabilities);
  const context = tools.activeTabKind === "file" ? tools.physicalEntries : null;
  if (!context || !session) return null;
  const targetIcon = targetKindIcon(session.tab.targetKind);
  return (
    <div className="data-tool-view is-physical-entries" role="region" aria-label={t("physical.ariaLabel")}>
      {/* The entries' page is the Tool's name and the breadcrumb's last crumb,
        * and the Session's Revision is the Properties Tool's, so the entries
        * have no context of their own to rail beside them (ADR-0175). */}
      <ToolPage icon="introspect" tone="page" kind={t("shell.physicalEntriesView")} title={context.subjectName}>
        <AccountGridPage className="physical-entries-sheet data-tool-view__blocks">
          {context.blocks.map(({ index, block }) => (
            <DocumentBlockBody
              key={`${context.pageId}/${index}`}
              id={`physical-${context.pageId}-${index}`}
              title={documentBlockTitle(block, t)}
              pageId={context.pageId}
              index={index}
              block={block}
              rows={null}
              busy={false}
              actions={{}}
              renderers={NO_RENDERERS}
              blockKey={`${context.sessionId}/${context.pageId}/${index}`}
              targetIcon={targetIcon}
            />
          ))}
        </AccountGridPage>
      </ToolPage>
    </div>
  );
}
