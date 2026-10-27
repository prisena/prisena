# Native service-ticket bridge: finite prototype only

This C ABI is outside the application graph. It uses official MIT APIs for key
operations, AS/TGS acquisition, credential marshal/unmarshal and GSS import.
No password derivation, cipher or Kerberos protocol is implemented here.
The proof-specific MIT source changes are in
[mit-patch/source-manifest.json](mit-patch/source-manifest.json) and
[mit-patch/explicit-profile-cache-only.patch](mit-patch/explicit-profile-cache-only.patch).
They are not an adopted dependency, complete source-inventory policy or bundle.

Build against an explicitly selected prefix into an owned temporary directory:

```sh
bash native/build.sh ABSOLUTE_MIT_PREFIX ABSOLUTE_OUTPUT
ABSOLUTE_OUTPUT/bridge-probe --selftest
```

`bridge.h` is the Rust-callable ABI. `bridge_host_acquire` returns a bounded
malloc-owned secret bundle; call `bridge_bundle_free` exactly once. The Host
loads one explicit principal's selected AES-SHA2 keys into a private MEMORY
keytab, acquires a non-forwardable/non-proxiable/non-renewable TGT, requests
exact NN/DN service credentials, marshals only those credentials, then frees
its keytab/TGT/cache/context state. It never writes a ticket/keytab cache file.

`bridge_worker_import` preflights the official credential-v4 layout before
unmarshal and rejects unexpected client/service, TGT, second ticket, forwarding
flags, non-AES-SHA2 key types and insufficient remaining life. Each target gets
a separate fresh MEMORY cache. Before and after GSS import, actual enumeration
must find exactly its one admitted service credential. The Worker never receives
the Host keytab or TGT. `bridge_worker_service_only_inventory` reports this
check; constructor success does not authenticate a peer or prove a scan budget.

`bridge_worker_gss_cred` returns a **borrowed** process-local `gss_cred_id_t`.
Keep its opaque `bridge_worker` owner alive through every caller GSS context;
the caller must not release the borrowed credential. Only
`bridge_worker_free` releases it and the caches. The Rust wrapper must share
the same exact MIT GSS library instance; `bridge_gss_init_address` supports
an address-equality check. No pointer crosses private IPC.

`bridge_gss_context_enctype` uses only the non-upstream proof metadata OID,
returning an actual established-context enctype integer. Its MIT handler
prefers the acceptor subkey, then the context subkey; it neither exports key
bytes nor consumes the context. This is distinct from the credential session
key type reported by `bridge_worker_enctype`. Public SSPI/lucid inquiries that
also export keys are not used.

## Exact limits and boundaries

- Only keytab v2 input, at most 64 KiB, 64 framed records, 8 components per
  principal, 255 bytes per component/realm and 16 selected entries. Selected
  keys must be enctype 19/16 bytes or 20/32 bytes. These are finite fixture
  choices, not a newly approved production algorithm policy.
- Explicit non-secret profile input is at most 8 KiB and rejects include/module
  directives. Files must be absolute regular owner-owned files; keytab input
  also requires no group/other permissions. Final symlinks are refused.
  The profile parser reopens the checked path: this fixture-only handoff is
  not a descriptor-bound, adversarial TOCTOU-proof configuration admission API.
- Each official serialized credential is at most 16 KiB, two per bundle,
  at most 32,784 bytes overall. Principal/address/authdata counts and field
  lengths are preflighted; trailing garbage and second-ticket data are refused.
  The serialized material contains secret session keys and must remain in
  native memory/private IPC, excluded from logs, files and WebView DTOs.
- Minimum remaining life is an explicit 30–240 seconds; the CLI uses 60.
  Initial TGT life is requested as 300 seconds. Server times still require a
  proper clock/skew policy before application adoption.
- MIT acquisition APIs here are blocking. The prototype controller needs a
  finite process deadline; this ABI supplies no production Job cancellation,
  task drain, revocation, accounting, aggregate-memory or erasure proof.

## Original and controlled MIT distinction

The original public GSS import APIs create their own default contexts and may
resolve default client keytabs. A caller-supplied `krb5_context` does not fix
that. Strict import therefore requires the controlled artifact's
`prisena_gss_set_profile(profile_t)` hook. Diagnostic import is an explicit
separate opt-in; its success would not qualify absence of ambient access.

The exact official 1.22.2 archive and seven-file patch are recorded in the
manifest. `PRISENA_GSS_EXPLICIT_PROFILE_PROOF` selects one explicit process profile,
secure GSS contexts, explicit-cache initiators and cached-only service lookup; IAKERB/S4U, default keytabs and initial acquisition are rejected.
This is not a multi-profile/concurrent production design. The sealed profile
is retained until process exit and remains file-backed: it may reload.
The captured `explicitSealedProfile` flag confirms hook installation, not
immutable profile bytes. See the [profile audit](mit-patch/PROFILE_AUDIT.md)
for mechanism lookup, failure cleanup and production isolation gaps. Version-2 build failure on unexported
`profile_copy` was repaired through exported `krb5_init_context_profile` and
`krb5_get_profile`; that failed build remains separate evidence.

The CLI `--roundtrip HOST_PROFILE KEYTAB PRINCIPAL NN_SPN DN_SPN WORKER_PROFILE`
uses a fresh `posix_spawn` child with empty environment and a private Unix
FD198 to transfer bounded secret frames. It preserves diagnostic stdio and is
**unconfined**, not the actual four-lane Worker envelope. The root Rust proof
owns source reads, actual GSS principal/mechanism/flags/confidentiality checks,
the explicitly modified Seatbelt profile and all HDFS acceptance claims.
