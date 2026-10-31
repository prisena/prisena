import { expect, test } from "bun:test";
import { act } from "react";
import { I18nProvider } from "../src/i18n";
import type { ConnectionProjection } from "../src/api";
import type { SftpConnectionSettingsV1 } from "../src/generated/wire/types";
import type { SftpConnectionFormDraft, SftpMountFormDraft } from "../src/types";
import { ConnectionAccessForm } from "../src/components/connections/ConnectionsSidebar";
import {
  SftpConnectionForm,
  SftpMountForm,
  validIpv6Literal,
  validSftpAbsolutePath,
  validSftpDisplayName,
  validSftpHost,
  validSftpUsername,
} from "../src/components/connections/SftpConnectionForm";
import { messages as en } from "../src/i18n";
import { SftpTrustPanel } from "../src/components/connections/SftpTrustPanel";
import { englishMarkup as render } from "./markupQueries";
import { buttonNamed, mountReactDom } from "./reactDomFixture";

const config: SftpConnectionSettingsV1 = {
  schemaVersion: 1, host: "fd00::1", port: 2222, username: "browse", authentication: "openSshPrivateKey",
};
const opening = { kind: "replaceSftpConnectionAccess" as const, expectedDocumentRevision: 9,
  connectionId: "connection.sftp", expectedConnectionRevision: "revision.sftp.1" };
const openingMount = { expectedDocumentRevision: 9, connectionId: "connection.sftp",
  expectedConnectionRevision: "revision.sftp.1", mountId: "mount.sftp" };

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

test("the SFTP form has no credential, key path or fingerprint field and names its native sheet", () => {
  const markup = render(<SftpConnectionForm mode="edit" basis={opening} config={config} busy={false}
    onCancel={() => {}} onSubmit={() => {}} />);
  expect(markup).toContain("fd00::1");
  expect(markup).toContain("2222");
  expect(markup).toContain("browse");
  expect(markup).not.toContain('type="password"');
  expect(markup).not.toContain('type="file"');
  expect(markup).not.toContain("SHA256:");
  expect(markup).toContain("Native credential entry");
  expect(markup).toContain("Every access edit enters a new password or private key");
  expect(markup).toContain("RSA, DSA, security-key and certificate keys are not accepted");
  expect(markup).toContain("Choose key and save");
  expect(markup).not.toContain("ssh-agent");
});

test("submitting keeps the exact spelling and refuses values native admission would refuse", async () => {
  const drafts: SftpConnectionFormDraft[] = [];
  const dom = await mountReactDom(<I18nProvider><SftpConnectionForm mode="edit" basis={opening} config={config}
    busy={false} onCancel={() => {}} onSubmit={(draft) => drafts.push(draft)} /></I18nProvider>);
  try {
    await submit(dom.container);
    expect(drafts).toEqual([{ protocol: "sftp", mutation: { ...opening, config } }]);
    await dom.input(inputNamed(dom.container, "SSH user name"), "browse\u0007");
    await submit(dom.container);
    expect(drafts).toHaveLength(1);
    expect(dom.container.querySelector('[role="alert"]')?.textContent).toContain("128 ASCII letters");
    expect(document.activeElement === dom.container.querySelector('[role="alert"]')).toBe(true);
    await dom.input(inputNamed(dom.container, "SSH user name"), "browse");
    await dom.input(inputNamed(dom.container, "Server host or IP address"), "user@host");
    await submit(dom.container);
    expect(drafts).toHaveLength(1);
    // A port typed into the host field is refused here, as natively.
    await dom.input(inputNamed(dom.container, "Server host or IP address"), "sftp.example.test:2222");
    await submit(dom.container);
    expect(drafts).toHaveLength(1);
    await dom.input(inputNamed(dom.container, "Server host or IP address"), "sftp.example.test");
    await dom.click(dom.container.querySelector<HTMLInputElement>('input[value="password"]')!);
    await submit(dom.container);
    expect(drafts[1]).toEqual({ protocol: "sftp", mutation: { ...opening, config: {
      ...config, host: "sftp.example.test", authentication: "password",
    } } });
    expect(dom.container.textContent).toContain("Another host or port starts untrusted");
  } finally { await dom.dispose(); }
});

