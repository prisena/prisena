import { expect, test } from "bun:test";
import { HdfsConnectionForm, HdfsMountForm } from "../src/components/connections/HdfsConnectionForm";
import { englishMarkup as render } from "./markupQueries";
import type { HdfsConnectionSettingsV1 } from "../src/generated/wire/types";

const config: HdfsConnectionSettingsV1 = {
  schemaVersion: 1, realm: "EXAMPLE.COM", clientPrincipal: "viewer@EXAMPLE.COM",
  kdcEndpoints: [{ host: "KDC.Example", port: 88 }],
  nameNode: { endpoint: { host: "2001:db8::1", port: 8020 }, servicePrincipal: "nn/explicit@EXAMPLE.COM" },
  dataNodeMappings: [{ advertisedEndpoint: { host: "dn.example", port: 9866 },
    connectEndpoint: { host: "dn.example", port: 9868 }, servicePrincipal: "dn/explicit@EXAMPLE.COM" }],
  protection: "aes256Sha2GssapiPrivacyV1",
};

const openingConnection = { kind: "replaceHdfsConnectionAccess" as const, expectedDocumentRevision: 17,
  connectionId: "connection.hdfs", expectedConnectionRevision: "revision.original" };
const openingMount = { expectedDocumentRevision: 17, connectionId: "connection.hdfs",
  expectedConnectionRevision: "revision.original", mountId: "mount.hdfs" };

test("HDFS editing preserves explicit values and requires native keytab replacement", () => {
  const markup = render(<HdfsConnectionForm mode="edit" basis={openingConnection} config={config} busy={false}
    onCancel={() => {}} onSubmit={() => {}} />);
  for (const value of ["viewer@EXAMPLE.COM", "KDC.Example", "2001:db8::1", "nn/explicit@EXAMPLE.COM", "9866", "9868"]) {
    expect(markup).toContain(value);
  }
  expect(markup).toContain("Import keytab and save");
  expect(markup).toContain("Every access edit imports a new keytab");
  expect(markup).toContain("controlled Hadoop 3.5.0");
  expect(markup).not.toContain('type="password"');
  expect(markup).not.toContain('type="file"');
  expect(markup).not.toContain("Keep current");
  expect(markup).not.toContain("anonymous");
});

import { act } from "react";
import { I18nProvider } from "../src/i18n";
import type { HdfsConnectionFormDraft, HdfsMountFormDraft } from "../src/types";
import { ConnectionAccessForm } from "../src/components/connections/ConnectionsSidebar";
import { mountReactDom, buttonNamed } from "./reactDomFixture";

function inputNamed(container: ParentNode, name: string): HTMLInputElement {
  const label = [...container.querySelectorAll("label")].find((item) => item.querySelector("span")?.textContent === name);
  const input = label?.querySelector("input");
  if (!input) throw new Error(`Missing input ${name}`);
  return input;
}

const submit = async (container: ParentNode) => {
  const form = container.querySelector("form");
  if (!form) throw new Error("Missing form");
  await act(async () => { form.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true })); });
};

test("HDFS submit preserves configuration spelling and blocks an oversized UTF-8 principal", async () => {
  const drafts: HdfsConnectionFormDraft[] = [];
  const dom = await mountReactDom(<I18nProvider><HdfsConnectionForm mode="edit" basis={openingConnection} config={config}
    busy={false} onCancel={() => {}} onSubmit={(draft) => drafts.push(draft)} /></I18nProvider>);
  try {
    await submit(dom.container);
    expect(drafts).toEqual([{ protocol: "hdfs", mutation: { ...openingConnection, config } }]);
    await dom.input(inputNamed(dom.container, "Client principal"), `${"用".repeat(350)}@EXAMPLE.COM`);
    await submit(dom.container);
    expect(drafts).toHaveLength(1);
    expect(dom.container.querySelector('[role="alert"]')?.textContent).toContain("UTF-8 byte limits");
    expect(document.activeElement === dom.container.querySelector('[role="alert"]')).toBe(true);
  } finally { await dom.dispose(); }
});

test("literal mounted paths preserve percent components and Mount identity", async () => {
  const drafts: { draft: HdfsMountFormDraft; mountId?: string }[] = [];
  const root = { mountId: "mount.hdfs", connectionId: "connection.hdfs", displayName: "Orders",
    root: { protocol: "hdfs" as const, config: { absolutePath: "/warehouse/%2e%2e/orders" } } };
  const dom = await mountReactDom(<I18nProvider><HdfsMountForm basis={openingMount} mountedRoot={root} busy={false}
    onCancel={() => {}} onSubmit={(draft, mountId) => drafts.push({ draft, mountId })} /></I18nProvider>);
  try {
    await submit(dom.container);
    expect(drafts).toEqual([{ draft: { protocol: "hdfs", mutation: { kind: "updateHdfsMountedRoot", expectedDocumentRevision: 17, mountId: "mount.hdfs", displayName: "Orders", root: { absolutePath: "/warehouse/%2e%2e/orders" } } }, mountId: "mount.hdfs" }]);
    expect(dom.container.querySelector('input[type="file"]')).toBeNull();
    expect(dom.container.textContent).not.toContain("Discover buckets");
  } finally { await dom.dispose(); }
});

