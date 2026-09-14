import { invoke } from "@tauri-apps/api/core";
import {
  FORMAT_PLUGIN_STARTUP_IDENTITIES_BY_PLATFORM,
} from "../../../src-tauri/resources/format-plugins/formatPluginStartup.generated";
import { ALL_FORMAT_FUNCTION_IDS } from "./registry";
import {
  FormatPluginStartupDecodeError,
  decodeFormatPluginStartup,
  type BlockedFormatPluginStartup,
  type ExpectedFormatPluginStartupIdentity,
  type FormatPluginStartup,
  type FormatPluginStartupDiagnosticCode,
} from "./formatPluginStartupDecode";

export const FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES = Object.freeze(
  Object.values(FORMAT_PLUGIN_STARTUP_IDENTITIES_BY_PLATFORM).map((identity) => (
    Object.freeze({ ...identity })
  )),
) satisfies readonly ExpectedFormatPluginStartupIdentity[];

export interface FormatPluginStartupLoadOptions {
  /** Test seam. Production detects the current renderer realm. */
  readonly native?: boolean;
  /** Test seam. Production invokes the one read-only Tauri command. */
  readonly readNativeStartup?: () => Promise<unknown>;
}

/**
 * Read and decode the process-owned startup result before React renders.
 * Local failures become one host-owned screen shape and never select bundled
 * implementations implicitly.
 */
export async function loadFormatPluginStartup(
  options: FormatPluginStartupLoadOptions = {},
): Promise<FormatPluginStartup> {
  const native = options.native ?? isNativeRealm();
  try {
    if (!native) {
      return decodeFormatPluginStartup(
        browserMockFormatPluginStartupWire(),
        FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES,
      );
    }
    const read = options.readNativeStartup
      ?? (() => invoke<unknown>("get_format_plugin_startup"));
    return decodeFormatPluginStartup(
      await read(),
      FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES,
    );
  } catch (error) {
    return localBlockedStartup(
      error instanceof FormatPluginStartupDecodeError
        ? "startupContractMismatch"
        : "inventoryUnavailable",
      error instanceof FormatPluginStartupDecodeError
        ? "frontend-startup"
        : "native-startup",
    );
  }
}

/** Explicit browser fixture; it follows the same strict decoder as native. */
export function browserMockFormatPluginStartupWire(): unknown {
  const identity = FORMAT_PLUGIN_EXPECTED_STARTUP_IDENTITIES[0];
  if (identity === undefined) {
    throw new Error("Generated startup identities are empty");
  }
  return {
    status: "ready",
    snapshot: {
      startupContract: {
        startupContractVersion: identity.startupContractVersion,
        startupContractDigestSha256: identity.startupContractDigestSha256,
      },
      functionCatalogSha256: identity.functionCatalogSha256,
      functions: ALL_FORMAT_FUNCTION_IDS.map((functionId) => ({
        functionId,
        ownerFormatId: functionId.startsWith("parquet.") ? "parquet" : "paimon",
        decision: "available",
      })),
    },
  };
}

function isNativeRealm(): boolean {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}

function localBlockedStartup(
  code: FormatPluginStartupDiagnosticCode,
  subject: string,
): BlockedFormatPluginStartup {
  return Object.freeze({
    status: "blocked",
    diagnostics: Object.freeze([
      Object.freeze({ code, subject }),
    ]),
  });
}
