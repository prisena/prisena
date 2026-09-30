import { useI18n } from "../../i18n";
import { useFormatCapabilities } from "../../formats/frontend";
import { targetKindIcon } from "../primitives/targetKindIcon";
import { ContextRail } from "../primitives/ContextRail";
import { AccountGridPage } from "../primitives/AccountGridPage";
import { DocumentBlockBody, documentBlockTitle } from "../document/DocumentRenderer";
import { DocumentScopeTrail } from "../document/DocumentRowsGrid";
import { useWorkbenchLayout } from "./WorkbenchProjectionContext";
import { projectActiveTabTools } from "./activeTabTools";
import { FileDataToolFrame } from "./FileDataToolPresentation";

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
    <div className="data-tool-view is-physical-entries" aria-label={t("physical.ariaLabel")}>
      <FileDataToolFrame view="physicalEntries" rail={(
        <ContextRail
          ariaLabel={t("physical.ariaLabel")}
          icon="preview"
          title={context.pageTitle}
          sourceName={context.sourceName}
          facts={[
            {
              label: t("preview.scope"),
              value: {
                kind: "rendered",
                label: `${context.pageTitle}: ${[context.sourceName, ...context.pageCrumbs.map((crumb) => crumb.label)].join(" / ")}`,
                // The entries' page, then its trail, each level under its own icon.
                content: (
                  <span className="preview-scope">
                    <DocumentScopeTrail sourceName={context.sourceName} sourceIcon="dataFile"
                      scope={context.pageCrumbs.length > 0 ? context.pageCrumbs : [{ label: context.pageTitle }]}
                      label={t("preview.scope")} />
                  </span>
                ),
              },
            },
            { label: t("evidence.revision"), value: { kind: "code", value: context.sourceRevision } },
          ]}
        />
      )}>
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
      </FileDataToolFrame>
    </div>
  );
}