test("protocol selection opens explicit HDFS fields without WebView credentials", async () => {
  const dom = await mountReactDom(<I18nProvider><ConnectionAccessForm mode="create" documentRevision={17} busy={false}
    onCancel={() => {}} onSubmit={() => {}} /></I18nProvider>);
  try {
    const selector = dom.container.querySelector("select");
    if (!selector) throw new Error("Missing protocol selector");
    await dom.select(selector, "hdfs");
    expect(inputNamed(dom.container, "Realm").value).toBe("");
    expect(inputNamed(dom.container, "Client principal").value).toBe("");
    expect(dom.container.querySelector('input[type="file"], input[type="password"]')).toBeNull();
    expect(dom.container.textContent).not.toContain("AWS Regional");
    expect(buttonNamed(dom.container, "Remove KDC 1").disabled).toBe(true);
    expect(buttonNamed(dom.container, "Remove DataNode mapping 1").disabled).toBe(true);
    for (let index = 1; index < 8; index += 1) await dom.click(buttonNamed(dom.container, "Add KDC endpoint"));
    expect(buttonNamed(dom.container, "Add KDC endpoint").disabled).toBe(true);
    expect(dom.container.textContent).toContain("KDC endpoints (8/8)");
    await dom.click(buttonNamed(dom.container, "Remove KDC 8"));
    expect(buttonNamed(dom.container, "Add KDC endpoint").disabled).toBe(false);
    expect(document.activeElement === buttonNamed(dom.container, "Add KDC endpoint")).toBe(true);
  } finally { await dom.dispose(); }
});

test("a busy native import prevents duplicate HDFS submission", async () => {
  const drafts: HdfsConnectionFormDraft[] = [];
  const dom = await mountReactDom(<I18nProvider><HdfsConnectionForm mode="edit" basis={openingConnection} config={config}
    busy onCancel={() => {}} onSubmit={(draft) => drafts.push(draft)} /></I18nProvider>);
  try {
    await submit(dom.container);
    expect(drafts).toHaveLength(0);
    expect(dom.container.querySelector("fieldset")?.disabled).toBe(true);
  } finally { await dom.dispose(); }
});

test("the DataNode editor refuses a sixty-fifth mapping", async () => {
  const first = config.dataNodeMappings[0];
  const full: HdfsConnectionSettingsV1 = { ...config, dataNodeMappings: [first, ...Array.from({ length: 63 }, (_, index) => ({
    ...first, advertisedEndpoint: { host: `dn-${index}.example`, port: 9866 },
  }))] };
  const dom = await mountReactDom(<I18nProvider><HdfsConnectionForm mode="edit" basis={openingConnection} config={full}
    busy={false} onCancel={() => {}} onSubmit={() => {}} /></I18nProvider>);
  try {
    expect(buttonNamed(dom.container, "Add DataNode mapping").disabled).toBe(true);
    await dom.click(buttonNamed(dom.container, "Remove DataNode mapping 64"));
    expect(buttonNamed(dom.container, "Add DataNode mapping").disabled).toBe(false);
    expect(document.activeElement === buttonNamed(dom.container, "Add DataNode mapping")).toBe(true);
    await dom.click(buttonNamed(dom.container, "Add DataNode mapping"));
    expect(buttonNamed(dom.container, "Add DataNode mapping").disabled).toBe(true);
    expect(document.activeElement?.tagName).toBe("INPUT");
  } finally { await dom.dispose(); }
});

