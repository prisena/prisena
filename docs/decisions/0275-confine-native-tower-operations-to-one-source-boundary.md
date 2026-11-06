# Confine native Tower operations to one source boundary

**Status:** Accepted source-candidate boundary, 2026-11-06, by the coordinator
under the owner's standing HDFS delegation. It refines ADR-0263's necessary
Tower 0.5.3 candidate only; no dependency selection, Source/Some or native
qualification is granted.

The actual published Tower crate forbids unsafe code. Its proposed native
pointer queue requires source-owned erasure/recovery of the same uniquely
owned Message Box, typed connection-base adoption, and an independent physical
Handle/Mutex/fee finalizer. The initial candidate scattered these operations
through service/worker modules and failed actual primary compilation. Removing
the safety lint for the whole crate is not the selected remedy.

Keep the original `forbid(unsafe_code)` for ordinary feature selections. Only
`native-current-funding` selects crate-level `deny(unsafe_code)` with one
explicit local exception at the new `buffer::native` boundary. Move every new
unsafe operation, unsafe API declaration and its physical allocator tests into
that module; service, worker and all other production modules retain denial.
Keep original archives/manifests/licenses and the exact complete source delta.

The exception admits only: the uniquely owned Send+'static Message Box's concrete
pointer erasure/recovery/consuming free; genuine typed source/base adoption and
clone operations validated by the named actual Tonic factory; and outside-keeper
actual Handle Arc/native mutex/fee destruction in physical order. A logical Drop,
reference count or callback return is not proof of allocation free. Unknown or
panic preserves the real owner/debt. Generic F/T, Role, layout equality or received
amounts do not select a base payer or create authority. No task, queue, pool,
allowance, source profile or broad unsafe-code exception is introduced.

Actual ordinary/native primary checks and strict checks, compatibility tests,
allocator-aware before-construction/refusal/alias/free-order tests and fresh
compiled behavioral mutants remain required. Root adoption and complete actual
caller/physical/paired-native qualification are separate. Core's pure funding
modules retain their independent `forbid(unsafe_code)` unchanged.
