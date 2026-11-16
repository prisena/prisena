/**
 * The shapes the native layer exchanges with this frontend.
 *
 * Every reply and mutation type is defined in Rust and generated into
 * `src/generated/wire/types.ts`; this module re-exports them under the names
 * the Workbench uses. The request types
 * below are the frontend's own arguments of commands whose parameters are
 * scalar Tauri arguments rather than one Rust request type.
 */
import type {
  PickWorkspaceRootResponse,
  WorkspaceRootSummary,
} from "../generated/wire/types";
import type { DocumentOverview } from "../types";

export interface Page<T> {
  status: "available";
  offset: number;
  limit: number;
  total: number;
  items: T[];
}

export interface PickResult {
  canceled: boolean;
  file: DocumentOverview | null;
}

/** A Root picker's outcome, as this Window acts on it. */
export type WorkspaceRootPickResult =
  | { kind: "canceled" }
  | { kind: "boundCaller"; root: WorkspaceRootSummary }
  | { kind: "focusedExisting"; windowId: string }
  | { kind: "openedWindow"; windowId: string };

/** The native reply the Root pickers decode into a `WorkspaceRootPickResult`. */
export type { PickWorkspaceRootResponse };
