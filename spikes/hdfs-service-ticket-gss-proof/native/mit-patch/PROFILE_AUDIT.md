# Exact v3 profile boundary: source audit, not a new runtime qualification

The patch and historical artifacts remain unchanged. “Sealed” in the proof
ABI/evidence means one **process-selected explicit file-backed profile**.
It does **not** mean immutable configuration bytes or isolated per-Job profiles.
The setter compares a serialized baseline, but the stored profile is copied
through official contexts; it is not reconstructed as an immutable buffer.

These findings use the official MIT 1.22.2 archive in `source-manifest.json`.
Its matching source commit is
[`8570e77819563e036027e1da789d08ec9333ed4d`](https://github.com/krb5/krb5/tree/8570e77819563e036027e1da789d08ec9333ed4d).

- [`krb5_init_context_profile` and `krb5_get_profile`](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/krb5/os/init_os_ctx.c#L433-L455)
  both use `profile_copy`. The copy calls
  [`profile_copy_file`](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/util/profile/prof_init.c#L294-L318),
  which retains the filespec and can share file data by refcount in
  [`prof_file.c`](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/util/profile/prof_file.c#L557-L585).
  New file iteration calls `profile_update_file_locked`; the
  [update path](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/util/profile/prof_file.c#L293-L370)
  can stat, reopen and reparse a changed file. No live reload experiment was run.
- The bridge first checks/closes the explicit profile file, then calls
  `profile_init(path)`, which opens it again. The current fixture admission is
  neither descriptor-bound nor race-proof. A later profile reload can also
  evade the bridge's initial text check of include/module directives.
- GSS name import/display/release and credential release create contexts too
  ([name release](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/krb5/rel_name.c#L32),
  [credential release](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/krb5/rel_cred.c#L33)).
  If context initialization fails, release can return before releasing its
  object; the bridge currently ignores release status. Failure-state cleanup
  and erasure therefore remain unproved. Existing context wrap/delete paths
  reuse their context; they do not all construct a new profile context.
- GSS mechglue has its own
  [mechanism/interposer configuration loading](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/mechglue/g_initialize.c#L475-L500)
  and forces an initial load around lines 1019–1021. The Kerberos profile hook
  does not replace that mechanism. A finite empty-env/Seatbelt success is not
  proof that every library path is free of ambient reads.
- The selected profile, global MIT/GSS state and caches are process-owned in
  a one-operation proof. Different concurrent Job profiles, profile retirement,
  cache lifecycle under every alias/failure, aggregate memory, and actual
  zero-account/drain are not implemented or qualified by the setter.
- Host AS/TGS APIs are synchronous. MIT's
  [KDC transport](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/krb5/os/sendto_kdc.c#L1493-L1494)
  can wait indefinitely on an established TCP stream without `request_timeout`.
  The current bridge does not set that option; external finite-process control
  is separate from a production cancellation guarantee.

These are explicit production gaps, not changes to the observed finite
service-only/AES/GSS matrix. No application policy, patch byte or credential
was changed to close them during this source-delivery work.
