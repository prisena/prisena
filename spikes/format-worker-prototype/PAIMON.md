# Issue 263: throwaway local Paimon worker

This extension opens one table per invocation in the same worker as Parquet and
CSV. Protocol V4 adds a dedicated host-owned object broker on the reviewed V3
framing and Query-terminal baseline; V1/V2 measurements
remain historical and do not measure this dependency closure.

The host retains the canonical table directory descriptor. During Open it binds
validated relative keys to opaque positive object IDs or negative observation
IDs. Every ancestor and final object is opened without following symlinks;
only regular files are admitted. The worker receives no absolute table path.
Valid `snapshot/LATEST` is required. Freeze closes binding, revalidates both
positive and negative observations, then seals the worker's known-key map.
Query resolves only that map and uses the exact selected snapshot and schema.
The host validates Query-required positives immediately before Query dispatch
and before publishing its candidate. Selection-time negatives and LATEST do not
select a later revision. Listing and mutation methods are unsupported.
This first experiment fails Open when LATEST is absent, malformed, at the
upstream `hint + 1` overflow boundary (`i64::MAX`), or stale
with snapshot-(N+1) already present: the pinned upstream discovery then needs
listing, which this deliberately narrow authority does not expose. The smoke
gate exercises all four cases on temporary copies and requires no published
Session and no absolute path in the failure output.

The broker mutex owns one complete request/reply transaction, including raw
range bodies and the framed descriptor reply followed by SCM_RIGHTS marker.
The separate command socket owns Query/Cancel; it never consumes broker replies.
Replies echo relative binding keys or object IDs/range offsets. Open's absolute
deadline and Query cancellation stop new read admission, and terminal messages
follow private runtime drop, thread join, and zero-active ownership checks.
Idle command/broker sockets wait for readability without an operation timeout;
once a frame starts, its socket timeout remains bounded. Shutdown wakes and joins
the reader. This also corrects the V2 standalone-file broker's idle behavior.
Query failure is a typed, joined terminal with final read counters; metadata
read while rebuilding a provider before SQL rejection is included. All fd grants
end at freeze; Query-required objects remain available only through range reads.
Runtime initialization and thread dispatch complete before `QueryStarted` is
sent. After that message, every admitted terminal needs final monotonic read
counters and the real zero-active/runtime-drop/thread-join boundary; an internal
panic or unavailable final audit ends the worker epoch instead of publishing an
uncorrelated error as a Query terminal.

Parquet children acquire their bound descriptor and use the production leaf's
File-taking optional-pool capture seam. Its read/seek algorithm is the local
algorithm. ORC and Avro use source-neutral native readers over the bounded object
broker. Query uses the frozen read-only Operator and pinned native provider.
Current, QuickLook, Manifest Entry and native child projections use retained
arenas and cannot perform source reads.

The existing `PaimonResourceVector.remote_closure_*` fields conservatively bound
this object closure; their historical names do not claim remote provenance.
The Session must report `is_remote() == false`. The host's 2,048-binding cap
matches the default closure-members policy; the complete vector is checked at
capture seal. Each final remeasurement walks the actual child maps, sums each
leaf's admitted native retained-byte measure, and adds key capacities and an
explicit conservative BTree allowance: one full 12-value-slot/16-pointer-word
node per entry. Shared nodes are intentionally overcounted. No JSON wire size
stands in for retained native allocation.
The source-owner audit also charges its steady-state wrapper and each shared
broker/registry/accounting/range-owner Arc+Mutex allocation once, including
retained read-guard vector capacity. Its broker descriptor adds one common
opaque handle. The complete ORC/Avro subject/family populations and native byte
measures are rewalked before seal, and fill the three physical resource axes.
CaptureRuntime's metadata byte counter must equal the actual source ledger,
including the separate delta from final provider reconstruction.
The host's authority audit permanently consumes each admitted range attempt and
records requested bytes, actual source-delivered bytes, failed calls, and calls
with any short `read_at` syscall (including partial calls later completed by the
loop). Unreceived reservation bytes are released. It always checks the final
descriptor revision, even after short reads or EIO; revision drift takes priority.
The worker separately consumes its attempt cap, but its `Reads` does not adopt
host bytes from failed/incomplete replies. Failure can therefore leave different
host source-I/O and worker complete-delivery totals; it fails that operation.
No second error frame follows a possibly committed body or descriptor reply:
the broker shuts down the shared endpoint, including all cloned handles.
The worker also permanently fences its broker after any echo, frame, partial
body, timeout or ancillary-descriptor failure; a later Query cannot reinterpret
the remaining bytes as a new frame. A complete typed pre-commit `ObjectError`
alone leaves the framing reusable. The standalone-file proxy shares this rule.

Run `bash paimon-smoke.sh` for the locked offline build, tests, checked-in
Java-reference fixture rows (Parquet-backed append/partitioned, ORC and Avro),
native child pages, read-only SQL, held in-flight Query cancellation/recovery,
and shutdown/reap. Raw evidence stays in ignored `results/paimon-v4/`. This is
first-party process isolation, not an OS filesystem sandbox or a stable SDK.

Shared production contract changes are confined to `prisena-paimon`'s
source-neutral Operator/provenance and injected Parquet File resolver, plus
`prisena-parquet`'s subject-only File optional-pool capture seam. Protocol,
host authority, worker composition, and measurement drivers are excluded spike
implementation. The three formats are statically compiled into one worker.

`verify_paimon.py` independently compares every external package's name, version,
source/revision and checksum in the spike lock to the root lock. A locked build
alone does not prove this identity subset. The current worker includes both the
crates.io and pinned-git `orc-rust 0.8.0`: this is the real upstream dependency
duplication, not an alternative format selected at runtime. Build/runtime
comparison to static #262 belongs to the later measured cohort, separately from
these shared contract changes and functional correctness gates.

The tracked [Paimon v4 measurement report](PAIMON_MEASUREMENTS.md) keeps the
single-sample build comparison, functional summary, source manifest, and raw
evidence hashes separate from this design description.
