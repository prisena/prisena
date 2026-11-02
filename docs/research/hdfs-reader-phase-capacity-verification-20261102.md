# Reader NN phase capacity: composition regression and repair

This implementation repair starts from `34975d60287acc9dfb9b51970061203a1a1f7a85`.
That checkpoint's NN-only receive profile remains unchanged and reproducible.
It exposed a Reader composition failure when HD-13 exercised the actual selected
NN quote. Host browsing was a separate passing path; its 5,000-entry result did
not qualify Reader funding.

## Failing production funding seam

The selected NN all-site Kerberos quote is 11,550,720 bytes. The old Reader
LayoutProfile added its actual 80-byte NnFunding owner, yielding a final hold of
11,550,800. Partition construction added that entire future hold to `live`.
Actual payload NN ownership then added its connection/context/raw/decoded
payments to the same counter. The real 7 MiB + 16 KiB receive peak cannot coexist
with an 11 MiB final peak under the original 16 MiB ceiling, even though these
phases are serial.

The no-network regression uses the real selected LayoutProfile, private
Partition, NnFunding and `nn::Funding` claims. It holds representative original
persistent payments of 1 MiB source/configuration and 256 KiB imported services,
then follows the current NN Connection, 2 MiB Context, 2 MiB CryptoControl and
3 MiB DecodedRecord sequence. These are ledger-composition tests; they do not
claim real imported service IO or a Reader process/Host escrow receipt.

Before correction, the decoded admission failed as `Funding` with 16,023,712
Kerberos bytes already charged out of 16,777,216. A second red test showed that
`begin_final` succeeded while an NN context child payment remained alive after
its controller had dropped. Both execute in under 0.01 seconds.

```sh
cargo test -p prisena-format-worker-runtime --lib --locked   hd12_selected_nn_payload_and_final_share_original_capacity_serially -- --nocapture
cargo test -p prisena-format-worker-runtime --lib --locked   hd12_final_transition_waits_for_detached_nn_temporary_payment -- --nocapture
```

## Repaired invariant

The imported original predebit remains the only balance. Before final control,
every reservation satisfies both:

- actual live ownership is within the grant;
- actual live minus NN temporary ownership, plus the complete source-qualified
  final floor, is within the same grant.

Only private NnFunding controller/Connection/Context/CryptoControl/DecodedRecord
payments carry the temporary classification. Every payment includes its actual
bookkeeping Layout in the matching debt. Source, service, capsule, output,
observation, IPC, ordinary NN Control and LogicalResponse retain persistent
classification. NN phase checks and actual admission are atomic under one lock,
including persistent NN claims. Refused per-claim admission commits no live/debt or spending change.

A final transition requires payload closure, zero NN temporary debt/count and
zero transport channels. It rechecks persistent live plus the complete final
floor before consuming that future hold. It does not add the floor to actual
live; real final allocations debit the same original account. No counter,
budget or profile is fabricated or reduced. A retained controller or child
blocks final work, and final-phase leaked temporary ownership blocks successful
ReaderDone/Done reporting. Checked Drop subtraction commits actual/debt/count
retirement together; inconsistencies keep all debt and latch a fault. Burned
matching/legacy transport assignments never refund on owner drop.

The new actual Payment/Inner/NnFunding layouts are measured through the existing
LayoutProfile and bound by the existing source-based contract BUILD_ID. This is
ADR-0249 implementation repair; its accepted body, SDK, wire/proto, selected NN
source quote, original total budgets and Host graph are unchanged.

## Observed checks and remaining boundary

The original composition loop now succeeds for initial NN, actual owner Drop,
and final NN sequentially. Before each 3 MiB decoded admission, actual Kerberos
is 4,472,920 bytes; after it, 7,618,648, below the original 16 MiB ceiling. The
complete protected final quote is 11,550,808, reflecting the newly measured
88-byte controller. Final transition succeeds only after real scoped payments
are dropped. Source and service payments remain charged across both phases.

Targeted Reader cases cover persistent growth refusal, nonborrowable Control and
LogicalResponse, actual-cap refusal, failed-reservation stability, late payload
claims, controller/child escape, final completion gating, cancellation and
sticky counter faults, exact Drop ordering, no partial debt release on a bad
retirement count, and original control lifetime after its public handles drop.
The first targeted run passed 27 cases. The final complete runtime suite passed
241 tests (five unrelated ignored cases), and the contract suite passed 69.
The added exact-cap test keeps maximum permitted persistent service payments
alive and simultaneously pays the complete conservative final NN quote, reaching
exactly the original 16 MiB; one additional byte is refused. Strict all-target
checks passed for runtime, contract, Core and Tauri, together with formatting,
source-inventory/exact-patch verification and the Host graph on both macOS targets.
These checks use synthetic/memory-only peers and no business fixture requests.
An independent read-only reviewer found no P1/P2 issue in the actual invariant,
implementation, tests or transition/report gates.

These results do not establish confined/native Reader operation, real Host
predebit/export, final Host receipt, account-zero across processes or release
acceptance. HD-13 and later source-matched native checks retain those gates.
The coordinator's existing Host browsing fixture window was not accessed.

## Changed source binding

The selected contract build script already includes these files. New matching
Host/Reader artifacts must recompute BUILD_ID and LayoutProfile; old artifacts
must not be paired with this runtime. The unchanged NN/provider source and its
exact patches remain separately verified. The repair source hashes are:

| File | SHA-256 |
| --- | --- |
| `crates/prisena-format-worker-runtime/src/hdfs_reader_serve.rs` | `622c7cb92ecc59c9706de0d93c01b44ae7ddb1c0e6e5ebbdb455a0163461c53c` |
| `crates/prisena-format-worker-runtime/src/hdfs_reader_serve/funding.rs` | `9859b14583a7dfb490c022c078ded6adb30de0e391201f70ed9b1ddef2283aca` |
| `crates/prisena-format-worker-runtime/src/hdfs_reader_serve/tests.rs` | `9197eb71583eff4b98e73babd650342d41ecec5ab4d9db9bda601e14e5efd75d` |
