import { expect, test } from "bun:test";
import { act } from "react";
import { I18nProvider, messages as en } from "../src/i18n";
import type { ConnectionProjection } from "../src/api";
import type { FtpsCertificateFactsV1, FtpsConnectionSettingsV1 } from "../src/generated/wire/types";
import type { FtpsConnectionFormDraft, FtpsMountFormDraft } from "../src/types";
import { ConnectionAccessForm, MountRootForm } from "../src/components/connections/ConnectionsSidebar";
import {
  anonymousFtpsUsername,
  FtpsConnectionForm,
  FtpsMountForm,
  validFtpsAbsolutePath,
  validFtpsDisplayName,
  validFtpsHost,
  validFtpsUsername,
} from "../src/components/connections/FtpsConnectionForm";
import { FtpsTrustPanel } from "../src/components/connections/FtpsTrustPanel";
import { FtpsRootCheckResult } from "../src/components/connections/FtpsRootCheckResult";
import { englishMarkup as render } from "./markupQueries";
import { buttonNamed, mountReactDom } from "./reactDomFixture";

const config: FtpsConnectionSettingsV1 = {
  schemaVersion: 1, host: "fd00::1", port: 2121, mode: "explicit", username: "partner",
};
const opening = { kind: "replaceFtpsConnectionAccess" as const, expectedDocumentRevision: 9,
  connectionId: "connection.ftps", expectedConnectionRevision: "revision.ftps.1" };
const openingMount = { expectedDocumentRevision: 9, connectionId: "connection.ftps",
  expectedConnectionRevision: "revision.ftps.1", mountId: "mount.ftps" };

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

test("the FTPS form has no password, file or fingerprint field and says what reaches the server before trust", () => {
  const markup = render(<FtpsConnectionForm mode="edit" basis={opening} config={config} busy={false}
    onCancel={() => {}} onSubmit={() => {}} />);
  expect(markup).toContain("fd00::1");
  expect(markup).toContain("2121");
  expect(markup).toContain("partner");
  expect(markup).not.toContain('type="password"');
  expect(markup).not.toContain('type="file"');
  expect(markup).not.toMatch(/([0-9A-F]{2}:){31}[0-9A-F]{2}/);
  expect(markup).toContain("Native password entry");
  expect(markup).toContain("Every access edit enters a new password");
  expect(markup).toContain("Enter password and save");
  // Explicit mode: AUTH TLS, the ClientHello and maybe a TLS 1.3
  // compatibility CCS (WP11b review F5); never "nothing was sent".
  expect(markup).toContain("Prisena sends AUTH TLS and the TLS ClientHello, and with TLS 1.3 possibly a compatibility ChangeCipherSpec");
  expect(markup).toContain("The user name and password are never sent.");
  expect(markup).not.toMatch(/nothing was sent/i);
  // TLS only: no plaintext or anonymous choice exists.
  expect(markup).not.toMatch(/value="(plain|ftp|anonymous)"/);
  expect(markup).toContain("Anonymous FTP is not supported");
});

test("the mode selects its default port only while the port is still the previous default", async () => {
  const drafts: FtpsConnectionFormDraft[] = [];
  const dom = await mountReactDom(<I18nProvider><FtpsConnectionForm mode="create"
    basis={{ kind: "createFtpsConnection", expectedDocumentRevision: 3, presentationOrder: 2 }}
    busy={false} onCancel={() => {}} onSubmit={(draft) => drafts.push(draft)} /></I18nProvider>);
  try {
    const port = () => inputNamed(dom.container, "Control port").value;
    expect(port()).toBe("21");
    await dom.click(dom.container.querySelector<HTMLInputElement>('input[value="implicit"]')!);
    expect(port()).toBe("990");
    expect(dom.container.textContent).toContain("Prisena sends the TLS ClientHello, and with TLS 1.3 possibly a compatibility ChangeCipherSpec");
    await dom.click(dom.container.querySelector<HTMLInputElement>('input[value="explicit"]')!);
    expect(port()).toBe("21");
    // A port the user chose stays when the mode changes.
    await dom.input(inputNamed(dom.container, "Control port"), "2121");
    await dom.click(dom.container.querySelector<HTMLInputElement>('input[value="implicit"]')!);
    expect(port()).toBe("2121");
    await dom.input(inputNamed(dom.container, "Name"), "Partner");
    await dom.input(inputNamed(dom.container, "Server host or IP address"), "ftp.example.test");
    await dom.input(inputNamed(dom.container, "FTP user name"), "partner");
    await submit(dom.container);
    expect(drafts).toEqual([{ protocol: "ftps", mutation: {
      kind: "createFtpsConnection", expectedDocumentRevision: 3, presentationOrder: 2, displayName: "Partner",
      config: { schemaVersion: 1, host: "ftp.example.test", port: 2121, mode: "implicit", username: "partner" },
    } }]);
  } finally { await dom.dispose(); }
});

