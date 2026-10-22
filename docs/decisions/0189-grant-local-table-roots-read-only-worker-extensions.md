# ADR-0189: Grant local table roots read-only Worker extensions

- **Status:** Accepted on 2026-10-22 as a prerequisite of the owner's
  [local table-plugin migration](0188-reintroduce-local-delta-and-iceberg-generic-plugins.md).
- **Date:** 2026-10-22
- **Refines:** [ADR-0165](0165-deliver-local-sources-to-workers-as-opened-descriptors.md)
  and [ADR-0167](0167-confine-each-worker-process-with-a-seatbelt-profile.md)
  for directory-backed local sources. Standalone descriptor access,
  confinement, remote policy and Generate output authority remain in force.

## Context

A delivered directory descriptor is sufficient for bounded listing, but it
does not authorize new member opens under the current Seatbelt profile.
Disposable confined-process probes reproduced `EPERM` for direct and nested
member `openat`, while delivered-file `pread` and directory listing succeeded.
Reopening paths or allowing the ambient filesystem would discard the existing
authority contract. Delivering every future table member separately through
the Host would require a new dynamic member-request protocol and move format
discovery into Host coordination.

## Decision

The Host may issue a `com.apple.app-sandbox.read` sandbox extension for the
exact local table root already accepted through native source authority.
The extension accompanies that root's delivered descriptor in the private
native `LocalSourceAuthority.sandbox_extension` field. It is required for a
confined `TableRoot` or `TableRootWithMetadata`, forbidden for a standalone
file, and never accepted as a WebView field, adapter-private path, credential
or durable setting. The profile adds the read extension class; the existing
read-write class remains Generate's output authority.

Prepare the descriptor, token and wire grant together at dispatch. The Host
opens the selected root without links and checks that its path observation
and delivered descriptor name the same device/inode before and after issuing
the extension. Failure publishes no source. This is not an atomic filesystem
snapshot or a guarantee against an arbitrary rename race during the platform's
path-based token issuance. Neither the Worker nor a metadata document may
choose a broader root. An explicit metadata path stays below that root.
These checks bind the object opened at dispatch to its issued root extension;
the existing accepted source retains a canonical path, not a frozen
acceptance-time inode. Format Revision capture starts from the delivered object.

The Worker validates source form, descriptor kind and bounded token before
installation. It holds the consumed extension in shared source-grant state,
releasing it explicitly on source release and on final drop. Missing, malformed
or refused native tokens fail closed. Unconfined in-process unit fixtures may
omit the token; that exception is test machinery, not a native fallback.

Adapters continue to open members component by component below the delivered
directory FD, with no symbolic links, no absolute/traversal references and
nonblocking type checks. Bounded immediate-directory listing uses an independent
enumeration offset, finite work/retention limits and cancellation/deadline
checkpoints. It returns a complete admitted listing or fails. A directory
observation is a change fence, not a format-native Version/Snapshot or proof
of complete table Revision. Each format must still freeze and revalidate its
metadata selection, member witnesses and required negative observations.

Extension tokens are bearer capabilities. Their bytes stay out of Debug,
diagnostics, performance captures, settings, WebView data and results. Generated
native protobuf Debug must redact the token even when nested in Host request
Debug. Failures expose fixed sanitized reasons.

The private protobuf descriptor and build identity change; paired Host and
Worker builds remain mandatory. The protocol stays v3 under exact build and
descriptor admission. This adds no Tauri permission, network access, writable
source capability, plugin-specific Host command or new source path input.

## Lifetime and containment limits

A sandbox extension grants the subtree to the Worker process, while Rust
source and Job gates enforce individual Session authority. A compromised
decoder in that process can read any member of its currently granted roots;
the OS does not restrict it to the format's later captured inventory. Several
grants for the same root can overlap. Releasing one logical grant cannot
prove process-wide denial while another grant covers the same subtree.

Final extension release denies new member acquisition, but cannot recall an
already opened descriptor or copied bytes. Source release fences new work and
late publication; existing runtime cancellation/drain and per-read checks
remain necessary. Canceling one reading Job does not release its Session's
authority. Failed/canceled Open, discarded publication, final Session release
and Worker shutdown must retire the corresponding source hold.

A moved root either remains readable through its delivered object or fails
under the platform extension; it never silently binds to the replacement at
its former path. No automatic extension refresh or path fallback is allowed.
The tested behavior belongs in the execution ledger. This remains the
single-trusted-user, first-party plugin model, not hostile-code isolation
between Sessions or an atomic snapshot filesystem.

## Verification and alternatives

Ordinary tests cover source/token coherence, bounded no-follow traversal and
listing, special-file refusal, cancellation/release, redaction and cleanup.
A confined subprocess must exercise the production source decode and listing
implementation, demonstrate raw write/rename/delete and outside-read denial,
and distinguish extension release from already-issued descriptors. Test-only
mechanism fixtures do not prove full Host admission or table semantics; real
table plugins still need spawned-supervisor and native GUI acceptance.

Rejected: broad path allow rules; a read-write source extension; disabling
confinement; treating inherited directory listing as member-open authority;
and a new dynamic Host file-open broker for this static read-only scope.
Revisit if source trees need tighter per-member OS containment, hostile
plugins, another platform, or Apple changes the extension interfaces.
