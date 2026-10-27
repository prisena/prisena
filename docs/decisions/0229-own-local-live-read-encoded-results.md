# ADR-0229: Own local LiveRead encoded results outside source accounts

> Numbering note, 2026-10-27: this Proposed record is now ADR-0229 because main allocated ADR-0224 to its accepted HDFS policy. The historical proposal body below is preserved. Current implementation and verification are recorded in [the table plan](../TABLE_FORMAT_PLUGIN_PLAN.md).

- **Date:** 2026-10-26
- **Status:** Proposed; source implementation and new tests are uncompiled/unrun.
- **Scope:** Rust-only result ownership for actual compiled local LiveRead callbacks. No production profile, format capability, numeric policy or source permission is enabled.
- **Related:** ADR-0155, ADR-0163, ADR-0204 and ADR-0206 remain intact.

## Context

A table Preview uses original planning/execution P/W and must stop/drain its sources, drop Arrow/model/schema aliases, join the actual engine runtime and seal its real local account at zero before terminal capacity. Its encoded result can remain retained/fetched after that. An encoded payload holding P/W blocks the required seal; dropping P/W while naked bytes still rely on it instead refunds a live value. Open already has a distinct source-free result receiver, but lending that issuer to another operation would misstate phase authority.

## Decision

Issue a distinct `LiveReadResultReceiver` only inside the actual runtime callback of a declared LiveRead with its existing compiled local resource core. Its immutable result bounds come from that actual dispatched Job. Open, Query, Generation and legacy unselected LiveRead keep their existing behavior and never receive this issuer. The existing actual private timing allocation and unique payload-ledger operation identify the callback; copies of IDs, settings or equal bounds cannot substitute.

Use the existing aggregate payload memory ledger and unchanged64MiB/64-operation defaults, with a distinct nominal kind and non-cloneable `LiveReadResultPermit`. Reserve before constructing durable encoding. `encoded_bytes_quote(capacity)` prices the actual fixed output Vec request plus the actual private shared-owner and possible mint-refusal Box Layouts; encoder/model/Arrow/source scratch retains its independent original/framework bill. It is not a maximum-result length used as an allocation price. The final payload byte length/capacity must obey the Job's frozen payload bound; row/cell/batch limits remain the existing typed Rows producer/validation responsibility.

A prior permit creates one opaque fixed-capacity `io::Write` sink. It never grows or exports its Vec. A failed write is sticky; capacity/cancel/close cannot be turned into a successful partial result. Mint consumes the sink only for the same current execution, moves the same bytes/permit into the private payload owner, and retains no Task, source, context, cancellation token, timing, old Open control or original P/W. Refused writer creation retains the same permit; refused mint retains the opaque writer/bytes/permit. Neither exposes naked bytes or replacement credit.

Before callback close, an actual compiled-local LiveRead must return direct `Storage::LiveRead` minted by its own issuer. The runtime rejects Vec and every type-erased Shared carrier on that return path, including Arc<AdapterPayload> and custom AsRef wrappers of another Job's payload; arbitrary AsRef contents cannot be recursively authenticated. Without a local receiver, existing Open/Query/Generation/legacy carriers keep their contract; this does not claim recursive detection inside arbitrary legacy wrappers. A direct nominal LiveRead carrier still refuses a wrong phase. Callback return/unwind closes new reservations. Cancel/shutdown stop growth; existing output permits remain paid through final payload/framing alias Drop. Payloads are source-free values, so original source stop/drain/final Required, value Drop, SDK engine cleanup/join and local zero/seal remain separate mandatory obligations. They are not waived by mint or EOF.

Write the existing Rows binary frame and canonical Arrow IPC stream directly to this sink with the existing retention/trimming algorithm. Old Vec-returning APIs, Open receiver, Query Results/evidence/settlement, wire schema, scheduler/cohort and result-retention bounds remain unchanged. No file, descriptor, Seatbelt, Tauri, remote, credential or source authority is added.