test("submitting keeps the exact spelling and refuses what native admission would refuse", async () => {
  const drafts: FtpsConnectionFormDraft[] = [];
  const dom = await mountReactDom(<I18nProvider><FtpsConnectionForm mode="edit" basis={opening} config={config}
    busy={false} onCancel={() => {}} onSubmit={(draft) => drafts.push(draft)} /></I18nProvider>);
  try {
    await submit(dom.container);
    expect(drafts).toEqual([{ protocol: "ftps", mutation: { ...opening, config } }]);
    // The anonymous login names have their own explanation (D7).
    await dom.input(inputNamed(dom.container, "FTP user name"), "Anonymous");
    await submit(dom.container);
    expect(drafts).toHaveLength(1);
    expect(dom.container.querySelector('[role="alert"]')?.textContent).toContain("Anonymous FTP is not supported");
    expect(document.activeElement === dom.container.querySelector('[role="alert"]')).toBe(true);
    await dom.input(inputNamed(dom.container, "FTP user name"), "partner\u0007");
    await submit(dom.container);
    expect(drafts).toHaveLength(1);
    expect(dom.container.querySelector('[role="alert"]')?.textContent).toContain("128 ASCII letters");
    await dom.input(inputNamed(dom.container, "FTP user name"), "partner");
    for (const host of ["ftp.example.test:21", "a..b", "-ftp.example.test", "ftp-.example.test", "10.0.0.256", "user@host"]) {
      await dom.input(inputNamed(dom.container, "Server host or IP address"), host);
      await submit(dom.container);
      expect(drafts).toHaveLength(1);
    }
    await dom.input(inputNamed(dom.container, "Server host or IP address"), "ftp.example.test");
    await submit(dom.container);
    expect(drafts[1]).toEqual({ protocol: "ftps", mutation: { ...opening, config: { ...config, host: "ftp.example.test" } } });
    expect(dom.container.textContent).toContain("Another host or port starts untrusted");
  } finally { await dom.dispose(); }
});

