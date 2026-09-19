import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { RevisionAccountPage } from "../src/components/revision/RevisionAccountPage";
import { I18nProvider } from "../src/i18n";
import { mockOverview, mockPaimonOverview, mockRemoteOverview } from "../src/mockData";
import { mockIcebergOverview } from "../src/api/icebergBrowserFixtures";
import type {
  FileOverview,
  InspectionSessionBinding,
  InspectionTabBinding,
  InspectorData,
} from "../src/types";

/**
 * The Revision page (ADR-0109).
 *
 * The page is a read-only projection of two things the Session already holds —
 * its overview and its Tab binding — so a fixture is exactly those two, and
 * every assertion below is about what the page *says* rather than about what
 * it fetched. The one it exists to protect: the hash on the page is the string
 * the native side produced, and the recipe beside it is a statement of
 * `source_revision`, never a recomputation of it.
 */

const OPENED_AT = "2026-09-06T15:58:00.000Z";

function session(overview: FileOverview | null, targetKind = "parquetFile"): InspectionSessionBinding {
  const kind = overview?.targetKind ?? targetKind;
  const tab = {
    tabId: "tab-revision",
    kind: "file",
    sessionId: overview?.sessionId ?? "session_pending_01",
    targetKind: kind,
    sourceName: overview?.sourceName ?? "pending",
    sourcePath: overview?.sourcePath ?? "",
    sourceRevision: overview?.sourceRevision ?? "",
    fileSize: overview?.fileSize ?? 0,
    modifiedAt: overview?.modifiedAt ?? "",
    openedAt: OPENED_AT,
    duplicateOrdinal: 1,
    presentation: { state: "live" as const },
    resourceReport: "notReported" as const,
    hasError: false,
    closing: false,
    route: { root: "revision" },
  } as InspectionTabBinding;
  return {
    tab,
    route: { root: "revision" },
    // The two readings the page makes, and nothing else. Spelling out one
    // format's whole `InspectorData` would say this page reads more than it
    // does.
    data: { targetKind: kind, overview } as unknown as InspectorData,
    latestRun: null,
    ui: {
      quickLookExpanded: [],
      quickLookHover: null,
      quickLookRowFilter: {},
      activeSection: "overview",
      selectedRowGroup: null,
      selectedColumn: null,
      queryDraft: "",
      busy: null,
      error: null,
      errorCategory: null,
    },
    actions: new Proxy({}, { get: () => () => undefined }) as InspectionSessionBinding["actions"],
  };
}

function render(overview: FileOverview | null): string {
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <RevisionAccountPage session={session(overview)} />
    </I18nProvider>,
  );
}

describe("Revision page identity and composition", () => {
  test("names the Revision as the subject, with the source path as its address", () => {
    const markup = render(mockOverview);
    expect(markup).toContain("Source Revision");
    expect(markup).toContain(mockOverview.sourceRevision);
    expect(markup).toContain(mockOverview.sourcePath);
    // The subject bar carries the file tone for a file target, the same split
    // the Evidence view already draws.
    expect(markup).toContain("account-subject is-file");
  });

  test("states four accounts and nothing it did not read", () => {
    const markup = render(mockOverview);
    for (const title of ["Revision", "Inputs", "Session", "What the Revision guards"]) {
      expect(markup).toContain(title);
    }
    // No claims band: a Revision has no magnitude to headline. No boundary
    // account: the page performed no read.
    expect(markup).not.toContain("account-page__claims");
    expect(markup).not.toContain("account-boundary");
  });
});

describe("Revision page schemes", () => {
  test("quotes the local file stamp recipe rather than recomputing the hash", () => {
    const markup = render(mockOverview);
    expect(markup).toContain("Local file stamp");
    expect(markup).toContain(
      "canonical path, file size and modified time (nanosecond precision)",
    );
    // Exactly `source_revision` in `crates/prisena-model/src/lib.rs`.
    expect(markup).toContain("FNV-1a 64-bit over path:bytes:modified_nanos");
    expect(markup).toContain("rev· followed by 16 hex digits");
    // The three inputs the recipe names, each as its own reading.
    expect(markup).toContain("Canonical path");
    expect(markup).toContain("File size");
    expect(markup).toContain("Modified");
    // Stated by the application, not by any decoder.
    expect(markup).toContain("application contract");
  });

  test("states a guarded remote object's guard, transport and object revision", () => {
    const markup = render(mockRemoteOverview);
    const remote = mockRemoteOverview.sourceAccess;
    if (remote?.kind !== "remote") throw new Error("remote fixture");
    expect(markup).toContain("Remote object under a Connection");
    expect(markup).toContain("the Connection Revision and the object&#x27;s revision fingerprint");
    expect(markup).toContain(remote.connectionName);
    expect(markup).toContain(remote.connectionRevision);
    expect(markup).toContain("Version-qualified");
    expect(markup).toContain(remote.revisionFingerprint);
    // HTTPS carries no warning; the digest IS the object revision the guard
    // was built from.
    expect(markup).toContain("HTTPS · system trust");
    expect(markup).toContain(remote.targetRevisionId);
    expect(markup).toContain("observed read");
  });

  test("names a Paimon Bound Revision's parts and declines a digest it has none of", () => {
    const markup = render(mockPaimonOverview);
    expect(markup).toContain("Bound Revision");
    expect(markup).toContain("branch, Snapshot and Schema");
    expect(markup).toContain(mockPaimonOverview.branch);
    expect(markup).toContain(String(mockPaimonOverview.snapshotId));
    // A part the scheme does not have is a missing reading, never a blank.
    expect(markup).toContain("not applicable · this scheme names its parts directly");
    expect(markup).toContain("source artifact");
    // A table's identity wears the snapshot tone, not the file tone.
    expect(markup).toContain("account-subject is-snapshot");
  });

  test("uses the format's own fingerprint as the digest where one exists", () => {
    const iceberg = mockIcebergOverview();
    const markup = render(iceberg);
    expect(markup).toContain("Bound Revision");
    expect(markup).toContain(
      "metadata file, reference, Snapshot, sequence number and Schema",
    );
    expect(markup).toContain(iceberg.boundSnapshot.metadataSha256);
    expect(markup).toContain(iceberg.boundSnapshot.snapshotId);
  });
});

describe("Revision page Session account", () => {
  test("reads the Session, when it opened and its Tab from the Tab binding", () => {
    const markup = render(mockOverview);
    expect(markup).toContain(mockOverview.sessionId);
    expect(markup).toContain("Opened");
    expect(markup).toContain("Tab");
    expect(markup).toContain(mockOverview.sourceName);
    expect(markup).toContain("Local file");
  });

  test("states the guard as the contract it already is", () => {
    const markup = render(mockOverview);
    expect(markup).toContain("Preview, Page Detail and Query, before and after each read");
    expect(markup).toContain("this Session&#x27;s live reads are refused until Open Latest");
    expect(markup).toContain("Open Latest, which opens a new Session at the current Revision");
    expect(markup).toContain("every Run&#x27;s target binding");
  });
});

describe("Revision page before the Session publishes", () => {
  test("shows the shared loader rather than an empty account grid", () => {
    const markup = render(null);
    expect(markup).toContain("workbench-loading-state");
    expect(markup).toContain("Reading this Session&#x27;s binding…");
    expect(markup).not.toContain("account-page");
  });
});
