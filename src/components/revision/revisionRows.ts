import type { Formatters } from "../../format";
import type { useI18n } from "../../i18n";
import type { AccountProvenance } from "../primitives/accountEvidence";
import { capturedCopyAccessKey, COPY_LENGTH_LABELS, hasUnencryptedHdfsLink, HDFS_PROTECTION_LABELS } from "../../workbench/sourceAccessPresentation";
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
 * scheme follows only from how its bytes were reached: a local file's stamp, a guarded remote object's revision, or a typed copy's
 * content SHA-256.
 */
export type RevisionScheme = "localFileStamp" | "remoteObject" | "capturedCopy" | "hdfsFileWitness";

export function revisionScheme(overview: DocumentOverview): RevisionScheme {
  if (overview.sourceAccess?.kind === "hdfsRange") return "hdfsFileWitness";
  if (overview.sourceAccess?.kind === "capturedCopy") return "capturedCopy";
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
 * Provenance is `applicationContract` for each scheme because the scheme is
 * Prisena's own — no decoder declares it and no source artifact carries it.
 */
export function revisionAccountRows(
  overview: DocumentOverview,
  t: Translate,
): EvidenceRow[] {
  const remote = remoteAccess(overview);
  const copy = overview.sourceAccess?.kind === "capturedCopy" ? overview.sourceAccess : null;
  return [
    { term: t("revision.scheme"), value: { kind: "text", value: schemeLabel(revisionScheme(overview), t) } },
    ...(remote ? [{ term: t("revision.digest"), value: { kind: "code" as const, value: remote.targetRevisionId } }] : []),
    ...(copy ? [{ term: t("storageBrowser.copy.contentRevision"), value: { kind: "code" as const, value: copy.contentRevision } },
      { term: t("storageBrowser.copy.revisionBasis"), value: { kind: "text" as const, value: t("storageBrowser.copy.revisionDetail") } }] : []),
  ];
}

function schemeLabel(scheme: RevisionScheme, t: Translate): string {
  switch (scheme) {
    case "localFileStamp": return t("revision.schemeLocalFile");
    case "remoteObject": return t("revision.schemeRemoteObject");
    case "capturedCopy": return t("storageBrowser.copy.revisionScheme");
    case "hdfsFileWitness": return t("revision.schemeHdfsFile");
  }
}

/** Which origin the Inputs account reports, which follows its scheme. */
export function revisionInputsProvenance(overview: DocumentOverview): AccountProvenance {
  switch (revisionScheme(overview)) {
    // A guard is built from what the object store answered, not from a file.
    case "remoteObject": return "observedRead";
    case "capturedCopy": return "observedRead";
    case "hdfsFileWitness": return "observedRead";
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
  if (overview.sourceAccess?.kind === "hdfsRange") {
    const facts = overview.sourceAccess.protection;
    const rows: EvidenceRow[] = [
      { term: t("connections.hdfs.check.authenticationLabel"), value: { kind: "text", value: t(facts.authentication === "simple"
        ? "connections.hdfs.check.simple" : "connections.hdfs.check.kerberos") } },
      { term: t("connections.hdfs.check.nameNodeProtection"), value: { kind: "text", value: t(HDFS_PROTECTION_LABELS[facts.nameNode]) } },
      { term: t("connections.hdfs.check.dataNode"), value: facts.dataNode === undefined
        ? { kind: "missing", label: t("connections.hdfs.check.unobserved") }
        : { kind: "text", value: t(HDFS_PROTECTION_LABELS[facts.dataNode]) } },
    ];
    if (facts.respondingNameNode !== undefined) rows.unshift({ term: t("connections.hdfs.check.respondingNameNode"),
      value: { kind: "code", value: facts.respondingNameNode } });
    if (hasUnencryptedHdfsLink(facts)) rows.push({ term: t("revision.transport"),
      value: { kind: "status", label: t("connections.hdfs.check.unencrypted"), tone: "warning" } });
    if (facts.servicePrincipal !== undefined) rows.push({ term: t("connections.hdfsServicePrincipal"),
      value: { kind: "code", value: facts.servicePrincipal } });
    if (facts.ticketEncryptionType !== undefined) rows.push({ term: t("connections.hdfs.check.enctype"),
      value: { kind: "count", value: facts.ticketEncryptionType } });
    if (facts.dataNodeCipher !== undefined) rows.push({ term: t("connections.hdfs.check.cipher"),
      value: { kind: "text", value: t(facts.dataNodeCipher === "tripleDes" ? "connections.hdfs.check.tripleDes" : "connections.hdfs.check.aesCtr") } });
    return rows;
  }
  const remote = remoteAccess(overview);
  const copy = overview.sourceAccess?.kind === "capturedCopy" ? overview.sourceAccess : null;
  if (copy) return [
    { term: t("storageBrowser.copy.size"), value: { kind: "bytes", value: copy.sizeBytes } },
    { term: t("storageBrowser.copy.lengthBasis"), value: { kind: "text", value: t(COPY_LENGTH_LABELS[copy.lengthBasis]) } },
  ];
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
  const copyLabel = capturedCopyAccessKey(overview.sourceAccess);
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
        value: copyLabel ? t(copyLabel) : overview.sourceAccess?.kind === "hdfsRange"
          ? t("storageBrowser.hdfs.rootKind") : remote?.connectionName ?? t("overview.localSource"),
      },
    },
  ];
}
