# ADR-0252: Qualify Reader startup with finite original accounting

> **Superseded, 2026-11-19:** [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md) replaces the Reader role whose startup this record qualifies, and [ADR-0299](0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md) replaces original accounting of remote reads with operation envelopes and process limits. Kept as history. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The body below is unchanged.

- **Date:** 2026-11-03
- **Status:** Accepted for these criteria by the coordinator under the owner's
  standing delegation to finish the Storage Browser/HDFS work, after independent
  source/contract review. This decision opens no
  constructor, starts no process and accepts no C2/native result.
- **Scope:** The finite accounting qualification of the selected native HDFS
  Reader startup adapter. It supplements
  [ADR-0245 D-H2](0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)
  and partially refines [ADR-0228 clause 5](0228-isolate-hdfs-credentials-in-a-job-reader-role.md)
  only for selected startup accounting. Their accepted bodies remain verbatim.
  This is no exception for credential/crypto owners, HDFS work or Format/result
  storage. Source, authority, confinement, private supply and publication
  requirements do not change.

## Context and choice

D-H2 selects pinned sources, measured Layouts, original-account lifecycle tests
and explicit Tokio/allocator residual risk instead of an open-ended whole-process
memory proof. The current `ReaderStartupAuthority` documentation nevertheless
requires actual socket backing and hidden allocator costs in a complete startup
quote. No qualified AF_UNIX/platform startup profile currently closes that
wording. Fixed arrays alone, the old partial subtotal, or the NN's selected
2 MiB TCP platform quote cannot establish one.

Use a complete census of the selected startup's measurable ownership and a
separate source-bound platform allowance, with named system residuals. This is
an accounting contract with actual lifetime enforcement, not a claim that those
payments bound all OS backing or process RSS. Until all these criteria are implemented and verified, the positive native startup
qualification remains unavailable.

## Decision

1. **Selected inputs and a closed gate.** A native startup qualification may be
   produced only from the selected build/runtime/platform sources and measured
   Layouts, bound to the Host/child build identity and exact supported cohort.
   Preserve D-H2's Tokio `=1.53.1` and rustc `1.98.1` pins. Source changes, missing
   child shapes, unsupported platforms or incompatible measurements refuse
   qualification; they do not select a fallback price. A caller's byte count,
   `Budget`, Bootstrap, successful syscall or peer-reported Profile cannot mint
   this qualification or original payment. This record selects no new dependency
   or positive constructor.
2. **Measurable ownership before construction.** The source census includes the
   simultaneously live Host and child pre-Grant fixed frames, bootstrap/profile
   storage, control and result owners; actual future/blocking-runner/JoinHandle
   layouts; collection and string capacities, PathBuf/CString and their copies;
   Arc/Box/mutex/permit bookkeeping; and spawn action/attribute wrappers and
   bounded action counts. Include source-visible child runtime controls and FD
   ownership plus the Start/Profile/Grant state created before its imported
   Reader partition exists. The later LayoutProfile cannot
   retroactively pay for it. Account for actual overlap and ownership transfers;
   do not charge one shared backing twice or omit a real copy. A struct/array
   subtotal is not a complete census. Measurable Rust or application-owned
   storage cannot be renamed platform overhead to escape payment.
3. **An independent AF_UNIX platform allowance.** Record and prepay the selected
   platform allowance and finite descriptor/socket counts before creating a pair,
   duplicate, thread or process. Cover both the admitted initial socket capacity
   and its configured capacity; constrain settings and validate actual readback
   before relying on them. A mismatch fails closed with actual cleanup. Readback
   after creation does not pay an unadmitted initial state. Distinguish the six
   socket ends, three temporary spawn-source duplicates, child standard-stream
   setup and temporary descriptor checks. Duplicates need descriptor ownership
   accounting but do not create another socket's buffer backing. Runtime sysctl
   values or a socket probe alone are measurement inputs, not qualification.
   `SO_SNDBUF`/`SO_RCVBUF` or high-water values describe capacity/backpressure,
   not actual kernel memory. The NN TCP allowance and arbitrary constants are
   not substitutes for an AF_UNIX source/profile. This decision supplies no
   numeric AF_UNIX price.
