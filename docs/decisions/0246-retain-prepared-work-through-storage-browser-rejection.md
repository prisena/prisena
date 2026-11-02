# ADR-0246: Retain prepared work through Storage Browser rejection (CR-4)

- **Date:** 2026-11-02
- **Status:** Accepted by the coordinator under the existing HD-5 actor task
  and the owner-authorized [execution plan §5.2](../research/storage-browser-execution-plan-20261029.md#52-共享文件规则)
  CR process, registered on [map #912](https://github.com/prisena/prisena/issues/912).
  This records the coordinator's interface correction, not a separate owner
  review or native application acceptance.
- **Partially amends:** [ADR-0235](0235-freeze-storage-browser-observation-contract.md),
  decision 2's assumption that every Ready grant releases synchronously.
  [ADR-0238](0238-revise-storage-browser-contract-v2.md) decision 4's original-owner
  settlement and [ADR-0239](0239-complete-storage-browser-native-integration-seams.md)
  effective Slice admission remain in force. Earlier bodies stay unchanged.
- **Scope:** Native preparation/rejection lifecycle only. No wire/schema,
  dependency, resource limit, permission, credential, source-read, application
  activation or native qualification change.

HD-5 already authorizes a paid actor that owns its NameNode client and retires
by close/join or by transferring its actual unfinished owner to quarantine.
Preparation can be Ready while that actor remains alive awaiting a command.
Dropping its grant requests stop but need not finish retirement. The former
unconditional `retained: None` kept the original HDFS account paid while hiding
that unfinished work from the Browser Scheduler's endpoint quarantine.

## Decision

1. `Prepared<G>` and `PreparedOperation<G>` carry a required static function
   pointer with the shape
   `fn(G, Box<dyn RetainedOwnership>) -> Option<Box<dyn RetainedOwnership>>`.
   Each producer explicitly selects its rejection behavior; the pointer moves
   unchanged with the original grant and reservations into begin.
2. Every explicit rejection after Ready, including deadline arithmetic,
   effective Slice admission and Driver begin refusal, consumes those owners
   through this hook exactly once. The returned owner enters
   `PreparationFailure.retained` with the original operation, Binding and
   preparation cost. The core charges that cost once and transfers unfinished
   work into its existing endpoint quarantine with the original payment.
3. The idle helper drops both owners synchronously and returns `None`. It is
   valid only when that destruction actually releases their resources. A
   live actor requires a hook that requests stop and returns the real retained
   owner and original payment until retirement is confirmed. No timer, copied
   counter or unrelated replacement reservation proves release. The hook
   grants no new acquisition, dispatch or renewed deadline.
4. Raw Drop of a live actor's grant is only the adapter's stop/retention
   fallback. It does not return a failure to the core and cannot claim a
   Scheduler-visible quarantine handoff. The core must keep driving stopped
   preparation or operation work to explicit rejection or finish; it must not
   discard an unfinished future and describe Drop as synchronous release.
5. Non-actor Drivers select the idle helper where their existing synchronous
   release contract holds. HD-5 supplies its actor hook in its own implementation
   after this contract change; the CR alone enables no HDFS application entry.

## Consequences and verification

The explicit pointer makes each Driver state its ownership behavior without
adding a boxed closure or making the frozen contract source-specific. Keeping
unconditional `None` was rejected because aggregate payment alone does not
supply the Scheduler's quarantine accounting; treating every raw Drop as a
handoff was rejected because no owner is delivered to the core on that path.

Contract tests must cover idle release, arithmetic/admission/begin rejection,
a retained actor that reaches zero only after actual retirement, and a single
charge of preparation cost. The HD-5 regression must keep rejected Ready work
visible in Scheduler quarantine while it remains live, then release it after
retirement. These checks are design-correctness evidence; source-qualified
protocol and owner native acceptance remain separate.
