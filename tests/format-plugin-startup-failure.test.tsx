import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  FormatPluginStartupFailure,
  decodeFormatPluginStartup,
  type BlockedFormatPluginStartup,
} from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";

const expected = {
  startupContractVersion: "prisena-format-plugin-startup-contract-v1",
  startupContractDigestSha256: "a".repeat(64),
  functionCatalogSha256: "b".repeat(64),
};

function render(startup: BlockedFormatPluginStartup): string {
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <FormatPluginStartupFailure startup={startup} />
    </I18nProvider>,
  );
}

describe("format plugin startup failure", () => {
  test("renders only host-owned actionable copy and validated stable identifiers", () => {
    const startup = decodeFormatPluginStartup({
      status: "blocked",
      diagnostics: [
        { code: "artifactIdentityMismatch", subject: "parquet-worker" },
        { code: "startupContractMismatch", subject: "paimon.worker-v1" },
      ],
    }, expected);
    if (startup.status !== "blocked") throw new Error("blocked startup");
    const markup = render(startup);

    expect(markup).toContain('role="alert"');
    expect(markup).toContain("Format support could not start");
    expect(markup).toContain("rejected the selected first-party format inventory");
    expect(markup).toContain("artifactIdentityMismatch");
    expect(markup).toContain("parquet-worker");
    expect(markup).toContain("paimon.worker-v1");
    expect(markup).toContain("Rebuild or reinstall");
  });

  test("accepts only the blocked result shape at its public type boundary", () => {
    const startup = decodeFormatPluginStartup({
      status: "blocked",
      diagnostics: [{ code: "inventoryUnavailable", subject: "inventory.json" }],
    }, expected);
    if (startup.status !== "blocked") throw new Error("blocked startup");
    const markup = render(startup);
    expect(markup.match(/<li/g)).toHaveLength(1);
    expect(markup).not.toContain("notSelected");
  });
});
