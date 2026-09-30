import type { ReactNode } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type { DocumentBlock, TargetKind } from "../../types";
import { cx } from "../../shared/classNames";
import { CoverageChip, ProvenanceChip } from "../primitives/AccountCard";
import { DrillLink } from "../primitives/DrillLink";
import { AccountFacts } from "../primitives/StructureLedger";
import { Tag } from "../primitives/Tag";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { targetKindIcon } from "../primitives/targetKindIcon";
import type { OverviewDetailTone } from "../primitives/OverviewDetailCard";
import type {
  AccountCoverage,
  AccountProvenance,
} from "../primitives/accountEvidence";
import type { EvidenceRow } from "../primitives/structureEvidence";
import { inspectorBusyMessageKey } from "./inspectorBusyLabels";
import {
  useWorkbenchActions,
  useWorkbenchLayout,
} from "./WorkbenchProjectionContext";
import { projectActiveTabTools } from "./activeTabTools";
import { lostSessionAllowsRoute } from "./SessionRoute";
import { useFormatCapabilities } from "../../formats/frontend";
import { targetKindLabelKey } from "../../formats/frontend/targetPresentation";
import { documentEvidenceValue } from "../document/documentValues";
import { blockProvenance, documentBlockTitle, documentBlockVisual } from "../document/DocumentRenderer";
import { boundIcon } from "../document/documentIcons";
import type { Formatters } from "../../format";

/**
 * The Properties Tool View (ADR-0158, formerly the File Tool of ADR-0156):
 * the open file's own facts, read-only.
 *
 * The landing page's `file` blocks are stated here and nowhere else — for a
 * Parquet file its Source, Format, Storage, Encoding and indexes, Open account
 * and the Open Attempt's caveats — under one identity line: the file's name,
 * where it lives, the Revision the Session is bound to (the way into the
 * Revision page, ADR-0109), how it is reached and the Session's state. They
 * are the Session's facts rather than the routed page's, so the Tool states
 * them on every route of the Tab.
 *
 * It keeps ADR-0108's Panel form: a Panel is wide and short, so the accounts
 * drop their frames — the Panel is the frame — and become ledger groups behind
 * their level's edge, each still declaring what it is, how much of it is here
 * and where it came from. The groups lay themselves out by the Tool's own
 * width: side by side in the bottom Panel, one column in a side bar, where
 * the Tool reads like an Inspector.
 */
export function PropertiesToolView() {
  const { t, formats } = useI18n();
  const formatCapabilities = useFormatCapabilities();
  const workspaceActions = useWorkbenchActions();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;
  const tools = session ? projectActiveTabTools(session, formatCapabilities) : null;

  if (!session || tools?.activeTabKind !== "file") {
    return (
      <div
        className="properties-tool-view is-empty"
        role="status"
        aria-label={t("propertiesTool.ariaLabel")}
      >
        <strong>{t("propertiesTool.emptyTitle")}</strong>
        <p>{t("propertiesTool.emptyMessage")}</p>
      </div>
    );
  }

  const overview = session.document.overview;
  const icon = targetKindIcon(session.tab.targetKind);
  const tone = TARGET_IDENTITY_TONE;
  const remoteAccess = overview.sourceAccess?.kind === "remote" ? overview.sourceAccess : null;
  const stateLabel = sessionStateLabel(session.ui.busy, t);
  // The hash is the way to the Revision page (ADR-0109). It stays a span
  // where there is nowhere to go: on that page itself, which names the hash
  // rather than printing it as an address, and for a lost Session, which
  // admits no route.
  const lost = session.tab.presentation.state === "lost";
  const revision = { root: "revision" } as const;
  const openRevision = session.route.root === "revision" || (lost && !lostSessionAllowsRoute(session.tab.kind, revision))
    ? null
    : () => workspaceActions.navigate(session.tab.tabId, revision);

  return (
    <div className="properties-tool-view" role="region" aria-label={t("propertiesTool.ariaLabel")}>
      <header className={cx("properties-tool__identity", `is-${tone}`)}>
        <span className="properties-tool__emblem" aria-hidden="true">
          <WorkbenchIcon name={icon} />
        </span>
        <span className="eyebrow">{fileKindLabel(session.tab.targetKind, t)}</span>
        <strong className="properties-tool__name">{overview.sourceName}</strong>
        <span className="properties-tool__path" title={overview.sourcePath}>{overview.sourcePath}</span>
        {openRevision ? (
          <DrillLink className="properties-tool__revision" aria-label={t("source.openRevision")} onClick={openRevision}>
            {overview.sourceRevision}
          </DrillLink>
        ) : (
          <span className="properties-tool__revision">{overview.sourceRevision}</span>
        )}
        <span className="properties-tool__status">
          {remoteAccess && (
            <Tag tone={remoteAccess.httpWarning ? "warning" : "accent"}>
              {remoteAccess.httpWarning ? t("source.httpCleartext") : t("source.remoteGuarded")}
            </Tag>
          )}
          <Tag tone={session.ui.busy === null ? "positive" : "neutral"}>{stateLabel}</Tag>
        </span>
      </header>

      {/* A Session error is a read state, and the grammar already has a surface
        * for one — the same live region a card's failed reading announces
        * itself in. It is an announcement rather than a group because nothing
        * about it is a declared evidence scope. */}
      {session.ui.error && (
        <div className="evidence-warnings is-standalone" role="alert">
          {session.ui.error}
        </div>
      )}

      {tools.properties.blocks.length === 0
        ? <p className="properties-tool__note">{t("propertiesTool.noFacts")}</p>
        : (
          <div className="properties-tool__groups">
            {tools.properties.blocks.map(({ index, block }) => {
              const visual = documentBlockVisual(block, icon);
              const rows = propertiesBlockRows(block, t, formats);
              return (
                <PropertiesGroup
                  key={`${tools.properties.landingPageId}/${index}`}
                  icon={visual.icon}
                  tone={visual.tone}
                  title={propertiesBlockTitle(block, t)}
                  coverage={{ kind: "complete", retained: rows.length }}
                  provenance={blockProvenance(block, "decoderNative")}
                  rows={rows}
                />
              );
            })}
          </div>
        )}
    </div>
  );
}

