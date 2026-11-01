import { COPY_ACCESS_LABELS, COPY_LENGTH_LABELS } from "../../workbench/sourceAccessPresentation";
import type { useI18n } from "../../i18n";
import type { InspectionSessionBinding, QueryRun, SourceAccess } from "../../types";
import { PathText } from "../primitives/PathText";
import { targetKindIcon } from "../primitives/targetKindIcon";
import type { ActiveRunPropertiesContext } from "../workbench/activeTabTools";
import type { PropertiesFact, PropertiesGroup } from "../workbench/PropertiesList";

type Translate = ReturnType<typeof useI18n>["t"];
type Formats = ReturnType<typeof useI18n>["formats"];

/** A caveat stated under the list, as a page's `warnings` are. */
export interface RunPropertiesNote {
  readonly key: string;
  readonly title: string;
  readonly items: readonly string[];
}

/**
 * What the Properties Tool states about a Run (ADR-0182 decision 3): the
 * Run's own facts that its page does not state. The page states its name,
 * state, duration, row and metric counts, SQL, coverage line and capture;
 * Properties states the file it read with its Revision, access and remote
 * reads, the bounds that limited its Results and any truncated cells, its
 * Table Bindings, its resource reservation and its engine settings — the
 * facts the retired Run Result rail and Summary page held, moved here.
 *
 * It reads the same on every view of the page and never follows a selection.
 * A delivered Run states only the target its own evidence names: one that
 * carries no binding states no Revision and no access. A queued or running
 * Run — and one that ended without delivering — states what is known so
 * far: the file and Revision its Session reads, and how.
 */
export function runPropertiesOf(
  context: ActiveRunPropertiesContext,
  session: InspectionSessionBinding,
  t: Translate,
  formats: Formats,
): { readonly groups: readonly PropertiesGroup[]; readonly notes: readonly RunPropertiesNote[]; readonly access: SourceAccess | null } {
  const { run } = context;
  const target = targetOf(run, session);
  const access = target?.sourceAccess ?? null;
  const groups: PropertiesGroup[] = [sourceGroup(context, session, target, t, formats)];
  const notes: RunPropertiesNote[] = [];
  if (run !== null) {
    groups.push(boundsGroup(run, t, formats));
    if (run.tables.length > 0) groups.push(tablesGroup(run, t));
    if (run.resources) {
      groups.push(resourcesGroup(run, run.resources, t));
      notes.push({ key: "run/resources", title: t("run.resourcesTitle"), items: [t("run.resourcesBoundary")] });
    }
    groups.push(engineGroup(run, t, formats));
    // A remote read's own caveats, as its ledger reported them.
    if (run.remoteReadSummary && run.remoteReadSummary.warnings.length > 0) {
      notes.push({ key: "run/remote", title: t("run.boundaryScope"), items: run.remoteReadSummary.warnings });
    }
  }
  groups.push(handleGroup(context, t));
  return { groups, notes, access: access?.kind === "remote" ? access : null };
}

/**
 * The Revision and access a Run's Properties state: a delivered Run's own
 * binding, never its Session's in its place; before a Run delivered, its
 * Session's, which is what it was accepted to read.
 */
function targetOf(
  run: QueryRun | null,
  session: InspectionSessionBinding,
): { readonly sourceRevision: string; readonly sourceAccess: SourceAccess | null } | null {
  if (run !== null) {
    const binding = run.targetBinding;
    return binding ? { sourceRevision: binding.sourceRevision, sourceAccess: binding.sourceAccess ?? null } : null;
  }
  return { sourceRevision: session.tab.sourceRevision, sourceAccess: session.document.overview.sourceAccess ?? null };
}

function fact(term: string, value: PropertiesFact["value"], text: string, extra: Partial<PropertiesFact> = {}): PropertiesFact {
  return { term, value, text, ...extra };
}

/** The file the Run read, its Revision, and how it was reached. */
function sourceGroup(
  context: ActiveRunPropertiesContext,
  session: InspectionSessionBinding,
  target: ReturnType<typeof targetOf>,
  t: Translate,
  formats: Formats,
): PropertiesGroup {
  const { run } = context;
  const path = session.tab.sourcePath;
  const access = target?.sourceAccess ?? null;
  const remote = access?.kind === "remote" ? access : null;
  const summary = run?.remoteReadSummary;
  const facts: PropertiesFact[] = [
    fact(t("run.propertiesFile"), { kind: "rendered", label: path, content: <PathText path={path} /> }, path, { rank: "lead" }),
  ];
  if (target) {
    facts.push(fact(t("evidence.revision"), { kind: "code", value: target.sourceRevision }, target.sourceRevision));
  }
  if (remote) {
    const guard = t(remote.guardStrength === "versionQualified" ? "overview.versionQualified" : "overview.etagConditioned");
    facts.push(
      fact(t("overview.sourceAccess"), { kind: "text", value: remote.connectionName }, remote.connectionName),
      fact(t("overview.connectionRevision"), { kind: "code", value: remote.connectionRevision }, remote.connectionRevision),
      fact(t("overview.guardStrength"), { kind: "text", value: guard }, guard),
    );
  } else if (access?.kind === "capturedCopy") {
    const label = t(COPY_ACCESS_LABELS[access.protocol]);
    facts.push(
      fact(t("overview.sourceAccess"), { kind: "text", value: label }, label),
      fact(t("storageBrowser.copy.revisionBasis"), { kind: "text", value: t("storageBrowser.copy.revisionDetail") }, t("storageBrowser.copy.revisionDetail")),
      fact(t("storageBrowser.copy.lengthBasis"), { kind: "text", value: t(COPY_LENGTH_LABELS[access.lengthBasis]) }, t(COPY_LENGTH_LABELS[access.lengthBasis])),
    );
  } else if (access?.kind === "local") {
    const local = t("overview.localSource");
    facts.push(fact(t("overview.sourceAccess"), { kind: "text", value: local }, local));
  }
  if (summary) {
    const requests = t("overview.remoteRequestsSummary", {
      logical: formats.number(summary.logicalRequests),
      attempts: formats.number(summary.httpAttempts),
    });
    const bytes = t("overview.remoteBytesSummary", {
      admitted: formats.bytes(summary.admittedSourceBytes),
      wire: formats.bytes(summary.wireBodyBytes),
    });
    facts.push(
      fact(t("overview.remoteRequests"), { kind: "text", value: requests }, requests),
      fact(t("overview.remoteBytes"), { kind: "text", value: bytes }, bytes),
    );
  }
  return {
    key: "run/source",
    title: t("run.propertiesSource"),
    icon: targetKindIcon(session.tab.targetKind),
    tone: "file",
    provenance: "applicationContract",
    facts,
  };
}

