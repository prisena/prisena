# ADR-0041: Add bounded Parquet Page Detail evidence

> [!WARNING]
> **Partly superseded by [ADR-0178](0178-browse-a-pages-complete-bytes-in-fixed-windows.md) on 2026-10-12:** a physical Page's bytes are browsed whole in fixed 16 KiB windows of a byte view, as stored and, for a compressed Page, decompressed: previewed on the Page's page and browsed in its Bytes page. Each view's first window replaces the 64-byte on-disk payload prefix, and a window of the Page's own grid, named beside the Worker's request, replaces the opaque cursor its revisit condition preferred. The Page header's fields are stated where its decoder read them; a decoded value still has no byte span. The WebView still never names a file offset or byte range; the 8 MiB decode limit and the 64-byte section prefixes stay. The body below is preserved verbatim.

- **Status:** Accepted and implemented in the working tree; automated and
  Browser Mock verification passed on 2026-08-11; native WKWebView acceptance
  remains pending; its presentation placement is superseded by ADR-0042
- **Date:** 2026-08-11
- **Decision owners:** Repository owner and prototype maintainers
- **Extends:** ADR-0015's physical Page inventory and trustworthy Page-row
  Preview boundary
- **Preserves:** Revision-bound Sessions; structural-ordinal addressing;
  Parquet-native evidence; File-owned Preview; bounded WebView responses; the
  separation between inspection, Preview, Query, and Execution Run lifecycles
- **Amended by:** ADR-0050, which captures Page inventory at Open and keeps only
  Page Detail as a live Page-local read; ADR-0052, which replaces the historical
  per-Column-Chunk Page scan bound with aggregate policy admission

## Context

ADR-0015 made physical Pages visible and added a bounded logical-row Preview
when native evidence can map one structural scope to rows. That answers what a
Page represents after decoding, but it does not explain how the Page payload is
stored: which repetition-, definition-, and value streams exist, which
encodings they use, how codec compression changes the payload size, or which
bytes belong to each stream after decompression.

Those questions are Page structure inspection, not another data Preview. A
decoded Preview row is an Arrow-level projection; an encoded value stream is a
Parquet physical representation. Combining them in one table would obscure
their different provenance and would invite false one-to-one claims for
dictionary, run-length, bit-packed, delta, nested, and repeated encodings.

The existing Page inventory is cheap and paged. Adding payload samples and
decode work to every inventory item would make ordinary Outline and Page-list
navigation perform expensive, unnecessary reads. Conversely, accepting a file
offset or byte range from the WebView would bypass the Session and structural
containment model.

## Decision

### Add one lazy Page Detail operation

Add one Session operation, `get_parquet_page_detail`, backed by the focused
`prisena-parquet` module. Its only address is the current Session, an optional
walk-minted File Reference, and Row Group, Column Chunk, and physical Page
ordinals. The WebView cannot submit a path, file offset, header, byte range, or
codec option.

The operation returns one fixed, bounded `ParquetPageDetail` snapshot:

- Page and Column identity, physical type, and maximum repetition and
  definition levels;
- typed header evidence, including declared encodings and counts when the Page
  kind supplies them;
- codec, stored and uncompressed sizes, compression ratio, and a bounded exact
  hexadecimal prefix of the on-disk payload;
- a bounded layout of the codec-decompressed Page payload into repetition
  levels, definition levels, encoded values, or dictionary values, with
  Page-relative offsets and bounded hexadecimal prefixes; and
- at most 100 Page-local decoded level/value positions, or an explicit typed
  unavailable result when the Page kind, encoding, dictionary dependency,
  encryption state, or decode budget cannot support them.

Offsets returned in evidence are descriptive only. No returned offset may be
fed back into another command as authority.

### Keep Preview and Page Detail separate

**Page Preview** remains the File Tab's one replaceable bounded decoded-row
window in the Preview Tool View. For a Column Chunk it may identify a row's
physical Page and expose both Column-Chunk-relative and Page-relative row
offsets only when native Page-range evidence proves that mapping. For a Page it
shows only the Page-relative row offset because the Page identity is already
the scope. Missing or overlapping Page ranges produce explicit unknown cells;
the frontend never guesses.

**Page Detail** is a lazy local subview of the current physical Page route. It
does not create a File Tab, Route, Outline node, Tool View, Preview, Query,
Execution Run, Plan, or history entry. Navigating to another physical Page
replaces the retained Page Detail state, and request identity plus structural
subject identity rejects stale completions.

### Bound implementation cost and evidence

The private implementation may scan the addressed Column Chunk, read the
selected payload, use the locked parquet-rs decoder, and split Data Page V1 or
V2 payloads according to their format rules. That version-sensitive work stays
inside `prisena-parquet`; no public decoder trait or generic storage-node
interface is introduced because there is no second real implementation.

