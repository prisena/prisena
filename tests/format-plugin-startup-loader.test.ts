import { describe, expect, test } from "bun:test";
import {
  FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES,
  ALL_FORMAT_FUNCTION_IDS,
  browserMockFormatPluginStartupWire,
  decodeFormatPluginStartup,
  FormatPluginStartupDecodeError,
  loadFormatPluginStartup,
} from "../src/formats/frontend";

describe("format plugin startup loader", () => {
  test("accepts either generated macOS identity and rejects an unlisted one", () => {
    expect(FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES).toHaveLength(2);
    for (const identity of FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES) {
      const wire = structuredClone(browserMockFormatPluginStartupWire()) as {
        snapshot: {
          startupContract: {
            startupContractVersion: string;
            startupContractDigestSha256: string;
          };
          functionCatalogSha256: string;
        };
      };
      wire.snapshot.startupContract.startupContractVersion =
        identity.startupContractVersion;
      wire.snapshot.startupContract.startupContractDigestSha256 =
        identity.startupContractDigestSha256;
      wire.snapshot.functionCatalogSha256 = identity.functionCatalogSha256;
      expect(
        decodeFormatPluginStartup(
          wire,
          FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES,
        ).status,
      ).toBe("ready");
    }

    const unknown = structuredClone(browserMockFormatPluginStartupWire()) as {
      snapshot: { startupContract: { startupContractDigestSha256: string } };
    };
    unknown.snapshot.startupContract.startupContractDigestSha256 = "f".repeat(64);
    expect(() => decodeFormatPluginStartup(
      unknown,
      FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES,
    )).toThrow(FormatPluginStartupDecodeError);
    for (const invalid of [
      [],
      [
        FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES[0]!,
        FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES[0]!,
      ],
    ]) {
      try {
        decodeFormatPluginStartup(browserMockFormatPluginStartupWire(), invalid);
        throw new Error("invalid expected identity set was accepted");
      } catch (error) {
        expect(error).toBeInstanceOf(FormatPluginStartupDecodeError);
        expect((error as FormatPluginStartupDecodeError).code)
          .toBe("invalidExpectedIdentity");
      }
    }
  });

  test("browser mode explicitly decodes the complete bundled fixture", async () => {
    let invoked = false;
    const startup = await loadFormatPluginStartup({
      native: false,
      readNativeStartup: async () => {
        invoked = true;
        throw new Error("must not invoke");
      },
    });
    expect(invoked).toBe(false);
    expect(startup.status).toBe("ready");
    if (startup.status !== "ready") throw new Error("browser startup blocked");
    expect(startup.snapshot.functions).toHaveLength(
      ALL_FORMAT_FUNCTION_IDS.length,
    );
    expect(startup.snapshot.functions.every(
      (entry) => entry.decision === "available",
    )).toBe(true);
  });

  test("native decode and invoke failures become bounded blocked state", async () => {
    const malformed = await loadFormatPluginStartup({
      native: true,
      readNativeStartup: async () => ({ status: "ready", path: "/secret" }),
    });
    expect(malformed).toEqual({
      status: "blocked",
      diagnostics: [{
        code: "startupContractMismatch",
        subject: "frontend-startup",
      }],
    });

    const unavailable = await loadFormatPluginStartup({
      native: true,
      readNativeStartup: async () => {
        throw new Error("credential=/secret/token");
      },
    });
    expect(unavailable).toEqual({
      status: "blocked",
      diagnostics: [{
        code: "inventoryUnavailable",
        subject: "native-startup",
      }],
    });
    expect(JSON.stringify(unavailable)).not.toContain("secret");
  });
});
