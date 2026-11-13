# Own persistent native controls on the connection

**Status:** Accepted implementation direction, 2026-11-06, by the coordinator
under the owner's standing HDFS delegation. This explicitly refines ADR-0257
and ADR-0260 for source-enumerated persistent controls only. It grants no Source,
Some profile, native acceptance, extra account, pool, task or resource allowance.
The earlier accepted bodies remain verbatim.

The actual Tokio channel and existing connection task retain their original
charges until physical destruction. Charging those persistent controls to each
new current retains completed calls indefinitely. The existing limits are four
active retained callbacks, 64 outstanding payload operations by default, and
64 MiB shared payload memory. Callback admission and physical retirement are
separate; neither limit may be raised or conflated to hide this retention.

Select one affine connection-control base lease for the existing logical
WorkerConnection and actual Worker epoch, outside Sources, Jobs, Sessions,
Windows and currents. Its two existing Control/Bulk physical connections are
named subowners. Actual native connection-generation identity remains required;
a received epoch, pointer or stream number cannot establish it. The base is
installed before first HDFS ownership, never refinances old native debt, and
retains exact old/new overlap across any already-supported replacement.

Use the Host's existing aggregate persistent reservation mechanism and import
its authenticated, predebited Worker partition once into the SAME existing
PayloadMemoryLedger. The Worker base is a typed non-CALL reservation inside that
ledger, not a new issuer or PayloadOperation. Its bytes compete with every value
under the unchanged 64 MiB ceiling, while it consumes neither an active callback
slot nor an outstanding CALL slot. Host and delegated Worker debits partition
real payment under the unchanged 256 MiB aggregate. No independent byte pool,
Root/OperationAccount, source/IO authority or increased ceiling is introduced.
The base record, scopes, keepers and bookkeeping must themselves be prepaid.
Only one bounded base record exists in the existing connection/epoch owner.

Only actual, independently source-enumerated persistent structural controls
qualify: channel ownership/control, the persistent Tower receiver/driver,
connection task controls, empty connection/store capacity, and the already
inventoried empty SDK factory root/mutex base. Their concrete constructors use
a typed base capability. Generic F/T layouts, Role, IpcCharge::Control or equal
amounts cannot select that payer. Mixed payload storage refuses unless a checked
source split exists. Native requests/messages/futures, IDs, header/status/body
bytes, URI/codec/output storage and IPC remain on their one real current. Where
a persistent slot embeds native value state, use an actually prepaid per-call
Box/envelope or an equally exact split; moving a pointer must not erase its
current owner. Persistent controls drop every per-call reference after its use.
ADR-0265's never-index rule still prevents native HPACK payload persistence.

Base preparation uses only the existing authenticated private descriptor lane
and same-task pre-read path. Define and independently test an explicit versioned
base binding before implementing it; do not hide fields in PRCPRE01v2 padding,
create a new RPC/lane/FD/task, or issue money from received amounts. Independently
compiled profiles, the real Host debit, full connection/epoch/nonce binding and
one-time import are required before the first relevant constructor or native IO.
The base never authorizes reading or publishing a Session.

Each CALL releases active admission at its actual producer end; its values and
temporary owners remain outstanding until actual physical retirement. Base bytes
remain visible and reduce available headroom across completed calls. Record a
warm connection baseline separately from final teardown: at teardown both base
and call ownership must retire. Host credit needs actual Host backing/shell,
scope and keeper destruction; only the existing genuine sole Format-epoch reap
may replace Worker-owned retirement. RPC/ACK/flush/EOF/inner Drop is insufficient.
Unknowns or poison retain the full original owner and identity. D-H2's existing
scheduler/timer/IO-registration residual and process task-count policy stay
unchanged; this decision supplies no framework or allocator exemption.

Required gates include more than 64 sequential calls on the same live connection
with one stable base, four simultaneous callbacks, retained current aliases,
base plus ordinary/native pressure at the unchanged byte ceiling, duplicate or
foreign epoch refusal, constructor/growth overlaps, actual control/Arc/Box free,
independent Host/Worker retirement, SDK and mixed-store cases, and compiled
mutants selecting the wrong payer. Full source/artifact/caller and fresh paired
native qualification remain mandatory before a positive Source or Some profile.
