# Bound Reader test barriers on the existing control lane

**Status:** Accepted development-test protocol direction, 2026-11-06, by the
coordinator under the owner's standing HDFS delegation. It implements HD-16's
existing mutation-test requirement. No source/caller/native qualification,
production profile, extra task, descriptor, account or budget is granted.

Use the existing Reader startup/control stream (inherited FD 204) for one
explicit development-only barrier. The range stream cannot safely carry its
release: a queued READ may precede the release while that same execution path
is held. Do not add a lane, FD, helper task or filesystem polling. The selected
App and same-binary Worker both require the default-off test feature; ordinary
builds reject this syntax.

The frame is 160 bytes including its 4-byte length. Integers are big-endian.

| Range, half open | Field |
| --- | --- |
| 0..4 | length 156 |
| 4..12 | `PRHDBR01` |
| 12..14 | version 1 |
| 14..15 | Arm 1, Reached 2, Release 3, Abort 4 |
| 15..16 | AfterInitial 1, AfterData 2, BeforeFinal 3 |
| 16..32 | selected BUILD_ID |
| 32..64 | exact existing Bootstrap digest |
| 64..96 | actual original Start/supply nonce |
| 96..128 | nonzero original Host one-run barrier nonce |
| 128..136 | range sequence |
| 136..144 | event sequence, exactly 1 |
| 144..152 | fixed earlier monotonic barrier deadline |
| 152..160 | eight mandatory zero bytes |

Arm is sent once after actual confined Hello and nonce creation, before Start.
Its range sequence is zero. The deadline is frozen to the earlier of the
original operation/generation deadline and Arm creation plus 60 seconds; no
frame or wait refreshes it. The existing actual owner independently retains
full original binding. Hashes and received nonces label this binding; they
cannot choose their own source, task, authority or payer.

The SAME Reader execution path emits exactly one Reached at its selected point:
AfterInitial follows real initial observation and source equality before the
first range request; AfterData follows the first successful range's complete
DN bytes/CRC and length check, before its post-range fresh observation and any
output publication; BeforeFinal follows actual Finish admission and payload
closure, before `partition.begin_final()` and final NameNode observation.
Reached carries zero range sequence for AfterInitial and the actual nonzero
range/Finish sequence for the other phases. Host validates the retained Arm
binding and phase, then records that actual sequence. Release or Abort repeats
the complete Reached tuple with only kind changed. Release-before-Reached,
duplicate, stale, foreign, malformed, padded, expired or refreshed tuples refuse.
No path, executable, mutation command or source bytes travel in this protocol.

The existing Host reader demultiplexes ordinary final reports and the barrier.
A test event is merely a reached observation. The external fixture operation
must actually finish before release. Waiting uses the same control owner/path,
the frozen deadline, cancellation and EOF; outside an armed barrier ordinary
pending-byte cancellation semantics remain fail closed. Unwinding aborts or
tears down rather than publishing a success. Actual final report, final fence
and Host-confirmed real Reader reap remain mandatory for publication.

Source-enumerated arm/controller/frame/future/notification owners and every
actual read/write overlap require the original startup/working live and IPC
payment before construction/dispatch. Terminal/final NameNode reserve cannot
fund the hold. There is no additional allowance or payment inferred from wire
amounts; absence/refusal of this test funding is an unavailable test, never a
passing cell. Native resource residuals remain only their separately accepted
scope and never exempt controlled buffers or owners.

Codec negatives, exact three source-position mutants, no output while held,
cancellation/EOF/deadline and actual ownership/free gates must precede use.
Fresh application acceptance still requires all five owned mutations at each
of the three barriers (15 cells), separate B-HD33 confinement and required
measurements. Test protocol/component results alone close none of those gates.
