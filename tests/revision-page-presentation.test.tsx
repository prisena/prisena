import { describe, expect, test } from "bun:test";
import { RevisionAccountPage } from "../src/components/revision/RevisionAccountPage";
import { mockOverview, mockRemoteOverview } from "./documentFixtures";
import type { DocumentOverview, InspectionSessionBinding } from "../src/types";
import { englishMarkup } from "./markupQueries";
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
  return englishMarkup(<RevisionAccountPage session={session(overview)} />);
}

describe("Revision page identity and composition", () => {
  test("names the Revision as the subject, and leaves the path to the Properties Tool", () => {
    const markup = render(mockOverview);
    expect(markup).toContain("Source Revision");
    expect(markup).toContain(mockOverview.sourceRevision);
    // The path, size and modification time are the file's Source facts in the
    // Properties Tool beside the page (ADR-0175).
    expect(markup).not.toContain(mockOverview.sourcePath);
    expect(markup).not.toContain("account-subject__address");
    // The subject bar carries the file tone for a file target, the same split
    // the Evidence view already draws.
    expect(markup).toContain("account-subject is-file");
  });

  test("states what only it states, and nothing it did not read", () => {
    const markup = render(mockOverview);
    for (const title of ["Revision", "Session"]) expect(markup).toContain(`aria-label="${title}"`);
    // A local stamp's inputs are the file's Source facts, and what the
    // Revision guards is the contract's, not a reading.
    expect(markup).not.toContain('aria-label="Inputs"');
    expect(markup).not.toContain("What the Revision guards");
    // No claims band: a Revision has no magnitude to headline. No boundary
    // account: the page performed no read.
    expect(markup).not.toContain("account-page__claims");
    expect(markup).not.toContain('aria-label="Boundary account"');
  });
});

describe("Revision page schemes", () => {
  test("states a local file's scheme and never recomputes or explains the hash", () => {
    const markup = render(mockOverview);
    expect(markup).toContain("Local file stamp");
    expect(markup).not.toContain("FNV-1a");
    expect(markup).not.toContain("Derived from");
    // The string is the page's name, not a row restating it.
    expect(markup.match(new RegExp(mockOverview.sourceRevision.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "g"))).toHaveLength(2);
    // Stated by the application, not by any decoder.
    expect(markup).toContain("application contract");
  });

  test("states a guarded remote object's guard, transport and object revision", () => {
    const markup = render(mockRemoteOverview);
    const remote = mockRemoteOverview.sourceAccess;
    if (remote?.kind !== "remote") throw new Error("remote fixture");
    expect(markup).toContain("Remote object under a Connection");
    expect(markup).toContain(remote.connectionName);
    expect(markup).toContain(remote.connectionRevision);
    expect(markup).toContain("Version-qualified");
    expect(markup).toContain(remote.revisionFingerprint);
    // HTTPS carries no warning; the digest IS the object revision the guard
    // was built from.
    expect(markup).toContain("HTTPS · system trust");
    expect(markup).toContain(remote.targetRevisionId);
    expect(markup).toContain("observed read");
    // The object's address is the Properties Tool's, as a local file's path is.
    expect(markup).not.toContain(mockRemoteOverview.sourcePath);
  });
});

describe("Revision page Session account", () => {
  test("reads the Session and when it opened from the Tab binding", () => {
    const markup = render(mockOverview);
    expect(markup).toContain(mockOverview.sessionId);
    expect(markup).toContain("Opened");
    expect(markup).toContain("Local file");
    // The Tab is named by its own strip; the page does not restate it.
    expect(markup).not.toContain(">Tab<");
  });
});
