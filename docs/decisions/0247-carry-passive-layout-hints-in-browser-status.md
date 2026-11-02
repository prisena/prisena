# ADR-0247: Carry passive layout hints in Storage Browser status (CR-5)

- **Date:** 2026-11-02
- **Status:** Accepted for the contract by the coordinator under the owner's
  standing completion request and [execution plan §5.2](../research/storage-browser-execution-plan-20261029.md#52-共享文件规则).
  The coordinator assigned the single CR channel to WP14-1. This is not
  implementation or acceptance of the later hint producer or presentation.
- **Supplements:** [ADR-0235](0235-freeze-storage-browser-observation-contract.md)
  and [ADR-0238](0238-revise-storage-browser-contract-v2.md), implementing the
  wire shape selected by [ADR-0244](0244-hint-remote-table-layouts-and-defer-catalogs.md)
  decision 5. Earlier decision bodies remain unchanged.

ADR-0244 already selects positive, passive hints from a directory's own
observed rows, separate from Entry Recognition and Open. Putting that fact on
a file row or in recognition candidates would give it the wrong lifetime and
invite an Open action. CR-5 therefore adds it to the existing view status.

## Decision

1. `BrowserViewStatus` gains optional `layoutHint: BrowserLayoutHint`, with
   `formats: BrowserFormatCandidate[]`. The list contains 1 through
   `MAX_BROWSER_CANDIDATES` (64) entries. Format ids are nonempty, at most
   128 UTF-8 bytes, unique and strictly increasing by UTF-8 bytes. Native
   constructs the bounded list without silently sorting, deduplicating or
   truncating invalid inputs. Each callability is supplied by native; a hint
   never authorizes a source, changes recognition, or becomes an Open input.
2. Absence means no positive hint is published, not that a directory is not
   a table. An empty list is invalid. The optional field is omitted when
   absent, preserving the existing v2 event encoding from all current
   producers. CR-5 sets every current producer to `None` and adds no listing,
   matching, request, credential acquisition or UI behavior.
3. The field follows the existing Snapshot/Status transaction. Complete and
   Begin snapshots, Patch status and standalone Status carry the fact for
   their named view. A segmented snapshot does not expose its new hint before
   End commits that snapshot; a standalone Status cannot relabel a different
   committed view. No new event or sequence protocol is introduced.
4. Rust schema generation owns the type, optionality, item count and string
   character bound. Native construction and the receiving WebView also check
   UTF-8 byte length, strict order and uniqueness, which the generated schema
   cannot express. Neither consumer normalizes format ids or upgrades native
   callability. Generated schema, TypeScript types, validators and constants
   move together.
5. WP14-2 separately implements original-reservation-funded evidence,
   eligibility, matching and withdrawal under ADR-0244; WP14-3 separately
   presents it without Open. WP14-4 supplies protocol, request-count and
   native evidence. Local/HDFS/legacy behavior, dependencies, permissions,
   source profiles, remote table Open and Catalog scope remain unchanged.

## Verification

Contract tests cover absent encoding and positive round trips, list bounds,
duplicate ids including differing callability, canonical ordering across the
UTF-8/UTF-16 boundary, and UTF-8 byte bounds. Receiver tests cover every status
carrier. Existing producer tests and generated-output checks establish the
behavior-preserving `None` migration; they do not qualify positive runtime
hints or native presentation.