test("an open HDFS connection draft cannot adopt a refreshed registry revision", async () => {
  const drafts: HdfsConnectionFormDraft[] = [];
  const opening = { kind: "replaceHdfsConnectionAccess" as const, expectedDocumentRevision: 17,
    connectionId: "connection.hdfs", expectedConnectionRevision: "revision.original" };
  const changed = { ...opening, expectedDocumentRevision: 18, expectedConnectionRevision: "revision.other-window" };
  const changedConfig = { ...config, clientPrincipal: "other-window@EXAMPLE.COM" };
  const draw = (basis: typeof opening, value: HdfsConnectionSettingsV1) => <I18nProvider>
    <HdfsConnectionForm mode="edit" basis={basis} config={value} busy={false}
      onCancel={() => {}} onSubmit={(draft) => drafts.push(draft)} />
  </I18nProvider>;
  const dom = await mountReactDom(draw(opening, config));
  try {
    await dom.input(inputNamed(dom.container, "Client principal"), "draft@EXAMPLE.COM");
    await dom.update(draw(changed, changedConfig));
    await submit(dom.container);
    expect(drafts).toHaveLength(0);
    expect(inputNamed(dom.container, "Client principal").value).toBe("draft@EXAMPLE.COM");
    expect(buttonNamed(dom.container, "Import keytab and save").disabled).toBe(true);
    expect(dom.container.textContent).toContain("Close this form and reopen it");
    await dom.update(<div />);
    await dom.update(draw(changed, changedConfig));
    expect(inputNamed(dom.container, "Client principal").value).toBe("other-window@EXAMPLE.COM");
    await submit(dom.container);
    expect(drafts).toEqual([{ protocol: "hdfs", mutation: { ...changed, config: changedConfig } }]);
  } finally { await dom.dispose(); }
});

test("an open HDFS mount draft cannot overwrite a refreshed path using the new document revision", async () => {
  const drafts: HdfsMountFormDraft[] = [];
  const opening = { expectedDocumentRevision: 17, connectionId: "connection.hdfs",
    expectedConnectionRevision: "revision.original", mountId: "mount.hdfs" };
  const root = { mountId: "mount.hdfs", connectionId: "connection.hdfs", displayName: "Orders",
    root: { protocol: "hdfs" as const, config: { absolutePath: "/warehouse/original" } } };
  const changed = { ...opening, expectedDocumentRevision: 18 };
  const changedRoot = { ...root, root: { ...root.root, config: { absolutePath: "/warehouse/other-window" } } };
  const draw = (basis: typeof opening, value: typeof root) => <I18nProvider>
    <HdfsMountForm basis={basis} mountedRoot={value} busy={false}
      onCancel={() => {}} onSubmit={(draft) => drafts.push(draft)} />
  </I18nProvider>;
  const dom = await mountReactDom(draw(opening, root));
  try {
    await dom.input(inputNamed(dom.container, "Absolute HDFS path"), "/warehouse/draft");
    await dom.update(draw(changed, changedRoot));
    await submit(dom.container);
    expect(drafts).toHaveLength(0);
    expect(inputNamed(dom.container, "Absolute HDFS path").value).toBe("/warehouse/draft");
    expect(buttonNamed(dom.container, "Save").disabled).toBe(true);
    expect(dom.container.textContent).toContain("Close this form and reopen it");
    await dom.update(<div />);
    await dom.update(draw(changed, changedRoot));
    expect(inputNamed(dom.container, "Absolute HDFS path").value).toBe("/warehouse/other-window");
    await submit(dom.container);
    expect(drafts).toEqual([{ protocol: "hdfs", mutation: { kind: "updateHdfsMountedRoot",
      expectedDocumentRevision: 18, mountId: "mount.hdfs", displayName: "Orders", root: { absolutePath: "/warehouse/other-window" } } }]);
  } finally { await dom.dispose(); }
});

test("registry projection refresh reaches HDFS forms without replacing their opening authority", async () => {
  const drafts: HdfsConnectionFormDraft[] = [];
  const connection = { connectionId: "connection.hdfs", connectionRevision: "revision.original",
    displayName: "HDFS", presentationOrder: 0, credentialBindingId: "binding.original",
    credentialSource: { kind: "vaultStatic" as const }, availability: "unchecked" as const,
    access: { protocol: "hdfs" as const, config } };
  const draw = (documentRevision: number, value: typeof connection) => <I18nProvider>
    <ConnectionAccessForm mode="edit" documentRevision={documentRevision} connection={value} busy={false}
      onCancel={() => {}} onSubmit={(draft) => { if (draft.protocol === "hdfs") drafts.push(draft); }} />
  </I18nProvider>;
  const dom = await mountReactDom(draw(17, connection));
  try {
    await dom.input(inputNamed(dom.container, "Client principal"), "draft@EXAMPLE.COM");
    // A fresh projection object with the same identity is not a new authority.
    await dom.update(draw(17, { ...connection, access: { ...connection.access } }));
    await submit(dom.container);
    expect(drafts).toEqual([{ protocol: "hdfs", mutation: { ...openingConnection,
      config: { ...config, clientPrincipal: "draft@EXAMPLE.COM" } } }]);
    drafts.length = 0;
    await dom.update(draw(18, { ...connection, connectionRevision: "revision.other-window",
      access: { ...connection.access, config: { ...config, clientPrincipal: "other-window@EXAMPLE.COM" } } }));
    await submit(dom.container);
    expect(drafts).toHaveLength(0);
    expect(buttonNamed(dom.container, "Import keytab and save").disabled).toBe(true);
  } finally { await dom.dispose(); }
});