The first implementation retains at most 64 bytes for each hexadecimal sample,
100 decoded positions, and 512 characters for one decoded physical-value
display. It attempts detailed decoding only when both stored and uncompressed
Page payloads are no more than 8 MiB and the Page declares no more than 100,000
positions. It preserves the existing 64 KiB Page-header and 100,000-Page scan
limits, checks the bound Revision before and after I/O, performs blocking work
off the async runtime, and retains no decompressed payload buffer after the
response.

The response calls CRC evidence *declared* unless a later implementation
actually verifies it. It calls values *decoded physical values*, not original
application values. It does not claim that each decoded value owns a separate
encoded byte range, or that one level/value position is one logical row.
Presentation follows that same boundary: level columns are omitted when their
maximum level is zero, retained level columns are styled as structural
metadata, and decoded physical values are styled as derived evidence. The UI
may name the shared encoded value stream that produced a decoded position, but
must not display or imply a per-position original byte value.

Stored-payload colors may map bytes to codec-decoded sections only when no
codec compression was applied. For a compressed payload, the stored prefix is
one compressed stream and the UI must direct section-level interpretation to
the separately retained codec-decoded layout; it must not project decompressed
section boundaries back onto compressed byte offsets.

### Keep Page kinds honest

Data Page V1 and V2 may expose level/value layout and bounded decoded entries.
Dictionary Pages may expose their dictionary payload layout but have no
logical-row Preview. Index and unknown Pages retain header and stored-payload
evidence while detailed decoding is explicitly unavailable. Unsupported or
oversized detail is not a command failure when the already-validated header and
storage evidence remain usable; malformed addressing, changed Revision, an
external Column Chunk, or an invalid payload range remains an error.

## Consequences

The Page route can now answer both “which decoded rows can this Page represent?”
and “how is this physical Page payload laid out?” without conflating Preview
with storage encoding evidence. Ordinary Page inventory remains cheap; detail
work originally happened only after an explicit local subview activation.
ADR-0042 later removed that subview and requests the same bounded snapshot only
when a physical Page Route is addressed.

The Tauri façade gains one explicit command, increasing its current registered
count from seventeen to eighteen. `prisena-core` remains a thin Session/File
Reference resolver and blocking-worker adapter, while `src/api.ts` remains the
strict normalizer for unknown native payloads. Paimon nested Parquet drill-in
uses the same operation through its existing walk-minted File Reference.

The Browser Mock may provide illustrative bounded Page Detail for visual
development, but it must retain `browserMock` provenance and is not evidence
that native payload bytes were read. Native fixture tests and a real Tauri
smoke remain the evidence for the native operation.

## Revisit conditions

Revisit this fixed snapshot only when measured use requires independently
paging more than 100 decoded positions, exporting a complete binary Page,
loading sections independently to avoid proven over-fetch, or supporting a
second real physical-storage format. At that point prefer an opaque bounded
detail cursor or a proven multi-format interface; do not expose caller-chosen
file offsets or byte ranges.

Revisit the private decoder on a parquet-rs upgrade, especially version 59,
which plans to remove the deprecated Page-header representation used by the
current scanner. That migration must preserve this structural-ordinal
interface and rerun malformed, oversized, dictionary, V1, V2, nested, and
Revision-change coverage.

## Rejected alternatives

- **Attach Page Detail to every Page inventory item.** Rejected because it
  makes bounded navigation perform payload I/O and multiplies response size.
- **Reuse Preview for encoded streams.** Rejected because Arrow logical rows
  and Parquet physical encoding evidence have different provenance and
  lifecycle.
- **Accept a path, file offset, or byte range from the WebView.** Rejected
  because it bypasses Session identity, File Reference containment, and
  structural validation.
- **Expose caller-selected detail sections in the first interface.** Rejected
  because the product currently has one detail consumer; a fixed snapshot is a
  smaller and deeper interface until measured over-fetch justifies selection.
- **Create a generic Page-decoder port.** Rejected because parquet-rs is the
  only real implementation and a speculative port would expose implementation
  complexity without substitutability.

## References

- [ADR-0015: Add Parquet Page inspection and inline current-data preview](0015-add-parquet-page-inspection-and-inline-data-preview.md)
- [ADR-0026: Place the second-format seam at the Session](0026-place-the-second-format-seam-at-the-session.md)
- [ADR-0039: Split the Rust kernel by concern](0039-split-the-rust-kernel-by-concern.md)
- [ADR-0040: Split Preview and Run Result into contextual Tool Views](0040-split-preview-and-run-result-tool-views.md)
- [ADR-0042: Project Page Detail through Overview and Preview](0042-project-page-detail-through-overview-and-preview.md)
- [Local Acceptance](../LOCAL_ACCEPTANCE.md)
