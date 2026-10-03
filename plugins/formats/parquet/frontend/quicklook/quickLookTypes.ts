/**
 * The Quick Look Account contract as the Parquet plugin's `parquet.quick-look`
 * projection returns it (ADR-0087): one bounded zero-I/O picture of a
 * Session's already-retained structure. Private to the plugin's Quick Look
 * block and the picture components that draw it; the Workbench never reads
 * it.
 */

// One bounded zero-I/O projection of a Session's already-retained structure as
// two axes and their crossed cells, for one subject. The card that draws it
// knows no format: every word it prints and every address it opens comes from
// the account, which is why the axis words below are keys the catalog renders
// rather than sentences the projection wrote.

// The account's types are generated from the plugin's own `wire/src/quick_look.rs`
// (`src/generated/wire/types.ts`); the docs there state the contract (the
// subject and its row filter, the two states of detail, the null-preserving
// loads, the file's layout, coverage). Only the card's own states live here.
import type { QuickLookCoverage, QuickLookAccount, QuickLookRequest } from "../../../../../src/generated/wire/types";

export type {
  QuickLookAccount,
  QuickLookAxisKind,
  QuickLookCell,
  QuickLookCoverage,
  QuickLookDetail,
  QuickLookFlag,
  QuickLookHead,
  QuickLookIdentity,
  QuickLookLeafKind,
  QuickLookLoad,
  QuickLookRecordWord,
  QuickLookFileLayout,
  QuickLookRegion,
  QuickLookRegionKind,
  QuickLookRegionTotal,
  QuickLookRequest,
  QuickLookRowFilter,
  QuickLookRowGroupRange,
  QuickLookScale,
  QuickLookSubject,
} from "../../../../../src/generated/wire/types";

/**
 * What the card states about a picture: the account's own coverage, or that
 * no account could be read (`unavailable`, which only the card knows).
 */
export type QuickLookCardCoverage =
  | QuickLookCoverage
  | { readonly kind: "unavailable"; readonly reason: string };

export interface QuickLookState {
  requestId: string;
  request: QuickLookRequest;
  data: QuickLookAccount | null;
  loading: boolean;
  error: string | null;
}
