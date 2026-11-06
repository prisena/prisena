> **Accepted by the owner, 2026-11-06:** The owner explicitly selected
> “采用开发边界，继续完成（推荐）”. The local development native UI
> resource boundary below is authorized for implementation and qualification.
> This does not pass source/native gates, enable a profile, authorize unfinished
> merge or promote default/release/remote scope. The original proposal body is
> preserved verbatim below; its former proposed status is historical.

# Bound development native UI through public APIs

**Status:** Proposed, 2026-11-06. Owner decision required before implementation
or profile selection. This is a proposed native resource-boundary exception,
not acceptance, a passing test or permission to merge unfinished Reader work.

ADR-0260 requires the current to pay native copies, owners and controls and
states that there is no framework exemption. The native UI must construct
Foundation/CoreFoundation responses and interact with Objective-C. These system
implementations do not expose all internal allocation/alias layouts through the
selected public APIs.

The actual fresh-process CFAllocator probe on 2026-11-06 compiled and executed
against the pinned Rust sources and current macOS SDK. Its custom allocator
received the requested allocator object and controlled allocations, but
CFURLCreateWithBytes used a different allocator for its internal string.
Independent dyld observation recorded four unmatched requests of 4, 32, 1128 and
80 bytes outside the callbacks; the stacks include Foundation's Swift URL parser,
CoreFoundation string creation and libobjc cache insertion. The strict test
failed. These observed sizes are evidence for that run, never a future price or
worst-case bound. The separate earlier custom-NSString probe also failed on
unfunded runtime cache allocation. No prewarming, estimated slack or suppressed
observer produced a pass.

## Proposed boundary

For the explicit local development HDFS Stage F profile only, retain exact
original ownership/payment for application and selected transport/Reader
allocations, source input/output byte backing, exposed CFAllocator requests,
new Rust/native wrapper shells and their actual physical retirement. Preserve
all existing input/output byte, shared ledger, per-call, task, concurrency and
source-read limits. Scope, credentials, cipher, source witnesses, publication
fences and Reader isolation do not change. Preview/SQL source reads and default
HDFS product activation remain separate.

Treat only opaque Foundation/CoreFoundation/Objective-C/WebKit implementation
metadata and runtime caches reached through the selected public native UI APIs
as a documented external residual. Do not claim item-by-item prepayment,
complete native account-zero, a native heap/RSS bound or physical-free proof for
that excluded storage. This does not exempt controlled response bytes, URI/header
input bounds, application queues/futures, parsing/transport buffers, credentials,
Reader storage, format leaves or any newly added third-party library.

Use public APIs and explicit ownership; no private runtime/cache patching,
allocator-global mutation or hidden retry. The actual original-controlled body
and exposed allocator owners must still outlive their native aliases. Unknown
controlled ownership or panic retains its real original debt. The development
profile and documentation must explicitly distinguish its controlled accounting
from the external native UI residual, with exact source/SDK/artifact binding.
The original strict probe and its failure remain unchanged evidence. Separate
boundary tests must record all observed requests and verify the promised
controlled subset without turning unmatched requests into synthetic payment.

## Decision and gates

Accepting this proposal authorizes that narrow development boundary; it does not
pass any source/native gate or authorize immediate merge. Complete all affected
source, ordinary compatibility, ownership, failure/cancellation and paired native
Reader acceptance checks and independent review before merge. Broader release,
remote/distribution and product promotion require their own explicit decision.
Keeping the current strict boundary leaves native activation closed while a
complete alternative ownership implementation is developed and proved.

The coordinator's probe artifacts are
`reader261-cfallocator-r2-actual.json` and `.log` under the local verification
directory `/private/tmp/prisena-storage-completion/`; the actual binary and dylib
hashes are recorded there. This proposal changes no code or accepted ADR body.
