> Root integration preparation, 2026-11-06: the actual component source below
> passed its selected ordinary/native primary checks and strict checks, actual
> allocator/lifecycle tests and cancellation behavioral mutants. The original
> candidate notes below are retained as history; their uncompiled wording no
> longer describes those recorded runs. This copy is byte-identical in production
> Rust to that tested candidate. Dependency selection, actual caller/source and
> paired native qualification remain separate gates. No Some profile follows.

# Native cancellation ROOT candidate, uncompiled

Complete published tokio-util0.7.19 archive SHA256
494815d09bf52b5548659851081238f0ca39ff638363907596da739561c62c52,
96 original files/modes, manifests, lock and licenses are preserved. Ordinary
CancellationToken/child_token/tree source bytes are unchanged. Optional
native-current-funding selects existing rt and Tokio native control only;
no package version/root pin is selected. Library Rust1.71 floor is unchanged.

The separate NativeCancellationToken has no ordinary child_token method.
Checked try_child_token returns ChildrenUnsupported without allocation/panic.
NativeRoot is only atomic flags + actual inline native Notify. It stores no
account/loan/scope. Native Notify uses Tokio source-owned allocation-free gate;
its complete actual private root-Arc Layout is exposed before construction.
The actual external control OwnerBox is prepaid separately. Root's initial
OpenImport CONTROL POD must have no AccountRef; current uses its same finite
FutureScope original. There is no second current/byte pool/issuer.

An independent keeper holds the real actual root Arc and original owner Box.
Actual Arc::try_unwrap frees the outer allocation before Notify, then consuming
ownerBox destroy precedes original settlement. Cancel/Ready/last logical handle
is not free. Live aliases/unknown/panic preserve keeper/debt. Borrowed/owned
waiters and dropguard reference the same root. Native and Worker shutdown are
independent. A caught wake panic marks root poisoned before rethrowing.

Four new external source/allocator tests cover actual root constructor and
zero lazy native allocations, aliases/owned wait/dropguard/checked child refusal,
native wakeAll and pre-cancel/dropwaiter, and native/ordinary NotifyOne/permit/
pre-notification compatibility. They are UNRUN. The checks wrapper is not a
PRIMARY implementation lint; checks/source-primary targets actual src/lib.rs
as crate tokio_util, production deps/features/targets/lints only, no dev/tests.
Root must minimally normalize the exact app-derived locks offline, use actual
TokioNotify source + current Bytes ABI, verify every registry source/version/
checksum and preserved source patches, run ordinary/native primary strict,
new actual System tests and compiled fresh-source behavioral mutants. No source/
caller/native Some qualification is claimed. Initial original bank/Job binding
and all live caller integration remain mandatory before any positive profile.