/**
 * One account, stated as a ledger group rather than a card.
 *
 * The head carries exactly what a card header and footer carry — icon, title,
 * coverage, origin — and the body is the same `AccountFacts` table a `facts`
 * card holds.
 */
function PropertiesGroup({
  icon,
  tone,
  title,
  coverage,
  provenance,
  rows,
}: {
  icon: Parameters<typeof WorkbenchIcon>[0]["name"];
  tone: OverviewDetailTone;
  title: string;
  coverage: AccountCoverage;
  provenance: AccountProvenance;
  rows: readonly EvidenceRow[];
}): ReactNode {
  return (
    <section className={cx("properties-tool__group", `is-${tone}`)} aria-label={title}>
      <div className="properties-tool__head">
        <span className="properties-tool__icon" aria-hidden="true">
          <WorkbenchIcon name={icon} />
        </span>
        <span className="properties-tool__title">{title}</span>
        <CoverageChip coverage={coverage} />
        <ProvenanceChip provenance={provenance} />
      </div>
      <AccountFacts label={title} rows={rows} />
    </section>
  );
}

/** What a target is called: its plugin manifest's `open.label`, else its bare kind. */
function fileKindLabel(targetKind: TargetKind, t: (key: MessageKey) => string): string {
  const label = targetKindLabelKey(targetKind);
  return label === null ? t("propertiesTool.kind") : t(label);
}

/**
 * The tone a target's own identity carries — the same split the source heading
 * already draws. A Session's identity is its source, whatever its format.
 *
 * Exported for the Revision page, which names the same subject on the same
 * split (ADR-0109).
 */
export const TARGET_IDENTITY_TONE: OverviewDetailTone = "file";

/**
 * One sentence for the Session's state, said the same way on the identity
 * line wherever the Tool is docked.
 */
function sessionStateLabel(
  busy: Parameters<typeof inspectorBusyMessageKey>[0] | null,
  t: ReturnType<typeof useI18n>["t"],
): string {
  return busy === null ? t("propertiesTool.ready") : t(inspectorBusyMessageKey(busy));
}

/** A block's group title: caveats name the read they belong to. */
function propertiesBlockTitle(block: DocumentBlock, t: ReturnType<typeof useI18n>["t"]): string {
  if (block.type === "warnings" && block.scope !== undefined) {
    return t("propertiesTool.caveatsOf", { scope: block.scope });
  }
  return documentBlockTitle(block, t);
}

/**
 * One `file` block as ledger rows: facts as themselves, labels as chips,
 * caveats one per row. The decoder admits only these three kinds to the
 * Properties Tool, so there is no other.
 */
function propertiesBlockRows(
  block: DocumentBlock,
  t: ReturnType<typeof useI18n>["t"],
  formats: Formatters,
): EvidenceRow[] {
  switch (block.type) {
    case "keyValues":
      return block.rows.map((row) => {
        const icon = boundIcon(row.icon);
        return {
          term: row.label,
          value: documentEvidenceValue(row.value, t, formats),
          ...(icon === null ? {} : { icon }),
          ...(row.rank === undefined ? {} : { rank: row.rank }),
        };
      });
    case "badges":
      return [{ term: t("document.blockBadges"), value: { kind: "chips", values: block.items.map((item) => item.label) } }];
    case "warnings":
      return block.items.map((warning, index) => ({
        term: t("propertiesTool.caveatOrdinal", { ordinal: formats.number(index + 1) }),
        value: { kind: "text", value: warning },
      }));
    default:
      return [];
  }
}