4. **One original payer and unchanged ceilings.** A real original Source/Job
   admission supplies its existing owned payments; no per-Reader Root account,
   second global ledger or fresh import allowance is created. The startup hold
   prepays the complete selected Rust/control/IPC/platform obligations and
   actual task/queue/process ownership in that original account before their
   creation. Source-retained payments remain with their own actual owners;
   they cannot be relabelled startup credit. Later Host service/capsule and
   Reader/Format/quarantine obligations still compete under the same original
   account at their true overlap. Preserve 16 MiB Kerberos, 128 MiB per Job,
   256 MiB aggregate, four Readers, four NN channels, eight DN attempts,
   32 queued operations and 64 tasks. Class deadlines and burned transport assignments never refresh or
   refund at handoff. Generic accounting reservations alone do not qualify
   native dispatch.
5. **Actual retirement by domain.** Close actual owned FD ends before retiring
   their corresponding holds. Process ownership lasts through the sole native
   waiter's actual reap and process-group absence; runner/task ownership lasts
   through actual join. If no child was created, only a source-qualified no-child
   fact plus actual local-owner retirement can release the corresponding startup
   holds. An unknown spawn outcome is not a no-child fact. ReaderDone, EOF, timeout,
   cancellation, a dropped future or an amount/nonce echo proves neither fact.
   Late Worker/Bytes/Arrow aliases keep their original Format/quarantine and
   bounded settlement/control payments, independently of the already retired
   Reader-count hold. Original remaining debt survives missing, ambiguous,
   poisoned or lost retirement evidence; no timeout or failed delivery invents
   zero. Publication still needs the separate authentic final Host receipt and
   current source/readiness fences.
6. **Named residuals, without a zero-cost fiction.** Selected Tokio internals
   and allocator overhead retain D-H2's existing residual classification.
   Kernel socket bookkeeping, opaque platform spawn/loader implementation costs
   and OS-managed stack/image backing may also be recorded as explicit residual
   system costs of this selected startup. They are not measured as zero and are
   not claimed covered by a Rust Layout or socket capacity. Keep the independent
   original platform allowance and all measurable controls above; the residual
   is not an exception for an uncounted thread, descriptor, application copy,
   child buffer or an otherwise measurable source owner. State the cohort and
   evidence limitations wherever the quote is used. Accounting caps are not a
   complete native heap, kernel-memory, virtual-memory or RSS bound.
7. **Tests and role gates before use.** Bind each actual quote component to its
   source/layout and prove refusal before construction on insufficient original
   headroom or mismatched account/source/cohort. Test success, every failure and
   await-point cancellation, panic, full queue/capacity, partial pair/dup/spawn,
   failed Hello/Profile and unresolved reap/join. Verify actual per-domain
   retirement, both alias/Reader fact orders, no premature refund and retained
   debt on unknown outcomes. Native C2 still requires the exact executable and
   loading/confinement/FD/secret-after-Hello/denial/late-supply workflow. Component
   or accounting tests do not replace that evidence or authorize activation.

## Alternatives and consequences

Keeping a claim of complete hidden OS/allocator accounting leaves no current
source-qualified constructor and conflicts with D-H2's finite accounting scope.
Accepting only the old visible-storage subtotal or borrowing a TCP price would
silently omit owners and mistake a number for payment. The selected approach
keeps measured ownership, explicit platform obligations and real retirement,
while describing the system costs it does not bound.

The cost is a narrower resource claim: a source-qualified startup can meet this
accounting contract without proving whole-process memory. A changed source,
platform, child startup shape, buffer configuration or ownership path requires
requalification. A missing platform allowance or unclosed measurable census
keeps dispatch unavailable; current native loading and Reader-role acceptance,
operator/deployment and signing/distribution gates remain separate.
