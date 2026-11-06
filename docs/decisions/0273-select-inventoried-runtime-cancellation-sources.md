# Select inventoried runtime and cancellation sources

**Status:** Accepted build-integration selection, 2026-11-06, by the coordinator
under the owner's standing HDFS delegation. This selects existing-version source
patches only. Complete actual caller/physical ownership, source profiles and
paired native Reader acceptance remain separate closed gates.

Select complete inventoried Tokio 1.53.1 and tokio-util 0.7.19 published sources
through root Cargo patches. Preserve their original archives, complete files and
modes, manifests/lock/licenses and exact maintained deltas. No version, runtime
or source authority changes. ADR-0263 governs the narrow runtime controls;
ADR-0270 governs distinct native cancellation without an account/token cycle.

The exact Tokio archive SHA-256 is
`202caea871b69668250d242070849eb495be178ed697a3e98aebce5bc81a0bed`
(563 original files). The exact tokio-util archive SHA-256 is
`494815d09bf52b5548659851081238f0ca39ff638363907596da739561c62c52`
(96 original files). Both retain Rust 1.71 floors. The explicit optional native
feature selects original Bytes/sync dependencies and source-owned hooks. Ordinary
cancellation/child-token/tree source bytes remain unchanged. A native Job uses
its own prepaid token; it cannot cancel the Worker's shutdown token.

Before selection, actual source primary checks and strict checks pass in ordinary
and native selected feature modes. Allocator/physical-free/alias/wakeup tests
pass, as do actual fresh-source compiled negative mutations for premature credit
and missed wakeup. Tokio's empty-feature strict mode retains two reproduced
pristine unit-value lints; it is not the application feature cohort and is not
claimed as a passing all-feature/default-empty strict gate. Five exact published
optional Linux/unstable lock records in its independent primary harness are not
added to the application or selected as runtime features.

Native controls require exact source constructor/layout and actual outer-free
hooks with original prepayment. Generic layouts, requested amounts, Role labels,
ACKs, cancellation or logical owner counts are not payment or physical receipts.
Mixed slots retain their real per-call values; persistent structure needs the
separate typed connection base. Unconnected constructors/families remain closed.
No new task, pool, account, byte allowance or scheduler exemption is granted.

Root locked graph/ordinary compatibility, complete source/caller mutations,
physical failure/cancellation paths and fresh paired application native gates
remain required. Selection enables no Some profile and grants no framework heap,
RSS, release, distribution or default HDFS product claim.
