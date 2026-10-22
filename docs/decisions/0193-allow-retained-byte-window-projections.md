# ADR-0193: Allow retained byte-window projections

- **Status:** Accepted on 2026-10-22 for P3b-3b of the approved local table
  migration. Implementation and native verification remain tracked in
  [the migration ledger](../TABLE_FORMAT_PLUGIN_PLAN.md).
- **Date:** 2026-10-22
- **Refines:** [ADR-0178](0178-browse-a-pages-complete-bytes-in-fixed-windows.md)
  where a byte view's Function is necessarily a live read. Its fixed grid,
  shape, byte/provenance rules, cache and bounded request remain unchanged.

A checkpoint Open already captures and validates complete bounded metadata
members before publishing a Session. Later browsing those original bytes is
a projection of retained evidence. Reopening a source or dispatching a live
Job would introduce an authority/lifetime requirement that this evidence
does not have. Calling a zero-source-I/O projection a live read would also
misstate its class and unnecessarily hold it behind the Session's Query.

A byte view's `read` may name either its producer's `retainedProjection` or
`liveRead` Function, as admitted by the current Worker directory. The
frontend has no format switch and cannot choose or promote the class.
Other classes and foreign producers remain invalid. A retained read uses
the existing synchronous framed projection transport; a live read keeps the
existing terminal Job, one result claim and acknowledgement. Both wrap the
Worker-minted private request in the same `DocumentBytesRequestV1` with a
window ordinal, and decode the same generated `DocumentBytesWindowV1`.
There is no new wire shape or arbitrary path/offset/range authority.

The producer refuses an out-of-grid window; the frontend independently
validates schema, requested window, exact view length and hexadecimal byte
count. The fixed 16 KiB grid and at most 32 cached windows (512 KiB) remain.
An embedded first window is still actual captured evidence, not a placeholder.
A projection's offset is within that captured member; it does not imply a
record-to-byte position or a physical layout that no decoder observed.

Only live reads wait for the Session's Query lane. Retained windows may
continue while a Query runs, exactly as retained pages do. Both transports
still require the owning File Tab, live Session and producing Worker epoch;
closing or losing those stops new projections and fences pending replies.
A retained member does not get reread or revalidated against a later source
revision. Existing Parquet/ORC/Avro live byte Functions retain their present
source checks and failure behavior.

The first caller is the development Delta plugin's retained checkpoint
metadata views, including captured Parquet sidecars and original JSON logs.
Declared schema/statistics string contents may expose their decoded UTF-8
bytes with derived provenance and no purported file offset. It adds no Preview/Query,
remote authority, default-product inclusion or new source permission.
All captured-member/source and semantic retention limits still apply.
Tests must distinguish both transports, preserve coherence failures and
epoch fences, and exercise a real native checkpoint member Bytes page before
the caller is accepted. A unit transport test does not establish that native
acceptance.