test("SFTP is offered only on the opt-in Storage Browser path", async () => {
  const closed = render(<ConnectionAccessForm mode="create" documentRevision={3} busy={false}
    onCancel={() => {}} onSubmit={() => {}} />);
  expect(closed).not.toContain('value="sftp"');
  const drafts: SftpConnectionFormDraft[] = [];
  const dom = await mountReactDom(<I18nProvider><ConnectionAccessForm mode="create" documentRevision={3}
    presentationOrder={4} busy={false} sftpAvailable onCancel={() => {}}
    onSubmit={(draft) => { if (draft.protocol === "sftp") drafts.push(draft); }} /></I18nProvider>);
  try {
    const selector = dom.container.querySelector("select");
    if (!selector) throw new Error("Missing protocol selector");
    await dom.select(selector, "sftp");
    expect(inputNamed(dom.container, "SSH port").value).toBe("22");
    expect(dom.container.querySelector('input[type="file"], input[type="password"]')).toBeNull();
    await dom.input(inputNamed(dom.container, "Name"), "Archive");
    await dom.input(inputNamed(dom.container, "Server host or IP address"), "sftp.example.test");
    await dom.input(inputNamed(dom.container, "SSH user name"), "browse");
    await submit(dom.container);
    expect(drafts).toEqual([{ protocol: "sftp", mutation: {
      kind: "createSftpConnection", expectedDocumentRevision: 3, presentationOrder: 4, displayName: "Archive",
      config: { schemaVersion: 1, host: "sftp.example.test", port: 22, username: "browse", authentication: "openSshPrivateKey" },
    } }]);
  } finally { await dom.dispose(); }
  const saved: ConnectionProjection = {
    connectionId: "connection.sftp", connectionRevision: "revision.sftp.1", displayName: "Archive", presentationOrder: 0,
    access: { protocol: "sftp", config }, credentialBindingId: "binding", credentialSource: { kind: "vaultStatic" },
    availability: "unchecked",
  };
  const unavailable = render(<ConnectionAccessForm mode="edit" documentRevision={3} connection={saved} busy={false}
    onCancel={() => {}} onSubmit={() => {}} />);
  expect(unavailable).toContain("SFTP needs the Storage Browser");
  expect(unavailable).not.toContain("<form");
});

test("a mounted path is literal, absolute and never normalized", async () => {
  expect(validSftpAbsolutePath("/")).toBe(true);
  expect(validSftpAbsolutePath("/srv/%2e%2e/exports")).toBe(true);
  for (const path of ["", "srv", "/srv/", "/srv//x", "/srv/./x", "/srv/../x", "/srv\u0000x", `/${"a/".repeat(256)}a`]) {
    expect(validSftpAbsolutePath(path)).toBe(false);
  }
  expect(validSftpHost("sftp.example.test")).toBe(true);
  expect(validSftpHost("fd00::1")).toBe(true);
  for (const host of ["", "[fd00::1]", "user@host", "host/path", "h".repeat(254)]) expect(validSftpHost(host)).toBe(false);
  const drafts: { draft: SftpMountFormDraft; mountId?: string }[] = [];
  const root = { mountId: "mount.sftp", connectionId: "connection.sftp", displayName: "Exports",
    root: { protocol: "sftp" as const, config: { absolutePath: "/srv/%2e%2e/exports" } } };
  const dom = await mountReactDom(<I18nProvider><SftpMountForm basis={openingMount} mountedRoot={root} busy={false}
    onCancel={() => {}} onSubmit={(draft, mountId) => drafts.push({ draft, mountId })} /></I18nProvider>);
  try {
    await submit(dom.container);
    expect(drafts).toEqual([{ draft: { protocol: "sftp", mutation: { kind: "updateSftpMountedRoot",
      expectedDocumentRevision: 9, mountId: "mount.sftp", displayName: "Exports",
      root: { absolutePath: "/srv/%2e%2e/exports" } } }, mountId: "mount.sftp" }]);
    await dom.input(inputNamed(dom.container, "Absolute server path"), "/srv/exports/");
    await submit(dom.container);
    expect(drafts).toHaveLength(1);
    expect(dom.container.querySelector('[role="alert"]')?.textContent).toContain("no trailing slash");
  } finally { await dom.dispose(); }
});

test("a host with a colon is an IPv6 literal, never a name with a port (WP10b review F15)", () => {
  // Mirrors native valid_sftp_host: a ':' admits an unbracketed IPv6 literal
  // as Rust's Ipv6Addr reads it, and nothing else; brackets and zones are refused.
  expect(validSftpHost("sftp.example.test:2222")).toBe(false);
  expect(validSftpHost("192.0.2.10:22")).toBe(false);
  for (const literal of ["::", "::1", "fd00::1", "1:2:3:4:5:6:7:8", "1:2:3:4:5:6:7::", "::ffff:192.0.2.1", "1:2:3:4:5:6:1.2.3.4"]) {
    expect(validIpv6Literal(literal)).toBe(true);
    expect(validSftpHost(literal)).toBe(true);
  }
  for (const literal of ["fd00::1%en0", "[fd00::1]", "1::2::3", "1:::2", "1:", ":1:2:3:4:5:6:7", "1:2:3:4:5:6:7",
    "::1:2:3:4:5:6:7:8", "1:2:3:4:5:6::1.2.3.4", "1.2.3.4::", "::ffff:01.2.3.4", "::ffff:256.2.3.4", "12345::"]) {
    expect(validIpv6Literal(literal)).toBe(false);
    expect(validSftpHost(literal)).toBe(false);
  }
});

