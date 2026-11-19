# ADR-0249: Bind Reader service-only source and predebited private supply

> **Superseded, 2026-11-19:** [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md) replaces the Reader role this record serves, and [ADR-0299](0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md) replaces its predebited accounting with operation envelopes and process limits. Kept as history. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The body below is unchanged.

- **Date:** 2026-11-02
- **Status:** Accepted by the coordinator under the owner's 2026-10-31 standing delegation and 2026-11-02 instruction “还差什么，都统一做完吧”. This selects the cross-module HD-12 implementation boundary; it is not native acceptance or completed HD-13 Host orchestration.
- **Refines:** [ADR-0228](0228-isolate-hdfs-credentials-in-a-job-reader-role.md), [ADR-0245](0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md) D-H2. Existing bodies remain unchanged. [HDFS Reader](../HDFS_READER.md) owns current implementation and remaining gates.

The existing service-only capsule cannot independently convey a complete original
source or the Host's actual predebit. A Bootstrap Budget is a bounded request,
not a payment. Reusing the Host configuration with an empty KDC list would also
invalidate an existing Host invariant. Add a distinct private supply protocol and
a separate Reader service configuration, preserving the exact original Job and
retained content baseline.

1. After actual confinement and exact Hello, the validated inherited Host control
   lane accepts an explicit Start with its original bootstrap digest and a fresh
   supply nonce. Before reading a Grant or any source/secret body, Reader returns
   a fixed 568-byte LayoutProfile on that control lane. It measures the actual
   payment, NN controller, located-result and partition Layouts of the selected
   source/pin; production has no caller Layout input. Host recomputes the checked
   NN/source-storage reservation and fits it inside the original already-debited
   budget. The 724-byte Grant echoes the profile digest and Reader independently
   compares its own measurement. No mismatch may read a source/secret body.
   The private lane then carries that grant, a bounded complete
   non-secret source and the existing service-credential capsule. All three
   jointly fit 16 MiB. The fixed grant binds the complete original Job, Connection
   Revision/Binding, source, Generation, Reader and Format Worker epochs,
   readiness and funding partition, and carries the Host's predebited amount and
   disjoint NN, DN and final-control spending shares. It preserves absolute
   deadlines. Every post-Start receive watches the independent Host control lane,
   so a partial source/secret frame cannot hide cancellation or Host EOF. Start,
   Profile and Grant fixed frames remain paid by the original Host startup-control
   share; Bootstrap Budget is not that payment and no profile can add a balance.
2. Only the confined runtime's private inherited-FD continuation can construct
   the opaque Reader partition. Public contract decoding remains descriptive.
   HD-13 must implement the actual original Host predebit, sender, process/FD
   payment, watchdog and actual reap/alias-release handling. Until that caller is
   connected and checked, application Reader supply remains unavailable.
3. The source contains the complete original closed-file content witness and
   exact service identities and independently expected service name types (1–3),
   advertised DN associations, frozen numeric connect
   tuples and contained path. A canonical complete-content fingerprint binds
   startup correlation; it never replaces complete equality. The Reader obtains
   `getLocatedFileInfo(true)` and compares the full source before any DN read.
   Later observations validate content and are discarded; they never refresh the
   Job's captured token/location vector.
4. `HdfsConnectionConfigV1` continues to require 1–8 KDC endpoints and 1–64 DN
   mappings. `HdfsReaderConfig` has no KDC field, accepts only numeric NN/DN
   connect tuples and can contain zero DN mappings for an empty source. Both
   provide a sealed service-only view to NN/DN/file-observation code. The Reader
   type cannot become a Host acquisition configuration. Neither type grants
   source/network authority, and neither performs resolution or acquisition.
5. The process main thread owns one current-thread runtime and drives the
   bounded synchronous observation passes directly. It owns the complete root
   producer until return; no unrelated Tokio worker, detached task or unjoined
   blocking producer is introduced. The implementation may run one DN attempt
   at a time under the existing maximum of two; no parallel prefetch is promised.
   Each segment has at most three total attempts and one 15-second window,
   additionally clamped by original range and operation deadlines. Terminal
   security/source/expiry/cancellation failures never retry or replace authority.
6. Payload closes before final control. Its disjoint calls, attempts, stream
   allowance and source-qualified live headroom are reserved before payload
   dispatch. Final NN equality, actual synchronous transport/context release and
   native-owner retirement precede ReaderDone. ReaderDone is still provisional:
   only the separate Host endpoint may issue its final receipt after real reap.
   A separate fixed 704-byte correlated Host report can describe failures even
   before a range request exists; it contains 25 separately named assignment/work
   counters and no secret or unified physical-attempt value. The range terminal
   and Host report are both paid; payload preserves 1,640 IPC bytes for Finish
   input plus those two outputs. Failed/canceled producers exit unsuccessfully.
   Every failure retains unresolved obligations and closes its actual lanes.
   Reports are not cleanup, account-zero, original Host refund or reap receipts.
7. The Reader's original complete-backing `Funding`/`Storage` contract is
   unchanged; observation and private quarantine storage use the existing paid
   anonymous mapping adapter. ADR-0248's Host requested-Layout exception does
   not apply. The D-H2 residual remains explicit: runtime internals and allocator
   overhead outside that Storage contract are not paid item by item, the 256 MiB
   aggregate is accounting rather than RSS, and process-task debits last until
   process retirement. The 16/128/256 MiB and all count ceilings are unchanged.


8. Keep the legacy and matching transport domains separate and retain all
   current ceilings. KDC exchange, stream, logical and credential ownership stay
   Host-only through final settlement. Reader NN connections, calls, stream and
   logical bytes must have explicit legacy payload/final subshares from the SAME
   original account after its burned assignments, including the KDC+NN shared
   connection-admission headroom. Reader DN uses only its matching segment/attempt
   domain and never borrows that legacy domain. Matching NN-RPC/DN-segment
   assignments apply at the same time. Unused subassignments stay burned; each
   admitted logical response and actual stream event is independently recorded.
   Do not subtract these different units into one remaining physical number.
9. HD-10's current preparation path assigns its entire 32 MiB NN stream share.
   HD-13 must provide a narrow preparation entry with a source-derived original
   plan, reserving subsequent Reader/final shares before assigning Host work.
   It must not use the existing full assignment and then mint fresh Reader
   capacity. Use original burned assignments rather than refunding their unused
   portion from actual spending. If the existing ceilings cannot cover the plan,
   refuse before work. Existing activation and Check semantics do not change.
10. Bind the quote interpretation to the contract BUILD_ID by enumerating the
    selected non-secret HDFS configuration, NN, observation/mapped-storage and
    Reader startup/serve/funding source closure in the contract build script.
    Host verifies the exact private FD, bootstrap, Start nonce and source/pin
    before using LayoutProfile; its source-backed NN quote API accepts the
    measured result-owner Layout for independent recomputation. Host gains no
    Worker-runtime, mapped-storage or DN Cargo dependency. This source identity
    is not binary attestation or a check of an executing compiler override;
    actual platform/artifact/cohort qualification remains required.

An empty-KDC Host constructor was rejected because a caller could pass an invalid
Host configuration to acquisition. A fresh local/global Reader budget was rejected
because it duplicates the original Host allowance. Native qualification, reader
startup confinement probes, the Host final receipt, Worker source admission,
Parquet Open and distribution remain subsequent HD-13–HD-16 gates.
