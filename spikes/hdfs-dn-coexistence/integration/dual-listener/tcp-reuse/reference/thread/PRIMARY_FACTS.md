# JDK 17 Thread identity: finite primary-source facts

Scope: source research only. One original Java file at the previously accepted
OpenJDK pin, seven bounded nonrecursive Git tree responses, and three byte-exact
legal files borrowed from the existing inventoried source set. No JVM, compiler,
authentication, service, experiment, or worktree mutation occurred. No stopped
credential-kernel sources were accessed.

## Public contract

The [Java SE 17 Thread API](https://docs.oracle.com/en/java/javase/17/docs/api/java.base/java/lang/Thread.html#getId())
specifies a positive long identity assigned when a Thread is created, stable and
unique throughout that thread's lifetime. It explicitly permits reuse following
termination. This is a lifetime guarantee, not permanent process-wide or
cross-process uniqueness. Its declaration is `public long getId()`: the method
is not final. The source class itself is also not final.

The same API defines
[currentThread](https://docs.oracle.com/en/java/javase/17/docs/api/java.base/java/lang/Thread.html#currentThread())
as returning the executing Thread object and
[isAlive](https://docs.oracle.com/en/java/javase/17/docs/api/java.base/java/lang/Thread.html#isAlive())
as indicating a thread that has started and has not died. These are separate
facts from equality of two recorded numeric IDs.

## Exact pinned implementation

Original repository: openjdk/jdk17u. Commit:
`20a272cada273ceeec432dc027ddb62a93304143`.
Original file: `src/java.base/share/classes/java/lang/Thread.java`.

- [Lines 208-214](https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/java.base/share/classes/java/lang/Thread.java#L208-L214):
  the stored `tid` is private and final; allocation calls a synchronized private
  method that increments the static long `threadSeqNumber`.
- [Lines 460-461](https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/java.base/share/classes/java/lang/Thread.java#L460-L461):
  the constructor assigns `tid` using that allocation method.
- [Lines 1751-1764](https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/java.base/share/classes/java/lang/Thread.java#L1751-L1764):
  the lifetime/reuse contract is present in the pinned source; the non-final
  getter returns the final field directly.
- [Lines 262-268](https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/java.base/share/classes/java/lang/Thread.java#L262-L268):
  `currentThread()` is static native and returns the current Thread reference.
- [Lines 1053-1062](https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/java.base/share/classes/java/lang/Thread.java#L1053-L1062):
  `isAlive()` is final; this implementation checks its private VM-associated
  thread pointer for nonzero.
- [Lines 781-800](https://github.com/openjdk/jdk17u/blob/20a272cada273ceeec432dc027ddb62a93304143/src/java.base/share/classes/java/lang/Thread.java#L781-L800):
  the contract forbids restarting a completed Thread; the implementation rejects
  `start()` when the thread status is not NEW.

The inspected Java allocation method has no explicit recycling, reset, or
overflow guard. That observation supports a narrow implementation inference; it
does not strengthen the portable API contract into an unbounded never-reused
identity, qualify a running JVM binary, or cover subclass overrides or VM internals.

## Consequence for the supplied peer/worker premises

Same PID plus the same numeric Java thread ID at two sequential READ records is
insufficient by the public API alone to prove one continuously live worker:
the first thread could terminate before a later thread receives the same ID.
A PID is not a Java object identity, and getId() is not documented as the native
OS thread ID. The actual worker subclass must also be known not to override this
non-final method before applying the base implementation's behavior.

If the separately established server contract creates exactly one fresh Thread
per accepted peer and retains that worker/peer mapping for the same continuously
owned kernel socket, the socket and ownership continuity supply the additional
lifetime premise. The JDK lifetime guarantee is then compatible with the claim
of one live worker. Equal inode numbers at isolated snapshots are not themselves
proof of uninterrupted socket identity, and this JDK source does not establish
any kernel inode-lifetime property or the server mapping. No server-source or
runtime verification is claimed by this note.

## Source identity and legal metadata

Thread.java: 83,240 bytes; SHA256
`c6a36812ef28b4b2918f1f8f87facd60917e87542f4d885e62906135fae20843`;
Git blob `e1ea45cafc2f2296053f2dea128ca93681206db0`; Git mode `100644`;
local mode `0644`. The original GPLv2 plus Classpath exception file header is
preserved. LICENSE, ASSEMBLY_EXCEPTION, and ADDITIONAL_LICENSE_INFO are preserved
unchanged; their hashes, original modes and prior inventory identity are recorded
in `retrieval.json`. `mode-trace.json` binds the seven complete tree responses
from the immutable commit through the original Thread.java blob. No repository
archive or recursive tree was fetched.
