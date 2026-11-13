# Own the existing raw Jobs thread platform storage

**Status:** Accepted private platform implementation direction, 2026-11-07,
under the owner's standing Reader implementation delegation. Actual source,
physical and native qualification remain required. No Source profile is enabled.

The selected Rust 1.98.1 thread implementation creates a private System-allocated
Thread Arc and a Darwin dispatch semaphore, plus Packet, closure and startup
owners. It may initialize parent-thread TLS destructor storage. Actual cold
probes observe platform stack/guard mappings and alternate signal-stack storage
whose lifetime is not equivalent to a successful JoinHandle join. Observed sizes
and a return from dispatch_release cannot become a pre-constructor price or a
physical retirement fact. ADR-0267's opaque UI metadata/cache residual does not
cover Reader, transport or thread storage.

Replace only the SAME existing raw Jobs reader-thread role with a source-owned
pthread implementation. Keep its single existing queue and ownership route;
ordinary readers retain their existing implementation. This creates no extra
thread, task, lane, FD, endpoint, map, queue, account, allowance or higher limit.

Use checked explicit stack and guard extents with source-owned mapping and
alternate signal stack where required. Pay the complete actual mappings,
working values, typed Work Box and existing join-record storage from the same
original before mapping, allocating or starting the thread. Source and platform
getters must identify every requested extent and rounding rule. No inherited
environment value or post-constructor observation may choose a payer or price.

The native entry runs the existing named work. Audit its actual Tokio, IO,
panic and tracing paths for lazy std::thread::current, hooks or other hidden
storage; a source-owned outer thread does not qualify those callees. Explicitly
price any genuinely existing process-persistent storage before its first native
use, with its own actual lifetime. Do not prewarm or classify it as a UI residual.

Only real pthread join, complete work/TLS/controller destruction and the actual
mapping releases can retire the corresponding original loans. Keep working
loans outside the thread packet until all owning helpers return. Unknown start,
join, cancellation, panic, unmapping or native ownership retains the whole real
debt and faults the actual original. Prove quota refusal before constructors,
foreign/current failure, ordinary compatibility, source artifacts and real
System/VM release before credit, then rerun the same paired native Reader
workflow. Unsupported platform storage keeps qualification closed.
