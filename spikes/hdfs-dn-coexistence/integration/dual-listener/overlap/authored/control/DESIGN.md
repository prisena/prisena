# Four-owned-reader control and passive census — source-only draft

These two modules are authored source only: no target import, controller execution,
compiler, Docker, credentials or experiment. They have no entry point, credential
operation or import-time filesystem/process/network action. Root's independently
admitted pure `overlap_codec` module supplies one `Refusal`/`check` implementation;
observer additionally imports `sha(bytes)`. Root must bind the exact codec source
and load it under that fixed module name before admitting these module definitions.
No passed H/E global, old entry point, source file or resource authority is patched.

`OwnedReaders(children,state)` expects the actual unchanged H `Children` interface:
`records` list, `wait(owner,seconds)` with actual wait bookkeeping, and `bounds()`.
Four owners remain separate from H.live, preserving the E rule against aliasing an
uncertain stdin close through another retirement layer. Each launch specification
contains actual Java argv and a complete explicit environment. Its final five args
are oracle path, HDFS path, explicit principal, keytab path, fixed role. The group
records all four ownership entries before the first Popen, saves each actual Popen
result before post-start updates/stdio context closes, and creates all four before
any READY await. Stdout/stderr parent handles are context-managed; stdin is the one
separately tracked child-control owner.

Root's normal sequence is start_all -> await_ready(30) -> go_all -> await_held ->
first capture -> second capture -> finish_all -> wait_all(10), followed by normal
service retirement. GO starts one 2-second group deadline at its first attempt.
Root requests each capture with min(group_deadline,monotonic()+1). Capture itself
also enforces that deadline is within both the common group bound and one second
from capture entry. Both captures and FINISH writes/EOF must finish by the common
deadline. `finish_all` cannot certify a census; root calls it only after validating
the actual two captures. The group never publishes a qualification flag.

The marker poll is interleaved across all four stdout files, bounded at16KiB per
file and4096 bytes per line, including final output. Raw private stderr is bounded
at4MiB per child and not exported. Group record schemas are in SCHEMA.md. Public
leaf reports are deliberately decoded by root, separately from marker/owner logic.
GO is3 bytes and FINISH7; the nominal parent count is10 bytes per child. Attempt
records precede writes and closes; a command with an unknown or short return never
gets resent. Stdin close gets one attempt, independent of command completion.

`settle_failure()` sends no GO. Known pre-GO READY may receive clean FINISH+EOF;
a started pre-GO owner can receive immediate EOF. Both are normal early withdrawal
with earlyWithdrawn=true/passed=false and exit0 only if the leaf closes its owned
filesystem/login normally. After a completely returned GO, one FINISH can be queued
for the planned held phase. An uncertain/short command gets only its own EOF, never
another command. A prior uncertain close remains retained rather than retried.
`retire_all()` actually waits every started owner and records any unavoidable
forced retirement; no such case can qualify. H.Children.wait checks collector
bounds before Popen.wait, so a persistent collector error cannot be the only reap
route for these separate owners. Per-owner finally performs one actual direct
Popen.wait(timeout=5) when its actual wait has not returned, records only the real
return, and then attempts the independently tracked stdin close once even if the
wait failed. The first collector/wait/close error is retained and re-raised after
all owners are attempted, so direct reaping never repairs failed qualification. Root must call failure settlement and
actual retirement in its finally path, retaining fixed error-class diagnostics
while still attempting the remaining owners. Successful parent validation requires
all four started/waited/exit0, exact markers/commands/EOF/close returns, no timeout,
kill/forced/unknown result, valid leaf results and complete normal service cleanup.

The passive observer preserves E's exact 1860-byte fd_sockets/proc_tcp source span,
SHA256475013468ba5aaf76cd32385588961044d9b391815b19877cf986434181e70d7.
It retains1024 FD entries,4096-character links,64KiB/512-row TCP tables and2048-byte
rows. New namespace observation uses only actual process handles, bounded Linux
`/proc/PID/ns/net` links matching `net:[positive_uint64]`; all five namespace IDs
must agree before using one DN namespace table, and must stay equal afterwards.

One capture takes the five namespace IDs, five FD maps, ONE actual DN TCP table,
then all five FD maps/namespace IDs again. It requires each map and count unchanged,
four held/alive children with no FINISH attempted, and the same actual live DN.
It selects one client-owned ESTABLISHED peer for each fixed role: two19966 stock,
two19968 GSS; four distinct tuples and eight distinct endpoint inodes. All four
reverse rows must belong to that DN's actual FD map in this same single table.
No union of separate per-reader TCP reads is used. Output has only eight selected
endpoint facts, their FD counts, the one shared-table hash/bytes/rows and numeric
namespace ID. No raw table, unselected descriptor target, path, message or credential
is returned. `/proc` capture is a bounded observation, not an atomic kernel snapshot.
Root compares selected identities between two captures and owns final coherence.

The finite result can establish four ESTABLISHED mixed peers after valid reads.
It supplies no active payload execution, throughput, combined memory/funding,
private server counter, source authority or application credential acceptance.
Current H105/TCP67 and all service/container/algorithm policies remain unchanged.
Actual source bindings, global/host DTO validation, leaf-schema agreement, strict
compilation and the actual valid four-reader timing remain required before use.
