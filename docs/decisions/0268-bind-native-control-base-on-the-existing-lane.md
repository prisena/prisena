# Bind the native control base on the existing lane

**Status:** Accepted private syntax and caller-order contract, 2026-11-06, by
the coordinator under standing HDFS delegation. It implements ADR-0266's explicit
binding requirement. Genuine source-generation tokens, original-owner lookup,
source installers and qualification remain separate closed implementation gates;
this record creates no money, Source, Some profile or native acceptance.

Use a distinct 512-byte zero-rights `PRCBAS01` version 1 frame on the existing
authenticated descriptor lane and existing same-task pre-read path. Integers are
big-endian. Prepare=1, Ready=2, Rejected=3; no retirement acknowledgement exists.
The tuple is repeated exactly in replies; Ready never proves physical retirement.
No new RPC, FD, connection, lane or task and no PRCPRE01v2 padding reuse is allowed.

| Range, half open | Value |
| --- | --- |
| 0..4 | length 508 |
| 4..12 | PRCBAS01 |
| 12..14 | version 1 |
| 14..15 | kind |
| 15..16 | zero |
| 16..32 | selected BUILD_ID |
| 32..33 | full Worker epoch UTF-8 byte length, 1..128 |
| 33..161 | Worker epoch, zero padded |
| 161..169 | nonzero actual logical connection epoch |
| 169..201 | nonzero Control source-generation binding |
| 201..233 | nonzero Bulk source-generation binding |
| 233..265 | nonzero affine base nonce |
| 265..297 | independently compiled structural profile digest |
| 297..305 | Host structural predebit descriptor |
| 305..313 | Worker structural predebit descriptor |
| 313..321 | Worker Control subdivision |
| 321..329 | Worker Bulk subdivision |
| 329..337 | Worker shared/record/keeper subdivision |
| 337..338 | preparation owner kind: 1 OriginalOpenPreJob, 2 OriginalRetainedCurrent |
| 338..370 | that existing original owner's nonzero nonce |
| 370..378 | earlier monotonic preparation deadline |
| 378..380 | reason: zero for Prepare/Ready, defined nonzero refusal for Rejected |
| 380..512 | 132 mandatory zero bytes |

Reject unknown kind/version/reason, malformed epoch/length, nonzero padding,
wrong build, overflow, invalid rights/ancillary data, foreign/replayed/stale
identity, refreshed/expired deadline and mismatched repeated tuples before any
variable owner or native constructor. The three Worker subdivisions checked-sum
to the Worker descriptor; Host plus Worker matches the genuine existing Host
aggregate debit. Descriptors never issue credit or establish a source profile.

The temporary envelope/controller/wire backing belongs to one genuinely already
admitted preparation owner. Kind 1 uses the existing operation_pregrant nonce,
validated against the authoritative sealed metadata header and the SAME admitted
PredecodedPlan/original; its one already-owned dedicated bootstrap subdivision
may pay preparation. Kind 2 uses the exact existing current_nonce and SAME paid
PendingCurrents node. Neither path creates a sacrificial/current account, imports
again, borrows Q/WORK or uses expired/foreign debt. A frame cannot manufacture the
missing pre-Job registry; unavailable lookup refuses. Authenticated Submit or the
actual retained callback later consumes and reuses that SAME original once.

Actual generation proof uses source-private tokens for the existing inherited
Control/Bulk IO, exact validated Hello/WatchLane binding, actual epochs and peer
identity. A hash of that binding may label a token on the wire; the hash, nonce,
pointer or received epoch alone is never proof. Source installers must reject
cross-connection tokens even with equal numeric IDs. No identity minter opens
before this actual custody is connected and independently tested.

Exactly the fixed nine-byte HTTP/2 framing prefix is named structural transport
metadata. The actual source/task layout includes it; it never admits a payload,
header value or arbitrary stack allowance. Before base installation its existing
proven ordinary/bootstrap ownership and descriptor-before-native-copy fence
remain mandatory. Every payload and mixed frame/task value retains its real
CALL owner or a source-proven per-CALL Box/split under ADR-0266.

One attempted base install per actual connection/epoch is consumed before IO.
Unknown partial installation keeps its original custodian and identity; no retry
nonce or replacement launders debt. Worker base bytes compete in the existing
64 MiB ledger without active-four or outstanding-64 CALL admission. Host and
Worker physical retirement stay independent; only the existing genuine Worker
reap may replace Worker-owned destruction. Codec, original-owner and generation
negative tests, pressure/repeated-call tests, actual free ordering, source/caller
mutants and paired native qualification remain required before positive selection.
