# ADR-0166: Deliver generation output parents as opened descriptors

> [!NOTE]
> **Moved-directory behavior refined by
> [ADR-0167](0167-confine-each-worker-process-with-a-seatbelt-profile.md).**
> A confined Worker writes under a sandbox extension that names the selected
> path, so a directory moved during a generation fails the generation instead
> of receiving its output.

- **Status:** Accepted for the owner-requested plugin platform plan (phase 8c)
- **Date:** 2026-10-04
- **Partially supersedes:** ADR-0146's output grant, where the Worker opened
  the canonical parent itself and re-checked it by path, and its statement
  that the grant is cooperative path scope rather than descriptor
  confinement. Its publication claim, complete-output validation, cleanup
  and honest disposition stand.
- **Extends:** [ADR-0165](0165-deliver-local-sources-to-workers-as-opened-descriptors.md)'s
  descriptor lane to the output grant.

Under ADR-0146 the Worker opened the selected parent by its canonical path,
compared its identity, and compared the path again before publishing.
Writers received the staging directory as a path, and output validation
stat'ed and canonicalized paths. A Worker that resolves paths cannot be
denied the filesystem, and every path step was a chance to meet a
substituted name.

**The Host delivers the parent.** The Host already holds the selected
directory open for the Window's output authorization, opened without
following a link and checked against its path immediately before it freezes
a grant. It sends that descriptor over the descriptor lane before the Job;
`DelegatedOutputAuthority.descriptor_ticket` names it, and the canonical
parent stays in the grant as display text. The Worker claims it when it
decodes a Generate Job: a missing ticket is `InvalidArgument`, an unknown one
`FailedPrecondition`. The claimed descriptor's `fstat` must state the grant's
device and inode, else `destinationChanged`.

**Everything is relative to descriptors.** The Worker creates the hidden
mode-0700 staging child with `mkdirat`, checks that the final name is absent
with `fstatat`, publishes with one `renameat` that refuses to replace, and
cleans up with its identity-safe walk, all relative to the delivered parent.
Writers receive the staging directory as a `GenerationStaging`, not a path:
its `directory()` for writers that create relative to it, `create_file`
(missing parents created, the file created exclusively, never through a
link) and `open_file` for a readback. The Parquet writer creates its
directory and files with `mkdirat` and `openat`, and its readback inspects
the written file through the staging directory. Output validation walks
from the staging descriptor one component at a time, never through a link.

**The grant writes into the directory the Host opened.** If that directory is
moved or replaced at its path during a generation, the output is published
into the moved directory. The Host's binding check then finds no output at
the selected path, so the result is shown without Open or Reveal, as
ADR-0146's disposition rules already require. Before this record the Worker
refused to publish. The Host still checks, opens and reveals published
output by path.

The ticket joins `prisena-worker-protocol-v3`, which was not released before
it, and the pinned proto descriptor hash changes; Host and Worker rebuild
together. Output writes are now confined to the delivered descriptor rather
than cooperative path scope. This is still not an OS sandbox.

Rejected: keeping the Worker's path re-check before publication (it needs
the Worker to resolve paths, and the Host's binding check already detects a
moved parent), and handing writers the staging path (writers would stay
path-based).

Current behavior is owned by [the plugin guide](../PLUGINS.md#generation),
[the Data Generator guide](../DATA_GENERATOR.md) and
[the security policy](../../SECURITY.md#worker-delegation-and-plugin-boundaries).
Revisit with the Worker sandbox: Seatbelt still checks a create beneath a
delivered descriptor against that directory's path.
