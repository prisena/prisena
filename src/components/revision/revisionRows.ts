import type { Formatters } from "../../format";
import { BUILD_QUERY } from "../../buildSelection";
import type { useI18n } from "../../i18n";
import type { AccountProvenance } from "../primitives/accountEvidence";
import type { EvidenceRow, EvidenceValue } from "../primitives/structureEvidence";
import type {
  DocumentOverview,
  InspectionTabBinding,
  SourceAccess,
} from "../../types";

/**
 * The Revision page's rows (ADR-0109).
 *
 * Pure builders, and deliberately not components: every reading here is a
 * projection of facts the Session already holds — the overview, the Tab
 * binding — so there is nothing to render against and everything to assert.
 * The one rule this module exists to hold is that the hash is never
 * recomputed. The page states the recipe and shows the inputs the recipe names
 * and the string the native side produced; deriving it here would need the
 * canonical path and the nanosecond stamp the browser does not have, and would
 * turn a statement of the contract into a claim about it.
 */

type Translate = ReturnType<typeof useI18n>["t"];

/**
 * How this Revision was formed. Every selected target is a single file, so the
 * scheme follows only from how its bytes were reached: a local file's stamp or
 * a guarded remote object's revision.
 */
export type RevisionScheme = "localFileStamp" | "remoteObject";

export function revisionScheme(overview: DocumentOverview): RevisionScheme {
  return remoteAccess(overview) ? "remoteObject" : "localFileStamp";
}

export function remoteAccess(
  overview: DocumentOverview,
): Extract<SourceAccess, { kind: "remote" }> | null {
  return overview.sourceAccess?.kind === "remote" ? overview.sourceAccess : null;
}

/**
 * What the Revision is: the string, its scheme, what it was derived from, and
 * how the digest was formed.
 *
 * Provenance is `applicationContract` for both schemes because the recipe is
 * Prisena's own — no decoder declares it and no source artifact carries it.
 */
export function revisionAccountRows(
  overview: DocumentOverview,
  t: Translate,
): EvidenceRow[] {
  const scheme = revisionScheme(overview);
  return [
    {
      term: t("revision.term"),
      rank: "lead",
      value: { kind: "code", value: overview.sourceRevision },
    },
    { term: t("revision.scheme"), value: { kind: "text", value: schemeLabel(scheme, t) } },
    { term: t("revision.derivedFrom"), value: { kind: "text", value: derivedFrom(scheme, t) } },
    { term: t("revision.digest"), value: digest(overview, t) },
  ];
}

function schemeLabel(scheme: RevisionScheme, t: Translate): string {
  switch (scheme) {
    case "localFileStamp": return t("revision.schemeLocalFile");
    case "remoteObject": return t("revision.schemeRemoteObject");
  }
}

function derivedFrom(scheme: RevisionScheme, t: Translate): string {
  switch (scheme) {
    case "localFileStamp": return t("revision.derivedFromLocalFile");
    case "remoteObject": return t("revision.derivedFromRemoteObject");
  }
}

/**
 * The digest half of the recipe.
 *
 * A local stamp has one sentence — `source_revision` in `prisena-model`,
 * quoted rather than reimplemented. A guarded remote object's digest *is* the
 * object revision the guard was built from.
 */
function digest(overview: DocumentOverview, t: Translate): EvidenceValue {
  const remote = remoteAccess(overview);
  return remote
    ? { kind: "code", value: remote.targetRevisionId }
    : { kind: "text", value: t("revision.digestLocalFile") };
}

/** Which origin the Inputs account reports, which follows its scheme. */
export function revisionInputsProvenance(overview: DocumentOverview): AccountProvenance {
  switch (revisionScheme(overview)) {
    // A guard is built from what the object store answered, not from a file.
    case "remoteObject": return "observedRead";
    case "localFileStamp": return "decoderNative";
  }
}