test("FTPS is offered only on the opt-in Storage Browser path and a legacy row stays read-only", async () => {
  const closed = render(<ConnectionAccessForm mode="create" documentRevision={3} busy={false}
    onCancel={() => {}} onSubmit={() => {}} />);
  expect(closed).not.toContain('value="ftps"');
  const drafts: FtpsConnectionFormDraft[] = [];
  const dom = await mountReactDom(<I18nProvider><ConnectionAccessForm mode="create" documentRevision={3}
    presentationOrder={4} busy={false} ftpsAvailable onCancel={() => {}}
    onSubmit={(draft) => { if (draft.protocol === "ftps") drafts.push(draft); }} /></I18nProvider>);
  try {
    const selector = dom.container.querySelector("select");
    if (!selector) throw new Error("Missing protocol selector");
    await dom.select(selector, "ftps");
    expect(inputNamed(dom.container, "Control port").value).toBe("21");
    expect(dom.container.querySelector('input[type="file"], input[type="password"]')).toBeNull();
    await dom.input(inputNamed(dom.container, "Name"), "Partner");
    await dom.input(inputNamed(dom.container, "Server host or IP address"), "192.0.2.21");
    await dom.input(inputNamed(dom.container, "FTP user name"), "partner");
    await submit(dom.container);
    expect(drafts).toEqual([{ protocol: "ftps", mutation: {
      kind: "createFtpsConnection", expectedDocumentRevision: 3, presentationOrder: 4, displayName: "Partner",
      config: { schemaVersion: 1, host: "192.0.2.21", port: 21, mode: "explicit", username: "partner" },
    } }]);
  } finally { await dom.dispose(); }
  const saved: ConnectionProjection = {
    connectionId: "connection.ftps", connectionRevision: "revision.ftps.1", displayName: "Partner", presentationOrder: 0,
    access: { protocol: "ftps", config }, credentialBindingId: "binding", credentialSource: { kind: "vaultStatic" },
    availability: "unchecked",
  };
  const unavailable = render(<ConnectionAccessForm mode="edit" documentRevision={3} connection={saved} busy={false}
    onCancel={() => {}} onSubmit={() => {}} />);
  expect(unavailable).toContain("FTPS needs the Storage Browser");
  expect(unavailable).not.toContain("<form");
  const mountUnavailable = render(<MountRootForm documentRevision={3} connection={saved} discovery={{ kind: "idle" }}
    busy={false} onCancel={() => {}} onDiscover={() => {}} onSubmit={() => {}} />);
  expect(mountUnavailable).toContain("FTPS needs the Storage Browser");
  expect(mountUnavailable).not.toContain("<form");
});

test("a mounted path is literal and absolute and never carries a control-line break", async () => {
  expect(validFtpsAbsolutePath("/")).toBe(true);
  expect(validFtpsAbsolutePath("/pub/%2e%2e/outbox")).toBe(true);
  expect(validFtpsAbsolutePath("/tab\there")).toBe(true);
  for (const path of ["", "pub", "/pub/", "/pub//x", "/pub/./x", "/pub/../x", "/pub\u0000x", "/pub\rx", "/pub\nSTOR x",
    `/${"a/".repeat(256)}a`, `/${"a".repeat(4096)}`]) {
    expect(validFtpsAbsolutePath(path)).toBe(false);
  }
  const drafts: { draft: FtpsMountFormDraft; mountId?: string }[] = [];
  const root = { mountId: "mount.ftps", connectionId: "connection.ftps", displayName: "Outbox",
    root: { protocol: "ftps" as const, config: { absolutePath: "/pub/%2e%2e/outbox" } } };
  const dom = await mountReactDom(<I18nProvider><FtpsMountForm basis={openingMount} mountedRoot={root} busy={false}
    onCancel={() => {}} onSubmit={(draft, mountId) => drafts.push({ draft, mountId })} /></I18nProvider>);
  try {
    await submit(dom.container);
    expect(drafts).toEqual([{ draft: { protocol: "ftps", mutation: { kind: "updateFtpsMountedRoot",
      expectedDocumentRevision: 9, mountId: "mount.ftps", displayName: "Outbox",
      root: { absolutePath: "/pub/%2e%2e/outbox" } } }, mountId: "mount.ftps" }]);
    await dom.input(inputNamed(dom.container, "Absolute server path"), "/pub/outbox/");
    await submit(dom.container);
    expect(drafts).toHaveLength(1);
    expect(dom.container.querySelector('[role="alert"]')?.textContent).toContain("no trailing slash");
  } finally { await dom.dispose(); }
});

test("hosts follow the SFTP rule and the TLS server-name rule rustls applies", () => {
  for (const host of ["ftp.example.test", "files_1.example.test", "example.com.", "192.0.2.10", "fd00::1", "::1", "localhost"]) {
    expect({ host, valid: validFtpsHost(host) }).toEqual({ host, valid: true });
  }
  for (const host of ["", "a..b", ".", "-a.example", "a-.example", "10.0.0.256", "01.2.3.4", "1.2.3", "123",
    "ftp.example.test:21", "[fd00::1]", "fd00::1%en0", "user@host", "ftp://host", `${"a".repeat(64)}.example`, "h".repeat(254)]) {
    expect({ host, valid: validFtpsHost(host) }).toEqual({ host, valid: false });
  }
});

