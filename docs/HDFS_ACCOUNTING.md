# Native Host HDFS resource account

`prisena_core::hdfs_account` is the original in-process Host resource/spending
foundation. Its only aggregate constructor is `HdfsAggregate::global()`. The
module performs no network, credential/vault, registry, renderer, process or file
operation. No business caller is connected in this increment. It grants neither
source authorization nor a successful cleanup/native qualification.

## Owning API

The native registry may create one `RootAccount` for an original Root generation
and retain it through all derived discovery owners. `begin_host_operation` or
`begin_discovery_operation` creates one original `OperationAccount` with the
already started monotonic deadline. This foundation accepts at most 15 seconds;
it does not yet model a complete longer-lived reading Job. Current
Connection/Binding/Generation/Root identity and authorization remain caller
obligations; the ledger does not manufacture a current access lease.

Every allocation/control/task/queue/Reader/DN resource needs its own justified
quote before construction. `reserve_owned`, `reserve_task`, `reserve_queue`,
`reserve_reader` and `reserve_dn_attempt` return a non-cloneable, owning `Permit`.
`reserve_task` lasts through actual producer join; `reserve_reader` lasts through
actual process/group retirement. Those methods cannot themselves observe either
fact. Place the permit after dependent fields so it drops last, and retain or
leak the owning permit when actual release cannot be confirmed. An operation
alias/caller future disappearing cannot prove retirement. Reader startup's full
quote and actual singleton adapter are subsequent work; its wire budget is not
a payment. No per-process instantiation can claim a shared Host/Reader account.

The provider's `HostFunding` implementation preserves the strict original 16 MiB
Kerberos-owner sublimit, including separately paid issued outputs and GSS
contexts. `preparation_funding` has one exact 256 KiB Working allowance outside
that sublimit but inside original operation/aggregate ownership, solely for the
auth wrapper's preparation. This module does not select or invoke that wrapper.
The current provider's 10 MiB Working correction and source-specific bound are
[recorded separately](research/hdfs-kerberos-owner-budget-verification-20261029.md).
New callers still need their actual simultaneous quote/cohort proof.

`reserve_kdc_exchange` burns one original physical/exchange and stream share
before socket creation, returning `KdcAllowance`. `begin_nn` burns the disjoint
original NN share and returns actual `NnFunding`. It accepts the exact same share
once at the NN's pre-socket callback. Every real KDC/NN syscall/admission/logical
copy/status event commits synchronously to the original operation and singleton
accounts without refund, allocation or yield. Unused assignments remain burned;
permit Drop only retires live resource obligations. Shared physical admissions
cover KDC and NN here; a later real DN controller needs its own complete attempt
and spending integration, rather than inferring it from `reserve_dn_attempt`.

## Frozen ceilings and retirement

| Original constraint | Ceiling |
| --- | --- |
| Aggregate live requested ownership | 256 MiB; 4 NN channels; 8 DN resources; 32 queued operations; 64 tasks; 4 Readers |
| Operation live requested ownership | 128 MiB; 16 MiB Kerberos; 1 NN; 2 DN; 8 queues; 16 tasks; 1 Reader |
| Root/retained discovery | 32 MiB; 256 directories; 20000 entries; 1024 cursors |
| Shared physical KDC/NN admissions | 192 per original operation, not reset/refunded |
| KDC assigned work | 73 exchanges; 32 MiB combined actual stream; 16 MiB logical request/reply |
| NN assigned work | 64 calls; 32 MiB combined actual stream; 64 MiB logical bytes per connection share; at most 512 MiB original cumulative logical admission (64 calls × 8 MiB response ceiling) |

The 32 MiB KDC and NN stream portions are disjoint shares of the original 64 MiB.
Root/operation/control accounting and every permit's inline bookkeeping remain
real obligations. Different dimensions are separate caps; arithmetic or
accounting failure latches admission closed. Poison recovery preserves already
owned/spent values and cannot reopen admission. Deadline/close stops new
admission; it cannot terminate or join an existing producer.

Every strong paid account alias uses a private `AccountArc`; no `Arc`, `Weak` or
raw strong handle escapes. The last wrapper uses Rust 1.98.1 `Arc::into_inner` to
free its actual Arc backing before the moved account finalizer retires that
control payment. The finalizer destroys the actual mutex backend first. On
Darwin, the selected 64-byte/alignment-8 lazy mutex backend receives a 71-byte
conservative prepayment and is warmed before aliases can race initialization.
The process singleton retains that persistent 71-byte baseline; operation
retirement returns to it rather than claiming process-global zero. The selected
Linux futex implementation has no separate mutex allocation. These are exact
compiler/target/source layout facts, not a portability promise or RSS bound.

Snapshots label live/peak requested ownership, assigned allowances and cumulative
actual/admitted spending separately. No value is an allocator/RSS, kernel,
secret-erasure, original Job account-zero or process-reap receipt. Actual source
activity/final publication fences and supervised cleanup remain independent.

## Checks and pending application integration

The source is byte-identical to final v2 `ledger-fixed.rs`; its private wrappers,
constants and accounting implementation are unchanged. Public module visibility
keeps unused business-entry methods available without a broad dead-code lint
exception. Core adds only the actual NN and checked-provider Host dependencies;
Host/schema graph allowances name NN exactly, with no engine or wildcard waiver.
The auth wrapper remains unselected until an actual Host acquisition caller.

```sh
cargo +1.98.1 check -p prisena-core --lib --offline --locked
cargo +1.98.1 clippy -p prisena-core --lib --offline --locked -- -D warnings
bun run format-host:check
```

The [installation verification](research/hdfs-account-install-verification-20261029.md)
records production compile/lint/graph checks separately from all unexecuted
candidate functions and runtime/native gates. Actual registry/current authority,
owned vault acquisition/drain, bounded DNS, Root/discovery/idle publication,
Reader startup/resource quote, Host-controlled cross-role debits, DN/range/final
source fences and native Parquet/Preview/SQL integration remain unfinished.
