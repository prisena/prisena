import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { RetryFormatCapabilityEntryRequest } from "../../generated/wire/types";
import type { FormatCapabilityStoreDependencies } from "./store";

/** The application-wide invalidation hint emitted to every Window. */
export const FORMAT_CAPABILITY_DIRECTORY_CHANGED_EVENT = "format-capability-directory-changed";

export type NativeCapabilityDirectoryDependencies = Pick<
  FormatCapabilityStoreDependencies,
  "listen" | "read" | "retry"
>;

/**
 * The three native seams a realm uses: one read-only full snapshot command,
 * one revision event and one exact-revision retry command. Nothing here
 * carries paths, package bytes or Worker authority.
 */
export function nativeCapabilityDirectoryDependencies(): NativeCapabilityDirectoryDependencies {
  return {
    listen: (handler) => listen<unknown>(
      FORMAT_CAPABILITY_DIRECTORY_CHANGED_EVENT,
      (event) => handler(event.payload),
    ),
    read: () => invoke<unknown>("read_format_capability_directory"),
    retry: (request) => invoke<unknown>("retry_format_capability_entry", {
      request: request satisfies RetryFormatCapabilityEntryRequest,
    }),
  };
}

export function isNativeRealm(): boolean {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}