test("user names refuse the anonymous logins and anything that could forge a native sheet line", () => {
  expect(validFtpsUsername("partner")).toBe(true);
  expect(validFtpsUsername("ftpuser")).toBe(true);
  expect(validFtpsUsername("user@example.com")).toBe(true);
  expect(validFtpsUsername("DOMAIN\\user")).toBe(true);
  for (const username of ["", "anonymous", "ANONYMOUS", "ftp", "Ftp", "u".repeat(129), "用户", "-x", "a b",
    "a\r\nPASS x", "a b", "a‮b"]) {
    expect({ username, valid: validFtpsUsername(username) }).toEqual({ username, valid: false });
  }
  expect(anonymousFtpsUsername("Anonymous")).toBe(true);
  expect(anonymousFtpsUsername("anonymous1")).toBe(false);
  expect(validFtpsDisplayName("Partner 文件 – Outbox")).toBe(true);
  for (const name of ["", "a".repeat(257), "Partner\nServer: evil", "Partner ", "Partner‮evil", "Partner‍"]) {
    expect(validFtpsDisplayName(name)).toBe(false);
  }
});

const certificateFacts: FtpsCertificateFactsV1 = {
  subject: "CN=ftp.example.test, O=Example",
  issuer: "CN=Example CA",
  subjectAlternativeNames: ["DNS:ftp.example.test", "IP:192.0.2.21"],
  unshownAlternativeNames: 2,
  notBefore: "2026-01-01T00:00:00Z",
  notAfter: "2027-01-01T00:00:00Z",
};

test("the trust panel shows the certificate's facts verbatim and confirms only through the native reference", async () => {
  const base: ConnectionProjection = {
    connectionId: "connection.ftps", connectionRevision: "revision.ftps.1", displayName: "Partner", presentationOrder: 0,
    access: { protocol: "ftps", config: { ...config, host: "ftp.example.test", port: 21 } },
    credentialBindingId: "binding", credentialSource: { kind: "vaultStatic" }, availability: "unchecked",
  };
  const presentedFingerprint = Array.from({ length: 32 }, () => "BB").join(":");
  const trustedFingerprint = Array.from({ length: 32 }, () => "AA").join(":");
  const presented = {
    observationId: `ftps-certificate-observation-${"0".repeat(31)}1`, host: "ftp.example.test", port: 21,
    fingerprint: presentedFingerprint, facts: certificateFacts, observedAtUnixMs: 1_790_000_000_000,
  };
  const trusted = { host: "ftp.example.test", port: 21, fingerprint: trustedFingerprint,
    facts: { ...certificateFacts, subject: "CN=old.example.test", unshownAlternativeNames: 0 },
    trustEpoch: 1, confirmedAtUnixMs: 1_789_000_000_000 };

  const first = render(<FtpsTrustPanel connection={{ ...base, certificateObservation: { ...presented, kind: "firstContact", trustEpoch: 0 } }}
    busy={false} onConfirm={() => {}} onDismiss={() => {}} />);
  expect(first).toContain('data-ftps-trust="firstContact"');
  expect(first).toContain(presentedFingerprint);
  expect(first).toContain("CN=ftp.example.test, O=Example");
  expect(first).toContain("DNS:ftp.example.test");
  expect(first).toContain("+2 not shown");
  expect(first).toContain("Until 2027-01-01T00:00:00Z");
  expect(first).toContain("Explicit FTPS (AUTH TLS)");
  expect(first).toContain("Verify certificate…");
  expect(first).toContain("The user name and password were never sent.");
  expect(first).toContain('data-ftps-sent-before-trust="explicit"');
  expect(first).not.toMatch(/nothing was sent/i);
  expect(first).toContain("The native sheet shows what Prisena itself observed");
  expect(first).toContain("does not check them");

  const changed = render(<FtpsTrustPanel connection={{ ...base, certificateTrust: trusted,
    certificateObservation: { ...presented, kind: "changed", trustEpoch: 1 } }} busy={false} onConfirm={() => {}} onDismiss={() => {}} />);
  expect(changed).toContain(trustedFingerprint);
  expect(changed).toContain(presentedFingerprint);
  expect(changed).toContain('data-ftps-certificate="trusted"');
  expect(changed).toContain('data-ftps-certificate="presented"');
  expect(changed).toContain("CN=old.example.test");
  expect(changed).toContain("Compare and replace…");
  expect(changed).toContain("retrying or refreshing does not bypass this");
  expect(changed.indexOf('data-ftps-certificate="trusted"')).toBeLessThan(changed.indexOf('data-ftps-certificate="presented"'));

  const matched = render(<FtpsTrustPanel connection={{ ...base, certificateTrust: trusted }} busy={false}
    onConfirm={() => {}} onDismiss={() => {}} />);
  expect(matched).toContain("Not since Prisena started");
  expect(matched).not.toContain("<button");

  const untrusted = render(<FtpsTrustPanel connection={base} busy={false} onConfirm={() => {}} onDismiss={() => {}} />);
  expect(untrusted).toContain('data-ftps-trust="untrusted"');
  expect(untrusted).not.toContain("<button");

  let confirmed = 0;
  let dismissed = 0;
  const dom = await mountReactDom(<I18nProvider><FtpsTrustPanel
    connection={{ ...base, certificateObservation: { ...presented, kind: "firstContact", trustEpoch: 0 } }}
    busy={false} onConfirm={() => { confirmed += 1; }} onDismiss={() => { dismissed += 1; }} /></I18nProvider>);
  try {
    await dom.click(buttonNamed(dom.container, "Verify certificate…"));
    await dom.click(buttonNamed(dom.container, "Dismiss"));
    expect([confirmed, dismissed]).toEqual([1, 1]);
    expect(dom.container.querySelector('[role="status"]')).not.toBeNull();
  } finally { await dom.dispose(); }
});

