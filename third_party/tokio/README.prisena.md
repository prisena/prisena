> Root integration preparation, 2026-11-06: the actual component source below
> passed its selected ordinary/native primary checks and strict checks, actual
> allocator/lifecycle tests and cancellation behavioral mutants. The original
> candidate notes below are retained as history; their uncompiled wording no
> longer describes those recorded runs. This copy is byte-identical in production
> Rust to that tested candidate. Dependency selection, actual caller/source and
> paired native qualification remain separate gates. No Some profile follows.

# Original-current allocation hook candidate

This is an uncompiled, source-local candidate. It preserves the entire published
Tokio 1.53.1 archive (563 original files/modes), original lock, manifests in the
immutable archive and Cargo.toml.orig, licenses and VCS identity. Archive SHA-256:
`202caea871b69668250d242070849eb495be178ed697a3e98aebce5bc81a0bed`.
The exact maintained patch records the explicit optional feature addition;
`native-current-funding` enables the existing optional bytes dependency and sync.
Ordinary feature selections are unchanged; no application manifest/pin is selected.
The original Rust 1.71 floor remains unchanged.

The hooks use the SAME bytes ScopeRef/AllocationScope/Charge, with explicit
borrowed AllocationRequest and IpcCharge. They create no scope Arc, issuer,
account, pool, Source or budget. Actual source constructors must provide Control
or exact layout-indexed IPC subshares; neither layout role nor arbitrary length
classifies IPC. Legacy reserve is not a fallback for a current.

Implemented source paths:

- `sync::oneshot::channel_native(scope, ipc)` reserves the exact private complete
  native Cell/Arc layout before Arc construction. Ordinary `channel` retains its
  original Arc allocation. Native handle aliases expose no raw Arc/Weak. The
  final native wrapper consumes Arc::into_inner, physically freeing that actual
  allocation before value/wakers, Charge owner Box and finally ScopeRef retire.
- `native_current_funding::NativeBoxFuture::try_new(future, scope, ipc)` reserves
  the exact concrete F Box layout before constructing its Pin<Box<F>>. Charge
  and ScopeRef live outside that actual Box. Ready/callback return retains them;
  real future destructor and outer Box free precede Charge and then ScopeRef.
- `current_task_native_layout` reads the real executing task's actual generic
  Cell<Future,Scheduler> vtable layout. `adopt_current_task` is unsafe and only
  admits proven preexisting non-native tasks before first native use. Its real
  task Header retains original invoices until the actual final task/waker/join/
  abort reference reaches zero. Harness::dealloc detaches invoices, physically
  frees the actual task Cell Box, then consumes invoice Boxes, Charges and ScopeRefs.
  Future::Ready, a ready JoinHandle or TaskEnded supplies no refund.

If actual value/future/control destruction unwinds, ManuallyDrop retains the
original charge/scope rather than returning unknown debt. These are concrete
source hooks, not a claim that all selected transport owners are covered.

Still open: native MPSC block/control adoption/growth/final shells, native task
constructors, scheduler/runtime backing and actual Tower/Hyper/Tonic callers,
HTTP/prost codec/string/error/alias funding and complete native workflow. Any
unconnected source/profile/Some/FullScope remains closed. No original Host fee
can be retired by Worker reap.

The independent `checks/` workspace is an app-derived locked seed only. Root
must apply the shared bytes explicit-IPC API, minimally normalize that exact
seed, verify all registry versions against application Cargo.lock, compile/run
actual allocator-aware tests and strict checks, test ordinary/native feature
modes, perform actual source/caller behavioral mutants, and bind exact source/
artifact/features/build identity/native evidence before any dependency choice.
No compilation/test/qualification result is claimed for this candidate.

## Additional MPSC candidate (not compiled)

The `native-current-funding` non-Loom path wraps every actual Chan Arc alias,
including logical WeakSender (which already owns Arc strong in upstream), so
actual Arc::into_inner frees its shell before queue/wakers/controls and fee nodes.
No std Weak or raw source Arc escapes. The actual Block Box stores full original
invoice chains through reuse. Every source block free uses an outer finalizer:
Box free, actual invoice Box free, charge-owner Box destruction, then ScopeRef.
An allocation-free source atomic reader/exclusive guard in the existing Tx protects preclaim target blocks against
receiver reclaim/reuse/free; producer traversals share read access, reclaim uses
exclusive access. Block/Chan invoice chains use an allocation-free source atomic gate, never a lazy native mutex. It adds no account, financial counter, channel, permit or task.

Unsafe bounded Sender::try_send_native / OwnedPermit::send_native reuse existing
capacity and the same tail counter. Native adoption/growth reserves exact full
Chan Arc, Block<T> and invoice Layouts before native touch/new constructors.
Block IPC is explicit from the actual caller; Chan is explicitly control only.
Payment failure occurs before the tail compare-exchange. After successful claim
only the existing infallible source write path runs; refusal cannot leave a gap.
Same-original reused block invoices reject a changed IPC classification. Generic
layout helpers cover component concrete T only; application acceptance needs a
specialized actual Tonic/Hyper Message/F facade and all caller gates.

This candidate still does not qualify new native channel/task creation,
ordinary close/growth following native ownership, every cancellation/drop/panic
case, a complete all-or-nothing multi-backing adoption transaction, Tower or any
application/native caller. Source/Some/FullScope remain closed. The new independent
harness cases use actual allocator pointers armed before ordinary construction,
check last logical WeakSender after receive, and check refusal preserves ordinary
capacity/FIFO. These tests have not been compiled or run by this child.
