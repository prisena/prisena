# ADR-0165: Deliver local sources to Workers as opened descriptors

> **Refinement, 2026-10-22:** [ADR-0189](0189-grant-local-table-roots-read-only-worker-extensions.md)
> adds a source-lifetime read-only extension for confined table-root member
> access. Delivered descriptor and no-follow traversal remain mandatory;
> the original body below is preserved.

- **Status:** Accepted for the owner-requested plugin platform plan (phase 8b)
- **Date:** 2026-10-03
- **Partially supersedes:** ADR-0140's local delegation, where the Worker
  opened the delegated path and re-checked a path-level Revision. Its source
  forms, Session-bound authority, remote scope, credentials, revocation and
  release stand.
- **Extends:** ADR-0142's inherited transport with one descriptor lane, and
  ADR-0155's plugin SDK with the local read interface plugins share.

Under ADR-0140 the Host validated a canonical path once and the Worker opened
it, checking path, size and modification time around its reads. A file renamed
over the path between a check and an open was read as another object, a link
placed on the path after selection was followed, and every read named a path,
which kept any later OS sandbox from denying the Worker the filesystem.

**The Host opens.** For each Open of a local grant the Host opens the canonical
path itself, component by component from `/` with `O_NOFOLLOW` (`O_DIRECTORY`
for every directory and the table root, `O_NONBLOCK` for a file), and requires
the kind the grant states. A canonical path has no link, so one met there was
put there after selection and the Open fails `invalidAuthority`/`local-source`.

**The descriptor lane.** Each Worker inherits one `AF_UNIX` `SOCK_DGRAM` socket
at descriptor 201 (`--descriptor-fd`) beside its three streams. A datagram
carries one descriptor as `SCM_RIGHTS` and, as its only bytes, a fresh ticket
of 16 random bytes in lowercase hexadecimal; message boundaries keep a ticket
and its right together. The Host sends it before `SubmitJob`, retrying a full
lane for at most two seconds, and the grant's `descriptor_ticket` names it. The
canonical path stays in the grant as display text. The Worker drains the lane
without blocking when it decodes an Open, holds at most 64 unclaimed
descriptors (closing the oldest first), and discards any datagram without
exactly one right and a whole, valid ticket. A grant without a ticket is
`InvalidArgument`, an unknown ticket `FailedPrecondition`, a descriptor of the
wrong kind refused. A repeated submission is answered before its grant is
decoded, so a ticket is claimed once.

**Reads.** The grant keeps the descriptor for its Session. A table member
opens below the root's descriptor with `openat`, one normal component at a
time, never through a link. Every read is positional; no Job moves the shared
offset. The Revision is the descriptor's `fstat` (device, inode, size and
modification time): a Session reads the object it opened. A file renamed over
its path does not affect it; the object changed in place fails the next read
`sourceChanged`; Open Latest Revision has the Host open the path again.

**One local read interface.** `prisena_plugin_sdk::local_source::LocalSource`
is that interface for plugins: the witness and its check, an Open's capture in
bounded chunks with cancellation and deadline under the Job's read gates,
checked range reads, readers with their own offsets, and the file as the one
object of a read-only object store registered in the Query's own runtime for a
DataFusion scan. `prisena-parquet` takes the opened descriptor and checks the
same `FileWitness` from `prisena-model`. Remote reads keep their budgeted
reader in the Parquet plugin, the only plugin that reads remote sources.

The protocol becomes `prisena-worker-protocol-v3` and the pinned descriptor
hash changes; Host and Worker rebuild together. Nothing on the Worker side
opens, stats or resolves a local source path. Generation output still writes
through a path until it moves to a directory descriptor; Host Workspace
listing remains path-based. This is not an OS sandbox: the Worker could still
open paths itself, and denying that is the sandbox's work.

A Session holds one descriptor, within Session admission. A submission refused
before its grant is decoded leaves its descriptor queued until a later claim
or eviction. The witness is not a content hash: an in-place rewrite that
restores size and modification time is not detected.

Rejected: carrying descriptors inside gRPC (HTTP/2 over a stream cannot carry
`SCM_RIGHTS`); a stream socket for the lane (no message boundaries); opening a
standalone file relative to its parent directory in the Worker (a wider grant
than the file); keeping path stamps beside the descriptor (the race this
removes); and sharing a seek offset between Jobs.

Current behavior is owned by [the plugin guide](../PLUGINS.md#bounds-and-authority)
and [the security policy](../../SECURITY.md#worker-delegation-and-plugin-boundaries).
Revisit when a plugin needs a file outside its grant (a sidecar beside a
standalone file), when the Worker sandbox lands, or if per-Session descriptors
become a resource limit.
