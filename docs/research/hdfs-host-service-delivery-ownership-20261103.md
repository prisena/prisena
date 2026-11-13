# Host service delivery ownership — 2026-11-03

This is the small HD-13 adaptation after source checkpoint `109a94c7` and the
separately reviewed phase-floor correction `13acdac5`. It is not completed
Host Reader orchestration, a source caller or native acceptance. No budget or
Bootstrap/Grant protocol semantics change is selected here.

`AuthServiceSet::into_owned` moves the actual provider `ServiceSet`, original
ordinal map/count and safe confirmation facts into `OwnedAuthServices`. Its
concrete fields contain no configuration borrow. No key/ticket is cloned,
no TGT/keytab is retained, no new acquisition runs and no payment is recreated.
The old borrowed API remains available. The native caller independently keeps
its actual configuration and source owner/payment through delivery.

`HostCapsuleEnvelope` owns an actual original crypto+IPC Permit, bound to the
same `ReadingOperationAccount` and startup correlation. After the confined
Start exchange it binds the exact bootstrap digest, supply nonce, local
deadline and issuer requirement. `encode_reserved` checks that complete
binding, actual account identity, maximum frame and complete requested
backing, then moves the same Permit into the real capsule buffer. It does not
accept an arbitrary amount/Permit or charge the capsule a second time. The
separate actual encoding scratch still has its own original payment.

The owning service set and encoded capsule must coexist under the unchanged
16 MiB crypto, 128 MiB Job and 256 MiB aggregate limits until their real use
ends. Closing a Host NN connection does not retire either secret owner.
Bootstrap's requested Reader ceiling still equals Grant's actual predebit;
the native plan must choose a smaller source-derived request when necessary
and reject an unfit overlap before private body delivery. No late budget
increase, uncharged import or new per-Reader account is introduced.

The authored Core memory-peer test checks the same ticket/key addresses before
and after the owning conversion, `Send + 'static` ownership, unchanged original
live payment through conversion and encoding, one keytab read/acquisition,
simultaneously retained services/capsule/config, and return to the original
account baseline after real owners Drop. It performs no socket or native send.
The reservation unit checks foreign account, mismatched nonce, one-less frame,
exact original payment movement and unchanged IPC/crypto dimensions. The
independent auth `checks/` workspace adds a compile-only external owning-output
witness; its functions are not runtime evidence.

## Verification status

On November 3, Core/Auth locked library checks and the independent auth
`checks/` locked library check passed on the shared `sb-hd3` target, with two
jobs and incremental compilation disabled. The two new Core tests each passed
(one test, zero failures):

- `reader_delivery_moves_paid_services_and_capsule_without_copying_keys_or_double_charging`
- `capsule_reservation_rejects_foreign_account_nonce_and_one_less_frame_without_repayment`

The first ownership-test run failed with `Authority` because its setup called
the private reservation helper without the existing public begin path's
Binding-budget preflight. The test now performs that same registry preflight;
production authorization and budgets did not change. This is a setup correction,
not a red demonstration of the target ownership/payment behavior.

The source gate has a separate actual red/green: running the frozen `98cb15f8` verifier
against this exact new Auth source fails with `source inventory mismatch:
prisena-hdfs-auth/src/lib.rs`; the adapted verifier passes. No source or old
record was temporarily weakened to obtain that result. Independent narrow
source review found no definite ownership/funding P1/P2 and closed the source
verifier omission after its fix. Rustfmt and diff checks passed. These scoped
checks do not extend the earlier `109a94c7` library/18-test evidence into a
full-HD13 result; strict/full verification remains later work. Native Reader,
actual private-send/drain, complete startup payer, source admission and final
alias/receipt checks remain separate unfinished gates.

`crates/prisena-hdfs-auth/HD13.source.json` freezes the adaptation's exact source
and patch separately. The earlier keytab source, HD-12 source record/patch,
controlled provider inventory/patch, manifests and locks remain unchanged.
The shared `file-observation/verify-source.py` validates the old HD-12 source
and patch at the recorded HD-13 base, the new auth source and exact patch at
current source, and the complete separate compile-caller closure under
`checks/`. It does not relabel the older record as the new implementation.