## Original encoding work remains separate

The fixed sink buys durable result storage only. Invoking the shared Rows utility from a native Preview does not reclassify new RowRetainer/truncated Arrow arrays, header models, IPC measurement/trimming or encoder scratch as opaque engine bookkeeping. The producer must prepay those actual source-owned requests under the actual original P/W and retain input aliases through their real last use. UTF-8 character bounds alone do not bound byte buffers.

A separately reviewed companion may expose a narrow encoding working scope derived from the same original planning owner and exact actual admission Task/pool/account, using the existing SDK working reservation machinery and frozen finite capacity. It must create no new account, runtime, thread or source authority, reject wrong Task/foreign/finalized ownership, and retain the original real reservation through every escaped working alias. That companion and a closed flat-schema encoding quote are prerequisites for production consumers; neither is implemented or qualified by this receiver/sink increment.

## Alternatives and verification

Do not keep source P/W in a result that survives local retirement, transfer an Open issuer, build another memory account, mint from a supplied Job ID, or copy an unbounded dataset into the WebView. A late naked Vec adoption cannot establish its original funding; the prior fixed sink avoids that ambiguity and an additional complete frame copy.

Require actual submitted local Jobs proving current identity/frozen bounds, q-minus-one refusal before durable construction, wrong phase/foreign Job and foreign nominal payload rejection, cancellation/closed/sticky writer refusal, original failure preservation, zero source-account registrations/bytes before terminal, and encoded last-alias payment after terminal. Test direct Rows/IPC sink equivalence, original source failure and bounded write failure. Re-run affected runtime/SDK/Query tests/strict, closed Worker and affected native Preview before any production opt-in. All new tests in this candidate remain uncompiled/unrun; source integration is not acceptance. The Proposed record was renumbered to0224 after main15c40d08 published the canonical0220–0222 records and reserved0223 for Paimon; the decision and source scope are unchanged.

## Preserved independent SP1 repair

The first frozen b9bb source candidate validated only an outer nominal variant, so a Shared wrapper could bypass issuer checking. Independent reviewSP1 is preserved with that original packet. v2 requires the direct current nominal variant whenever the actual local receiver exists, and tests real Job1 payloads returned by Job2 directly, through Arc<AdapterPayload>, and through a custom AsRef wrapper. Rejection retains an independently held original permit until its actual last alias; it does not refund live bytes. Existing compiled-local success fixtures explicitly mint their known fixture replies; test-only copies are labelled and do not normalize arbitrary production returns, qualify native encoding prices, or replace the direct Preview sink. Bounds/cancel/closed/first-cause/local-account assertions remain.


## Fixed-main shared-parent source extraction

The draft parent at fixed main ca2114 extracts only canonical value ownership and
neutral Runtime carrier/receiver/legacy compatibility first. Its new source/tests
remain UNCOMPILED_UNRUN here. Main's Query catalog/layout contract is retained;
production local profiles stay None and table Rows/provider/source authority are
excluded.64MiB/64 are unchanged within the earlier source Root but newly added
Rust operational ceilings relative to this main baseline. Encoder scratch still
needs the separately source-priced companion; no cap becomes memory credit and
no prior source/native evidence is relabelled as this parent run. The original
Proposed record and independent SP1 history above are preserved.


## Separate source-funded encoding companion in the draft parent

A separately layered S2 source candidate now supplies QueryEncodingScope and the
closed flat Rows source-request invoice/direct sink. It reuses original P and
actual Task/W machinery, with no new source driver, account or format opt-in.
This code and its new Rust tests are UNCOMPILED_UNRUN on the fixed-main718 graph;
the original Proposed decision/SP1 history and S0/S1 scope above remain intact.
A source invoice or generic writer signature grants no native encoding or reader
authority. Actual qualification and consumer-specific P/W/source/lastalias gates
remain mandatory; no prior Root result is relabelled.