/**
 * The bounds the Run's Results were held to, each marked where it held
 * them back, and the cells it cut: the retained rows' own coverage line is
 * the page's.
 */
function boundsGroup(run: QueryRun, t: Translate, formats: Formats): PropertiesGroup {
  const coverage = run.coverage;
  const rows = t("run.propertiesRowLimitValue", { limit: formats.number(coverage.rowLimit) });
  const payload = formats.bytes(coverage.payloadLimitBytes);
  const cells = t("run.propertiesCellLimitValue", { limit: formats.number(coverage.cellCharacterLimit) });
  const reached = (label: string) => ({ kind: "status" as const, label: t("run.propertiesBoundReached", { bound: label }), tone: "warning" as const });
  const facts: PropertiesFact[] = [
    fact(t("run.propertiesRowLimit"), coverage.rowLimited ? reached(rows) : { kind: "text", value: rows },
      coverage.rowLimited ? t("run.propertiesBoundReached", { bound: rows }) : rows),
    fact(t("run.propertiesPayloadLimit"), coverage.byteLimited ? reached(payload) : { kind: "text", value: payload },
      coverage.byteLimited ? t("run.propertiesBoundReached", { bound: payload }) : payload),
    fact(t("run.propertiesCellLimit"), { kind: "text", value: cells }, cells),
  ];
  if (coverage.truncatedCells > 0) {
    const truncated = t("results.truncatedCells", {
      count: formats.number(coverage.truncatedCells),
      limit: formats.number(coverage.cellCharacterLimit),
    });
    facts.push(fact(t("results.cellBound"), { kind: "status", label: truncated, tone: "warning" }, truncated));
  }
  return {
    key: "run/bounds",
    title: t("run.propertiesResultsBounds"),
    icon: "results",
    tone: "data",
    provenance: "applicationContract",
    facts,
  };
}

/** Opaque labels of the registered source relations the actual plan read. */
function tablesGroup(run: QueryRun, t: Translate): PropertiesGroup {
  return {
    key: "run/tables",
    title: t("run.propertiesTables"),
    icon: "query",
    tone: "data",
    provenance: "applicationContract",
    facts: [fact(t("run.tables"), { kind: "chips", values: run.tables }, run.tables.join(", "))],
  };
}

function resourcesGroup(run: QueryRun, resources: NonNullable<QueryRun["resources"]>, t: Translate): PropertiesGroup {
  const empty = t("settings.queryEngine.memoryLimitEmpty");
  const count = (value: number | null) => value === null
    ? { value: { kind: "text" as const, value: empty }, text: empty }
    : { value: { kind: "count" as const, value }, text: String(value) };
  const memory = count(resources.queryMemoryMib);
  const units = count(resources.queryExecutionUnits);
  return {
    key: `run/resources/${run.runId}`,
    title: t("run.resourcesTitle"),
    icon: "settings",
    tone: "manifest",
    provenance: "applicationContract",
    facts: [
      fact(t("run.resourceCohort"), { kind: "code", value: resources.cohortId }, resources.cohortId),
      fact(t("run.resourceRevision"), { kind: "code", value: resources.policyRevision }, resources.policyRevision),
      fact(t("run.resourceMemory"), memory.value, memory.text),
      fact(t("run.resourceUnits"), units.value, units.text),
      fact(t("run.resourceWeight"), { kind: "count", value: resources.executionWeight }, String(resources.executionWeight)),
    ],
  };
}

/** The engine that ran the statement and the settings frozen for it. */
function engineGroup(run: QueryRun, t: Translate, formats: Formats): PropertiesGroup {
  const settings = run.settings?.values ?? [];
  return {
    key: "run/engine",
    title: t("run.propertiesEngine"),
    icon: "settings",
    tone: "manifest",
    provenance: "applicationContract",
    facts: [
      fact(t("run.propertiesEngineVersion"), { kind: "code", value: run.engineVersion }, run.engineVersion),
      ...settings.map((setting) => {
        const text = typeof setting.value === "number" ? formats.number(setting.value) : String(setting.value);
        return fact(setting.key, typeof setting.value === "number"
          ? { kind: "text", value: text } : { kind: "code", value: text }, text);
      }),
    ],
  };
}

/** The Run's exact handle, which its page keeps only in its title's hover. */
function handleGroup(context: ActiveRunPropertiesContext, t: Translate): PropertiesGroup {
  const handle = context.execution.runId;
  return {
    key: "run/handle",
    title: t("run.propertiesRun"),
    icon: "run",
    tone: "run",
    provenance: "applicationContract",
    facts: [fact(t("run.identityTitle"), { kind: "code", value: handle }, handle, { rank: "trace" })],
  };
}