/** The values the recipe names, in the order the recipe names them. */
export function revisionInputRows(
  overview: DocumentOverview,
  t: Translate,
  formats: Formatters,
): EvidenceRow[] {
  const remote = remoteAccess(overview);
  if (!remote) return localStampRows(overview, t, formats);
  return [
    { term: t("revision.connection"), value: { kind: "text", value: remote.connectionName } },
    {
      term: t("overview.connectionRevision"),
      value: { kind: "code", value: remote.connectionRevision },
    },
    {
      term: t("overview.guardStrength"),
      value: {
        kind: "text",
        value: t(
          remote.guardStrength === "versionQualified"
            ? "overview.versionQualified"
            : "overview.etagConditioned",
        ),
      },
    },
    {
      term: t("overview.revisionFingerprint"),
      rank: "trace",
      value: { kind: "code", value: remote.revisionFingerprint },
    },
    {
      term: t("revision.transport"),
      // Cleartext is a judgement about the read, so it carries one; system
      // trust is simply what the transport was.
      value: remote.httpWarning
        ? { kind: "status", label: t("source.httpCleartext"), tone: "warning" }
        : { kind: "text", value: t("connections.httpsSystemTrust") },
    },
    // The stamp rows come along when the overview carries them: a guarded
    // object still has an address, and a size and a time it reported.
    ...localStampRows(overview, t, formats),
  ];
}

/**
 * The three readings `source_revision` hashes, stated separately so a reader
 * can check the recipe against its own inputs.
 */
function localStampRows(
  overview: DocumentOverview,
  t: Translate,
  formats: Formatters,
): EvidenceRow[] {
  return [
    {
      term: t("revision.canonicalPath"),
      value: { kind: "code", value: overview.sourcePath },
    },
    ...(Number.isFinite(overview.fileSize) && overview.fileSize > 0
      ? [{
          term: t("overview.fileSize"),
          value: { kind: "bytes" as const, value: overview.fileSize },
        }]
      : []),
    ...(overview.modifiedAt
      ? [{
          term: t("workspace.modifiedAt"),
          value: { kind: "text" as const, value: formats.sourceDateTime(overview.modifiedAt) },
        }]
      : []),
  ];
}

/**
 * Which Session holds this Revision.
 *
 * `openedAt` is on the Tab binding rather than on the overview: a Revision is a
 * property of the source, and when this Session started looking at it is a
 * property of the Session.
 */
export function revisionSessionRows(
  tab: InspectionTabBinding,
  overview: DocumentOverview,
  tabTitle: string,
  t: Translate,
  formats: Formatters,
): EvidenceRow[] {
  const remote = remoteAccess(overview);
  return [
    { term: t("revision.session"), value: { kind: "code", value: tab.sessionId } },
    {
      term: t("workspace.openedAt"),
      value: { kind: "text", value: formats.sourceDateTime(tab.openedAt) },
    },
    { term: t("revision.tab"), value: { kind: "text", value: tabTitle } },
    {
      term: t("overview.sourceAccess"),
      value: {
        kind: "text",
        value: remote?.connectionName ?? t("overview.localSource"),
      },
    },
  ];
}

/**
 * What the Revision is for.
 *
 * The live-read guard applies to every target kind. A Run target binding is
 * stated only when this application includes public Query and can create Runs.
 */
export function revisionGuardRows(t: Translate): EvidenceRow[] {
  return [
    { term: t("revision.checkedBy"), value: { kind: "text", value: t(BUILD_QUERY
      ? "revision.checkedByValue"
      : "revision.checkedByWithoutQuery") } },
    { term: t("revision.onMismatch"), value: { kind: "text", value: t("revision.onMismatchValue") } },
    { term: t("revision.renewedBy"), value: { kind: "text", value: t("revision.renewedByValue") } },
    ...(BUILD_QUERY ? [{
      term: t("revision.recordedBy"),
      value: { kind: "text" as const, value: t("revision.recordedByValue") },
    }] : []),
  ];
}
