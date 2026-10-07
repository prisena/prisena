import { expect, test } from "bun:test";
import { useState } from "react";
import { I18nProvider } from "../src/i18n";
import { WorkerQueryResources } from "../src/components/settings/WorkerQueryResources";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { resourceSettings } from "./settingsResourceFixtures";
import { editableCopy } from "../src/shared/editable";

for (const scenario of ["noWorker", "unknown"] as const) test(`${scenario} keeps configured capacity separate from unknown use`, async () => {
  const dom = await mountReactDom(<I18nProvider><WorkerQueryResources view={resourceSettings(scenario)} onRefresh={async () => {}} /></I18nProvider>);
  try {
    const summaries = [...dom.container.querySelectorAll("[data-resource-summary]")].map(node => node.textContent).join(" ");
    expect(summaries).toContain("512 MiB");
    expect(summaries).toContain("Unavailable; no zero use is assumed");
    expect(summaries).not.toContain("0 reserved");
    expect(dom.container.querySelector("details")!.open).toBe(false);
  } finally { await dom.dispose(); }
});

test("ready summary separates the last ACK use and hides complete identities behind disclosure", async () => {
  const view = resourceSettings();
  const dom = await mountReactDom(<I18nProvider><WorkerQueryResources view={view} onRefresh={async () => {}} /></I18nProvider>);
  try {
    const summaries = [...dom.container.querySelectorAll("[data-resource-summary]")].map(node => node.textContent).join(" ");
    expect(summaries).toContain("Configured capacity");
    expect(summaries).toContain("Effective capacity");
    expect(summaries).toContain("Use at last ACK");
    expect(summaries).toContain("128 MiB reserved");
    expect(summaries).toContain("Capacity applied");
    expect(summaries).not.toContain("settings-7");
    const details = dom.container.querySelector("details")!;
    expect(details.open).toBe(false);
    await dom.click(details.querySelector("summary")!);
    expect(details.open).toBe(true);
    const reading = view.workerJobs.queryResources[0]!;
    for (const value of [reading.worker.workerGroupId, reading.worker.entryReference, reading.worker.epochReference, reading.status!.cohortId, "settings-7", "134217728", "268435456", "41"])
      expect([...details.querySelectorAll("code")].map(node => node.textContent)).toContain(value);
  } finally { await dom.dispose(); }
});

for (const scenario of ["draining", "overcommitted"] as const) test(`${scenario} is visible before opening ACK details`, async () => {
  const dom = await mountReactDom(<I18nProvider><WorkerQueryResources view={resourceSettings(scenario)} onRefresh={async () => {}} /></I18nProvider>);
  try {
    const summary = dom.container.querySelector("[role=status]")!;
    expect(summary.textContent).toContain(scenario === "draining" ? "capacity change pending" : "new Queries are paused");
    expect(dom.container.querySelector("details")!.open).toBe(false);
    if (scenario === "draining") expect(dom.container.querySelector(".settings-resources__worker")!.textContent).toContain("1,024 MiB");
  } finally { await dom.dispose(); }
});

test("a pending Worker policy notice remains visible outside collapsed identity details", async () => {
  const view = editableCopy(resourceSettings("noWorker"));
  view.workerJobs.application = { catalogState: "verified", policyState: "pending", appliedDocumentRevision: 6, constraint: "workerUnavailable" };
  const dom = await mountReactDom(<I18nProvider><WorkerQueryResources view={view} onRefresh={async () => {}}
    policyNotice={<p role="status" data-policy-notice>Pending policy</p>} /></I18nProvider>);
  try {
    expect(dom.container.querySelector("details")!.open).toBe(false);
    expect(dom.container.querySelector("[data-policy-notice]")!.closest("details")).toBeNull();
  } finally { await dom.dispose(); }
});

test("Refresh displays the returned ACK and failure marks use unavailable without fabricating zero", async () => {
  let calls = 0;
  function ResourceWindow() {
    const [view, setView] = useState(resourceSettings());
    return <WorkerQueryResources view={view} onRefresh={async () => {
      if (++calls === 2) throw Error("unavailable");
      setView(resourceSettings("ready", 42));
    }} />;
  }
  const dom = await mountReactDom(<I18nProvider><ResourceWindow /></I18nProvider>);
  try {
    await dom.click(dom.container.querySelector("summary")!);
    await dom.click(buttonNamed(dom.container, "Refresh Worker resource status"));
    expect(dom.container.querySelector("details")!.open).toBe(true);
    expect([...dom.container.querySelectorAll("details code")].map(node => node.textContent)).toContain("42");
    expect([...dom.container.querySelectorAll("details code")].map(node => node.textContent)).not.toContain("41");
    await dom.click(buttonNamed(dom.container, "Refresh Worker resource status"));
    expect(dom.container.querySelector('[data-resource-summary]')!.textContent).toContain("Unavailable; no zero use is assumed");
    expect(dom.container.querySelector(".settings-resources__worker")).toBeNull();
  } finally { await dom.dispose(); }
});