test("user names and Connection names refuse what could forge a native sheet line (WP10b review P1-1)", () => {
  expect(validSftpUsername("browse")).toBe(true);
  expect(validSftpUsername("DOMAIN\\user.name@example-1")).toBe(true);
  expect(validSftpUsername("u".repeat(128))).toBe(true);
  for (const username of ["", "u".repeat(129), "用户", "-oProxyCommand", "browse\u0007", "browse\u2028x", "browse\u202ex", "two words"]) {
    expect(validSftpUsername(username)).toBe(false);
  }
  expect(validSftpDisplayName("Archive 文件 – Exports")).toBe(true);
  for (const name of ["", "a".repeat(257), "Archive\nServer: evil", "Archive\u2028", "Archive\u202eevil", "Archive\u200d"]) {
    expect(validSftpDisplayName(name)).toBe(false);
  }
});

test("the SFTP Edit Access notice does not borrow S3's retained-access promise (WP10b review F10)", () => {
  // SFTP acquires per operation and rechecks the Binding each time: an edit
  // starts rebinding open Roots at once; only issued material finishes.
  const message = en["connections.sftp.replaceCredentialMessage"];
  expect(message).not.toMatch(/keeps its original access/);
  expect(message).toMatch(/rebinding at once/);
  expect(message).toMatch(/only operations that already read the previous credential finish/);
});

test("the trust panel confirms only through the native reference and explains a certificate", async () => {
  const base: ConnectionProjection = {
    connectionId: "connection.sftp", connectionRevision: "revision.sftp.1", displayName: "Archive", presentationOrder: 0,
    access: { protocol: "sftp", config: { ...config, host: "sftp.example.test", port: 22 } },
    credentialBindingId: "binding", credentialSource: { kind: "vaultStatic" }, availability: "unchecked",
  };
  const presented = {
    observationId: `sftp-host-key-observation-${"0".repeat(31)}1`, host: "sftp.example.test", port: 22,
    algorithm: "ssh-ed25519", fingerprint: `SHA256:${"N".repeat(43)}`, observedAtUnixMs: 1_790_000_000_000,
  };
  const trusted = { host: "sftp.example.test", port: 22, algorithm: "ssh-ed25519",
    fingerprint: `SHA256:${"O".repeat(43)}`, trustEpoch: 1, confirmedAtUnixMs: 1_789_000_000_000 };

  const first = render(<SftpTrustPanel connection={{ ...base, hostKeyObservation: { ...presented, kind: "firstContact", trustEpoch: 0 } }}
    busy={false} onConfirm={() => {}} onDismiss={() => {}} />);
  expect(first).toContain('data-sftp-trust="firstContact"');
  expect(first).toContain(presented.fingerprint);
  expect(first).toContain("Verify fingerprint…");
  // The SSH identification and key exchange were sent; no user name or credential was.
  expect(first).not.toContain("before sending anything");
  expect(first).toContain("no user name or credential was sent");
  expect(first).toContain("The native sheet shows what Prisena itself observed");

  const changed = render(<SftpTrustPanel connection={{ ...base, hostKeyTrust: trusted,
    hostKeyObservation: { ...presented, kind: "changed", trustEpoch: 1 } }} busy={false} onConfirm={() => {}} onDismiss={() => {}} />);
  expect(changed).toContain(trusted.fingerprint);
  expect(changed).toContain(presented.fingerprint);
  expect(changed).toContain('data-sftp-key="trusted"');
  expect(changed).toContain('data-sftp-key="presented"');
  expect(changed).toContain("Compare and replace…");
  expect(changed).toContain("retrying or refreshing does not bypass this");

  const certificate = render(<SftpTrustPanel connection={{ ...base, hostKeyObservation: { ...presented, kind: "certificateRefused", trustEpoch: 0 } }}
    busy={false} onConfirm={() => {}} onDismiss={() => {}} />);
  expect(certificate).toContain("trusts no certificate authority");
  expect(certificate).not.toContain("Verify fingerprint…");
  expect(certificate).toContain("Dismiss");

  const matched = render(<SftpTrustPanel connection={{ ...base, hostKeyTrust: trusted }} busy={false}
    onConfirm={() => {}} onDismiss={() => {}} />);
  expect(matched).toContain("Not since Prisena started");
  expect(matched).not.toContain("<button");

  let confirmed = 0;
  let dismissed = 0;
  const dom = await mountReactDom(<I18nProvider><SftpTrustPanel
    connection={{ ...base, hostKeyObservation: { ...presented, kind: "firstContact", trustEpoch: 0 } }}
    busy={false} onConfirm={() => { confirmed += 1; }} onDismiss={() => { dismissed += 1; }} /></I18nProvider>);
  try {
    await dom.click(buttonNamed(dom.container, "Verify fingerprint…"));
    await dom.click(buttonNamed(dom.container, "Dismiss"));
    expect([confirmed, dismissed]).toEqual([1, 1]);
    expect(dom.container.querySelector('[role="status"]')).not.toBeNull();
  } finally { await dom.dispose(); }
});
