import type { Formatters } from "../../format";
import type { useI18n } from "../../i18n";
import type { AccountProvenance } from "../primitives/accountEvidence";
import type { EvidenceRow } from "../primitives/structureEvidence";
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
 * recomputed. The page states what only it states: the scheme, a guarded
 * object's own revision and Connection, and the Session that holds the
 * Revision. The file's path, size and modification time are its Source facts
 * in the Properties Tool beside the page, and the recipe and guard are the
 * contract's, not readings (ADR-0175).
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
 * What the Revision is: its scheme and, for a guarded remote object, the
 * object revision it was built from. The string itself is the page's name.
 *
 * Provenance is `applicationContract` for both schemes because the scheme is
 * Prisena's own — no decoder declares it and no source artifact carries it.
 */
export function revisionAccountRows(
  overview: DocumentOverview,
  t: Translate,
): EvidenceRow[] {
  const remote = remoteAccess(overview);
  return [
    { term: t("revision.scheme"), value: { kind: "text", value: schemeLabel(revisionScheme(overview), t) } },
    ...(remote ? [{ term: t("revision.digest"), value: { kind: "code" as const, value: remote.targetRevisionId } }] : []),
  ];
}

function schemeLabel(scheme: RevisionScheme, t: Translate): string {
  switch (scheme) {
    case "localFileStamp": return t("revision.schemeLocalFile");
    case "remoteObject": return t("revision.schemeRemoteObject");
  }
}

/** Which origin the Inputs account reports, which follows its scheme. */
export function revisionInputsProvenance(overview: DocumentOverview): AccountProvenance {
  switch (revisionScheme(overview)) {
    // A guard is built from what the object store answered, not from a file.
    case "remoteObject": return "observedRead";
    case "localFileStamp": return "decoderNative";
  }
}

/**
 * What a guarded remote object's Revision was built from. A local file's
 * stamp is its path, size and modification time, which its Source facts
 * state, so it has none here.
 */
export function revisionInputRows(
  overview: DocumentOverview,
  t: Translate,
): EvidenceRow[] {
  const remote = remoteAccess(overview);
  if (!remote) return [];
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
        : { kind: "text", value: t(remote.transport === "sshPinnedHostKey"
          ? "connections.sftp.transportPinned"
          : remote.transport === "ftpsPinnedCertificate"
            ? "connections.ftp.transportPinned"
            : "connections.httpsSystemTrust") },
    },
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
    {
      term: t("overview.sourceAccess"),
      value: {
        kind: "text",
        value: remote?.connectionName ?? t("overview.localSource"),
      },
    },
  ];
}
