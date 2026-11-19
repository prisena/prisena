> **Reader refinement lapses, 2026-11-19:** [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md) supersedes the per-Job HDFS Reader role of ADR-0228, so the Reader refinement below lapses. It also removes the need for this record's network rules for remote-reading plugins: once remote sources are read through the Host's Storage Access Layer, no Worker profile carries a network rule. A plugin keeps that rule only while ADR-0298 item 5's measured exception for S3 applies. Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The complete earlier file below is preserved verbatim.

> **Partial Reader-role refinement, 2026-10-27:** [ADR-0228](0228-isolate-hdfs-credentials-in-a-job-reader-role.md) selects a bounded non-secret bootstrap before confinement only for a new per-Job HDFS Reader role, followed by exact numeric NN/DN-only confinement and a correlated post-confinement Hello before secrets. The normal Format Worker startup order and S3 profile remain unchanged. Actual denial/loading/native evidence is pending. The complete earlier file below is preserved verbatim.

# ADR-0167: Confine each Worker process with a Seatbelt profile

> **Refinement, 2026-10-22:** [ADR-0189](0189-grant-local-table-roots-read-only-worker-extensions.md)
> adds the read-only extension class for accepted table roots, with explicit
> source release and per-Session containment limits. The original body below
> is preserved; Generate retains its separate read-write extension.

- **Status:** Accepted for the owner-requested plugin platform plan (phase 8d)
- **Date:** 2026-10-04
- **Builds on:** [ADR-0165](0165-deliver-local-sources-to-workers-as-opened-descriptors.md)
  and [ADR-0166](0166-deliver-generation-output-parents-as-opened-descriptors.md),
  after which a Worker opens no path, and ADR-0155's one process per plugin.
- **Refines:** ADR-0166's moved-directory behavior for a confined Worker (below).

The plan expected App Sandbox, which needs a signed binary with entitlements,
a container, and security-scoped bookmarks for every user file: a poor fit for
development builds and for a helper that is handed descriptors. Once sources
and outputs arrive as descriptors, the Worker needs almost nothing from the
filesystem, so a plain Seatbelt profile can hold it.

**The Worker confines itself.** Right after it validates its four inherited
descriptors, and before it reads the startup request, the native Worker
enters a profile with `sandbox_init`. No signing or entitlement is involved,
so development and release builds behave alike. A Worker that cannot enter
its profile exits (`confinementUnavailable`) and the Host reports a launch
failure; it never serves unconfined.

**The profile.** It denies by default and imports Apple's `system.sb`
(system libraries, time zones and the base services every process uses,
`trustd` among them). It allows signals to itself and `sysctl` reads. Files
can be read and written only beneath two kinds of path:

- a private scratch directory the Worker creates (mode 0700) beneath its
  temporary directory before confining. A Query spills there, and the Worker
  removes it when it stops;
- a path named by a sandbox extension the Worker holds.

A plugin whose operations declare remote reads also gets the system's
`system-network` rules, outbound connections to any address, the
mDNSResponder socket and the hosts file. A local-only plugin gets no network,
not even loopback.

**Generate writes under a per-Job extension.** For each Generate Job the Host
issues a read-write sandbox extension for the output parent's canonical path
(`sandbox_extension_issue_file`, class `com.apple.app-sandbox.read-write`) and
sends the token in `DelegatedOutputAuthority.sandbox_extension`. The confined
Worker consumes it when it decodes the grant, holds it for the grant's life,
and refuses a grant without a usable token (`FailedPrecondition`). Because the
extension names the path, a directory moved during a generation is no longer
writable: the generation fails instead of publishing into the moved directory
as an unconfined Worker would under ADR-0166.

**TLS trust is loaded first.** A confined process cannot read the trust store,
so the Worker loads the system's TLS trust roots before it confines itself,
and every S3 client trusts exactly those roots, with no built-in set. A trust
store change takes effect at the Worker's next start.

**Private interfaces.** `sandbox_init` is public but deprecated; the extension
functions are private interfaces that `libsystem_sandbox` exports. WebKit
grants its content process files with the same pair. An OS update could
change them, and the confinement tests and the spawned-Worker smoke would
show it. The token field joins `prisena-worker-protocol-v3`, which no release
shipped without it, and the proto descriptor hash is re-pinned.

**Verification.**
- A test process confined as a local Worker:
  - reads a descriptor it already holds;
  - cannot open, create or list any path, its home directory included;
  - cannot connect even to loopback;
  - writes beneath a granted directory only while it holds the extension;
  - writes its scratch directory.
- A remote-profile process connects, resolves `localhost` and a public name,
  and still opens no path.
- With the trust roots preloaded, the S3 transport reaches a public AWS
  bucket from a confined process. This test is ignored by default because it
  needs the internet.
- The spawned-Worker smoke runs Open, Preview, Query, Generate, loss and
  Retry under the profile, and checks that the scratch directory is removed.

**Consequences.**
- A compromised decoder can read only the sources the Worker holds, write
  only its scratch directory and a granted output directory, and reach the
  network only in a remote-reading plugin.
- Not covered:
  - the base services `system.sb` allows;
  - which hosts a remote-reading plugin connects to;
  - the unconfined Host and the shared WebView;
  - denial of service.
- A crashed Worker leaves an empty scratch directory to the system's cleanup.

**Rejected.**
- App Sandbox: it needs signing, entitlements, a container and per-file
  bookmarks.
- Allowing writes by directory-name pattern: renaming a pattern-named
  directory into place can still plant files.
- Having the Host publish generated output: it takes publication out of the
  Worker, against ADR-0146.
- Loading trust roots inside the profile: that would need keychain reads.

Current behavior is owned by [the plugin guide](../PLUGINS.md#start-hello-and-epochs)
and [the security policy](../../SECURITY.md#worker-delegation-and-plugin-boundaries).
Revisit if Apple removes `sandbox_init` or the extension interfaces, when
remote destinations can be bound per Connection, or when signed distribution
makes App Sandbox affordable.
