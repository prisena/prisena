# Proposed control/census contract

Source-only, unbound. Fixed roles/order: stock-1,stock-2,gss-1,gss-2.
Shared codec imports: `check(condition,fixed_code)` raising the one admitted
`Refusal`, and `sha(bytes)->64_lower_hex`. No exception messages are returned.

## OwnedReaders API

| API | Contract |
| --- | --- |
| `OwnedReaders(children,state)` | Construct four private owner entries; no I/O or process start |
| `start_all(specs)` | Exact role-keyed dict; each value exactly arguments/environment. All four combined records precede first Popen; all handles saved before return |
| `await_ready(seconds=30)` | All four must already be started. One fixed30s group budget, interleaved READY marker poll |
| `go_all()` | Require all READY/alive; attempt GO once each; return one common monotonic deadline =firstGOattempt+2s |
| `await_held(deadline)` | Require exact common deadline; all READ_HELD markers, alive after poll |
| `held_alive()` | True only when all four currently held/alive and no FINISH attempt exists |
| `finish_all(deadline)` | Root has validated both captures; require four held/alive, one FINISH+EOF each before common deadline |
| `wait_all(seconds=10)` | One group10s actual wait budget; then validate output file/line bounds |
| `settle_failure()` | No GO; planned early FINISH/EOF or post-GO FINISH; never repeat unknown attempts; attempt all owners before raising first error |
| `retire_all()` | H wait plus direct actual Popen.wait(timeout5) fallback despite collector failure; per-owner finally closes stdin at most once; preserve/rethrow first error after all owners |

`specs[role].arguments` is a list5..128 strings, each1..65536 UTF-8 bytes,
aggregate<=131072. Last argument equals role. Oracle/HDFS/keytab args are absolute.
`environment` is a complete dict1..64 string entries, keys1..128 chars, values
<=4096 UTF-8 bytes; no inherited default environment is added by the module.
No argv/environment is copied to a control record.

Each owner is the actual private process owner expected by H.Children.wait:
process (Popen or None), record, stdout/stderr Paths, service=false; plus local
phase, markerOffset (monotonic private stdout offset), markerTail (<=4096 bytes).
Phase values: registered,started,ready,go-returned,held,finish-returned.
Private owners/handles/paths are never receipt DTO values.

Base record fields exist before any Popen:
role; started=false; actualWaitReturned=false; exitCode=null; timedOut=false;
killSent=false; normalStopPipeSent=false; privateStdinBytes=0; commands=[];
observedMarkers=[]; stdinCloseAttempted=false; stdinCloseReturned=false;
pipeCloseUncertain=false.
Actual start adds pid/processGroup (the same positive actual PID). H wait supplies
actualWaitReturned/exitCode/timedOut; unavoidable cleanup may add forcedTermination.
Root must preserve/validate any existing H wait failure bookkeeping explicitly.

Each commands entry has exactly command (GO|FINISH), attempted=true,
requestedBytes (3|7), writeReturned (bool), bytesReturned (null or actual int).
No entry is added twice for one command. Attempt is recorded before the write.
privateStdinBytes adds only a bounded actual integer return; a short/unknown return
disqualifies the command and is never retried. EOF/close flags are record-level,
with attempt recorded before the actual close and uncertainty sticky.
Normal markers are exactly READY,READ_HELD in this order. Root requires normal
commands exactly GO3 then FINISH7, total10 bytes, complete EOF/close and wait.
Pre-GO early withdrawal can instead have FINISH7+EOF or immediateEOF0; it is not a
normal data success even if the leaf's owning cleanup returns and process exits0.

The marker observer returns no stdout lines. Stdout<=16384 bytes, every line/tail
<=4096 bytes; stderr<=4194304 bytes. Root separately decodes only the exact bounded
leaf final prefix/schema after actual wait and does not publish raw logs.

## Passive observer API and exact receipt

`capture_group(readers,dn_owner,deadline)` takes the actual group and actual H DN
owner. Deadline is a float >now, <=readers.group_deadline and <=entry+1s. Root calls
it twice before FINISH, under the same common2s bound. All client/DN handles must
be actual distinct live owned processes; DN record role=dn and started=true.

Result has exactly three keys:

- networkNamespaceId: canonical positive decimal uint64 string from all five
  identical bounded `net:[id]` links, stable before/after.
- sharedTable: exactly sha256 (64 lower hex), bytes0..65536, rowCount0..512.
- peers: exact role-keyed dict, each exactly client/dn selected endpoint facts.

Each selected endpoint has exactly local,remote,state,inode,pid,fd,fdCount.
local/remote are E-parsed uppercase 8hex:4hex strings; state=01. inode is a positive
canonical decimal string. pid is the actual bound positive process PID, fd is its
actual selected integer descriptor0..2147483647, fdCount is its full census1..1024.
The client endpoint is127.0.0.1:positiveEphemeral; remote is19966 for stock roles,
19968 for GSS roles. DN is exact reversed tuple with the same known live DN PID.
Client inodes are four distinct values; DN inodes are four distinct values; the
two sets are disjoint. All eight rows come from ONE shared DN TCP-table read.
FD maps/counts and network namespace IDs are identical before/after that read.

Root must validate these exact keys/types/bounds, four roles, expected2/2 ports,
PID references, reverse tuples, namespace and inode/descriptor consistency between
the two actual captures. Unselected descriptors/rows and proc paths never appear.
The observer itself grants no qualification flag or authority token. Root can set
only fourEstablishedMixedPeersAfterValidReadsObserved after actual data/owner/
cleanup evidence also passes; NN20/fullauth/source/funding/Reader/app remain false.