test("a Check result names its completeness and always shows FTP's limits", () => {
  const record = (outcome: Parameters<typeof FtpsRootCheckResult>[0]["record"]["outcome"]) => render(<FtpsRootCheckResult record={{
    connectionRevision: "revision.ftps.1", trustEpoch: 1, absolutePath: "/pub/outbox", outcome,
  }} />);
  const reported = record({ kind: "directory", completeness: "serverReported", entries: 1234, omittedNames: 0, serverTruncated: false });
  expect(reported).toContain('data-ftps-root-check="directory"');
  expect(reported).toContain("1,234 names");
  expect(reported).toContain(en["connections.ftp.check.limits"].slice(0, 30));
  expect(record({ kind: "directory", completeness: "firstBatchOnly", entries: 501, omittedNames: 0, serverTruncated: false }))
    .toContain("Only the first 501 names were read; more names followed them.");
  // A known truncation names both of its causes, each in its own line (F1).
  const truncated = record({ kind: "directory", completeness: "knownTruncated", entries: 7, omittedNames: 2, serverTruncated: true });
  expect(truncated).toContain("completion reply said it truncated the listing.");
  expect(truncated).toContain("Prisena omitted names it cannot represent or lines it cannot read: 2.");
  expect(truncated).toContain("is-warning");
  // An interrupted listing is a warning that claims nothing about the contents (F1b).
  const interrupted = record({ kind: "interrupted", entries: 0, issue: { code: "protocol", recovery: "explicitRetry", message: "Protocol" } });
  expect(interrupted).toContain('data-ftps-root-check="interrupted"');
  expect(interrupted).toContain("may be incomplete");
  expect(interrupted).toContain("is-warning");
  expect(record({ kind: "notDirectory", entryKind: "symlink" })).toContain("Prisena does not verify where it points");
  const indeterminate = record({ kind: "indeterminate", issue: { code: "unknownCause", recovery: "budgetedPermissionRecheck", message: "550" } });
  expect(indeterminate).toContain("550");
  expect(indeterminate).toContain("No file content was read");
  expect(record({ kind: "notQualified", finding: "dataProtectionRefused", issue: { code: "unsupportedPath", recovery: "terminal", message: "Prot" } }))
    .toContain("PBSZ 0 / PROT P");
});
