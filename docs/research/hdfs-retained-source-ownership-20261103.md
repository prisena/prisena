# HDFS retained-source ownership candidate

This is one HD-13a ownership slice on `ddf6efba`, not an application Source,
Reader startup implementation or native acceptance. The candidate has no
production admission or retirement-proof constructor. HD-15 must still supply
the actual authorized Open and original source payer; HD-13b must supply the
authenticated source-release channel and actual Format Worker process waiter.
Missing any of these remains unavailable. There is no default payer, new
per-Job Root, Browser-lease substitution, SDK or private-proto change.

## Native entrance and complete witness

`HdfsSourceOpenAdmission` has private fields and no public constructor, decoder
or default. Its future native producer must bind the actual Source/Open to
the original HDFS retained-source ledger owner, original Open account, complete
immutable `HdfsFileObservation`, source reference, Format Worker epoch, source
readiness and unique release nonce. RootAccount here means the HDFS retained
ledger account; its identity does not prove a Browser Root or source authority.

`HdfsRetainedSourceOwner::from_open` only consumes that closed admission. It
checks the complete content witness, existing ID bounds, nonzero nonces,
exact account identity, actual paid dimensions and live original Open before
allocating the two private Arc owners. A clone shares the original full
witness and payments; no digest or WebView field replaces the block vector.
This slice does not encode, import or send metadata. The later metadata-only
FD must carry the entire ordered content vector under the existing 16 MiB /
4095-block limits, outside the Worker runtime mutex, without SPNs, addresses
or tokens. The Host observation remains Host-only.

## Original payment and destruction

| Owner | Required existing payment | Retirement |
| --- | --- | --- |
| Host observation and local Source Arc | Original observation permits plus a conservative Source retained share covering their requested bytes and the exact Arc layout | Last real local alias frees Arc backing, then observation/config/path/vector owners, then Host Source share |
| Worker full-source copy | Original Source retained bytes and IPC, covering the complete source-backed Worker invoice | Last local owner plus authenticated SourceReleased **or** actual Format Worker epoch reap |
| Native release state | Original Source payment for exact Arc layout, selected native mutex backing and actual identity String capacities | After remote/local retirement; identity and mutex die before payment |
| Release watcher/queue | One actual original Open queued-operation permit and watcher backing | Same independent retirement closure; no Reader-count loan |

The retained Host share deliberately overlaps the original observation's
payments. No old configuration/crypto permit is erased or relabelled when
forming a Source. All claims compete under the unchanged aggregate/retained
limits. This is conservative accounting, not a measured maximum file capacity.
The private Worker invoice has no current production producer: HD-13b must
cover its actual metadata/control/import owners before HD-15 can construct
admission. A caller-supplied scalar or public amount cannot supply that proof.

Validation keeps admission intact on refusal so local fields are destroyed
before their matching payments. The new Arc allocations happen only after
the original payments have been checked. Per-transfer handles contain only
an alias to the existing owner; actual IO/task/frame/FD backing still needs
its own source-qualified caller payment.

## Independent facts and failures

`begin_transfer` checks the exact original Source owner and atomically burns
the one remote attempt before the descriptor can first leave the Host. Its
returned owner holds the local payload through actual send/cancel/drain.
Dropping that handle, EOF, JobAck, Session terminal, Root Close or Rebinding
does not undo the attempt or prove remote destruction.

SourceReleased and WorkerReaped are separate, one-use latches. Either can prove
remote retirement, and a previously authenticated release may arrive before
or after the actual process-reap report. Both still wait for the real last
local alias. Reap before transfer prevents a later transfer. Wrong source,
epoch, readiness, nonce and replay are refused without returning payment.

The Host proof types have private fields, with no constructor, decoder, clone
or default. Later construction must come from the actual original channel or
sole process waiter; source-frame epoch echoes and session-id background
threads are not evidence. This is intentionally a closed interface today.

A dropped watcher after possible transfer, poisoned state or unknown remote
ownership retains the actual Worker/control/queue payments. There is no
timeout refund. If the last watcher is lost, that retained debt is deliberately
not recoverable in-process by this small module. The integration must keep
the original paid release owner reachable until actual retirement.

## Candidate checks and next gate

Authored unit cases cover foreign/incomplete original payments, actual String
capacity, original Open closure, exact-source transfer, wrong/replayed facts,
local-last-alias and remote-fact order, both remote facts in either order,
pre-transfer cancellation, and lost/poisoned watcher debt. The last cases run
in isolated instances of the same unit-test executable so deliberate debt
retention does not contaminate another test. They start no Reader, application
or network. Leaf-decoded synthetic metadata is not source/native evidence.

On November 3, Core/Host locked library checks and all-targets Clippy with
warnings denied passed. All seven ownership tests passed, with no ignored
tests in that group. Rustfmt, diff checks and the HD-10/12/13/ADR-0250 source
inventory/exact-patch gate passed. Independent review of the exact frozen
candidate found no P1/P2 issue; none of its nine Rust files changed during
compilation or testing.

The first test compilation reused stale Auth/Contract artifacts from another
worktree in the shared target and could not find the already implemented
`AuthServiceSet::into_owned` and `SourceSpec::encoded_len`. Touching those two
current source files forced compilation from this worktree; no content,
production code or test setup changed. This was a build-artifact mismatch,
not a failing ownership regression demonstration.

These checks cover this ownership slice, not full HD-13 or native acceptance.
Real Source/Open construction, the complete Worker invoice, metadata delivery
and actual source-release/reap hooks remain explicit separate closed gates.
