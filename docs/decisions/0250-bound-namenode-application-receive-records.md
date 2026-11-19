# ADR-0250: Bound NameNode application receive records separately

> **Superseded in part, 2026-11-19:** [ADR-0299](0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md) replaces items 3 and 4, the prepayment of receive frames and decoded records from the original Kerberos and Job accounts. [ADR-0297](0297-target-stock-hdfs-clusters-and-follow-their-protection.md) replaces the enctype 20 and auth-conf assumptions behind item 1's protected-token sizes, which follow the negotiated mechanism instead. The fixed 1 MiB plaintext receive profile and the 8 MiB logical reply ceiling stay. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The body below is unchanged.

- **Date:** 2026-11-02
- **Status:** Accepted by the coordinator under the owner's standing completion delegation and the instruction “还差什么，都统一做完吧”. This selects a finite NN receive profile and original payments; source, component and paired native acceptance remain distinct.
- **Refines:** [ADR-0225](0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md), [ADR-0245](0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md) D-H2/D-H4 and [ADR-0249](0249-bind-reader-service-only-source-and-predebited-private-supply.md). Their accepted bodies remain unchanged.

The owned Hadoop 3.5.0 fixture returned a single 70,113-byte protected record for
1,000 directory statuses. The old NN receive profile advertised 16,456 bytes and
rejected that record before unwrap. The refusal was incorrectly presented as an
identity change. The exact Hadoop source at `dbcc7cd797100e6b32cd84f85b53a5193a5f9af0`
wraps the entire RPC response in `Server.wrapWithSasl`, without splitting it at
SASL's negotiated raw send size. The ordinary listing request has no caller page
size; changing `startAfter` would skip entries rather than establish coverage.

1. The native NN constructor selects a fixed **1 MiB application plaintext**
   receive profile. With the selected enctype-20 implementation's exact 72-byte
   overhead, it advertises and enforces **1,048,648 protected-token bytes**, within
   RFC 4752's 24-bit field. A 16 KiB outer-framing margin gives a fixed
   **1,065,032-byte application SASL frame** ceiling. Admission happens before
   owning the declared frame and before unwrap; oversized output remains fatal.
   A logical reply still has its independent 8 MiB ceiling and may use multiple
   admitted records. No automatic enlargement, fallback or retry is added.
2. Only NN application receive changes. The shared public/default mechanism
   constructor used by DN retains 16 KiB plaintext and 16,456-byte advertised
   receive tokens. NN and DN sends stay capped at 16 KiB and the peer's maximum.
   Handshake/control tokens stay at 64 KiB and NN handshake frames at 128 KiB.
   Enctype 20, key roles/lengths, mutual authentication, exact service/identity,
   auth-conf, integrity, flags, sequence, clock, expiry and terminal-failure
   checks are unchanged. The larger constructor is crate-private.
3. Each NN application raw frame is prepaid with **2 MiB CryptoControl**. Each
   decoded record and synchronous unwrap scratch is prepaid with **3 MiB
   DecodedRecord**, retained through the final Pending plaintext owner. Both
   use the original caller's Kerberos and Job accounts. Consumed Pending storage
   is dropped before the next record; no receive queue is introduced. Source
   analysis bounds variable requested backing by `F + 2P + 136`: raw frame F,
   optional RRC rotation, decrypt/output retained capacity and SHA-384 digest.
   The selected owner/crypto layouts and an external requested-allocation probe
   check the fixed allowance; these are not allocator usable-size, stack-depth,
   kernel-memory or RSS bounds.
4. The NN located-response quote and the Host/Reader contract build identity
   include the changed source. The conservative all-site Kerberos quote becomes
   **11 MiB + 16 KiB**, before original caller/controller owners. The active NN
   receive-site claims total **7 MiB + 16 KiB**. Every actual reservation still
   competes with other original owners under the unchanged **16 MiB Kerberos,
   128 MiB Job and 256 MiB aggregate** ceilings; maxima need not fit together.
   No Reader-local allowance, Host graph expansion or extra funding is granted.
5. A mechanism application-envelope refusal maps to `Limit(Frame)`, preserving
   the browser's protocol-input coverage reason. Actual GSS failures retain
   `Protection`. Both terminate the same mechanism. Source inventories and exact
   patches are updated additively: earlier source, allocation and native records
   retain their original bindings and are not relabelled as covering this change.

Keeping the old profile would accurately refuse ordinary large NN batches.
Raising `dfs.ls.limit` compatibility by changing the owned server alone would not
fix the client. Advertising a small maximum while silently accepting a larger
record would violate the negotiated contract. An unbounded or shared NN/DN
increase would widen unrelated authority and invalidate funding assumptions.
The finite NN-only profile instead admits the observed ordinary cohort while
retaining explicit refusals for larger records. Revisit this decision for a
larger finite cohort, a different provider/algorithm, changed allocation closure
or a need to change any total budget.

Current checks and remaining native gates belong to the
[NN guide](../../crates/prisena-hdfs-nn/README.md) and the
[source/verification record](../research/hdfs-nn-application-receive-profile-20261102.md).
