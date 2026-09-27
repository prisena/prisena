import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { RevisionAccountPage } from "../src/components/revision/RevisionAccountPage";
import { I18nProvider } from "../src/i18n";
import { mockOverview, mockRemoteOverview } from "./documentFixtures";
import type { DocumentOverview, InspectionSessionBinding } from "../src/types";
import { fileTabBinding, sessionBinding } from "./sessionFixtures";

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

function session(overview: DocumentOverview): InspectionSessionBinding {
  return sessionBinding({
    overview,
    tab: fileTabBinding(overview, { tabId: "tab-revision", openedAt: OPENED_AT, route: { root: "revision" } }),
  });
}

function render(overview: DocumentOverview): string {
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
