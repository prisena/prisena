> **Later finite implementation:** [The offline first-step slice](../../spikes/hdfs-credential-kernel/scoped-gss/README.md) implements construction, exact service channels, initial AP-REQ and partial cleanup. The complete exchange/privacy/closure/funding contract described below remains unqualified; synthetic Tickets authenticate no peer.

# Scoped service-ticket GSS: proposed source interface

2026-10-27. Design for the accepted service-ticket/controlled-DN direction; **not implemented, tested, adopted or an account-zero proof**. Reference: pristine MIT 1.22.2, commit `8570e77819563e036027e1da789d08ec9333ed4d`, archive SHA-256 `3243ffbc8ea4d4ac22ddc7dd2a1dc54c57874c40648b60ff97009763554eaf13`. This replaces neither the historical [seven-file proof patch](../../spikes/hdfs-service-ticket-gss-proof/native/mit-patch/explicit-profile-cache-only.patch) nor its [audit](../../spikes/hdfs-service-ticket-gss-proof/native/mit-patch/PROFILE_AUDIT.md); it addresses their [production gaps](hdfs-service-ticket-production-seams-20261027.md). No crypto changes or key-copy inquiries are proposed.

## Small interface, deep module

The external seam is one native module owning a Job/Generation authentication owner. `frozen` contains bounded immutable profile data, original correlation/validity, exact client and authorized NN/DN service tuples, and admitted service credentials. It accepts no profile/cache paths, TGT, keytab or caller-selected mechanism. Opaque channel IDs include owner identity and generation; raw GSS objects never escape.

```c
int pg_owner_create(const pg_frozen *frozen, pg_owner **out, pg_error *err);
int pg_channel_open(pg_owner *, uint32_t service_slot, pg_channel *out,
                    pg_error *err);
int pg_channel_exchange(pg_owner *, pg_channel, pg_operation /* STEP/WRAP/UNWRAP */,
                        pg_bytes input, pg_output *output, pg_error *err);
int pg_channel_close(pg_owner *, pg_channel *, pg_close_report *report);
int pg_owner_close(pg_owner **, pg_close_report *report);
```

Outputs use caller-owned bounded storage; limits, channel quota and status lengths freeze at creation. Preflight output capacity before stateful GSS calls; ambiguous failures retire the channel. Internal name import/display/inquiry/buffer release belong to these operations. `exchange` cannot dispatch arbitrary GSS. `open` chooses only a frozen service slot; a new DN requires a separate authorized Generation.

## Choose object ownership, not ambient TLS

Attach a retained private domain to MIT name, credential and context records: [gssapiP_krb5.h:162–248][objects]. Names/credentials currently lack a context; established contexts already retain `k5_context`. The domain holds immutable profile/correlation data and does not own objects, avoiding reference cycles. Each name/credential instead owns a release context created before publication; no mutable teardown context is shared across objects. The outer owner owns their registry.

Synchronous TLS scopes could work only behind complete wrappers: stack-restore on every exit, reject mixed-owner reentry, retain profile data beyond scope, and never span `await`. They still leave object provenance implicit and release dependent on another initialization. Object attachment instead permits cross-thread sequential Drop after quiescence and checks mixed-owner arguments directly. One owner lock serializes every name/credential/context alias and destruction; lock ordering precedes MIT object locks. Separate owners may run concurrently. Callbacks cannot reenter that owner's mutable GSS state. Scheduling/thread affinity conveys no authority.

## Exact patch plan against pristine source

1. Replace the process-global setter with private explicit-domain constructors. `krb5_gss_init_context()` and generic ownerless factories fail closed in the controlled artifact; admitted constructors call an explicit-domain helper. Refactor [import_name.c:145][import] to accept its construction context, allow only exact realm-qualified principal import, and retain domain before fallible object initialization. A new controlled `import_name(domain, ...)` entry works before any credentials exist. Precreate its release context before attaching fallible resources. Host-based import performs resolver work at lines 149–164 and is excluded. Credential import currently routes through mechglue options ([krb5_gss_glue.c:120–150][credimport]); add an explicit-domain entry into the same MIT acquisition implementation, transferring its construction context into the published credential. Reject absent cache, password, keytabs, acceptor use, IAKERB and impersonation. Audit every initializer call site; exclude unsupported naming, serialization, store, localname and S4U interfaces from the controlled surface.
2. At [init_sec_context.c:894–973][init], derive domain from explicit credential/name, verify equality, create the context from that profile and retain domain through partial construction. Remove `kg_sync_ccache_name` here: [gssapi_krb5.c:213–228][sync] resets default-cache state even with explicit credentials. Reject default credentials, all OIDs except standard Kerberos, delegation and missing/expired exact service material. Keep `get_credentials` at [120–224][getcreds] strictly `KRB5_GC_CACHED`; reject S4U/IAKERB before branch entry. `kg_cred_resolve` must reject unresolved credentials before collection/default/client-keytab selection ([acquire_cred.c:982–1025][resolve]). No Worker KDC fallback.
3. Refactor [rel_cred.c:33–95][release] into a helper using the credential's retained release context. The current initialization failure returns before freeing anything. Likewise fix [rel_name.c:32–41][releasename]. Cleanup requires no fresh context/profile initialization and continues through all objects after individual errors; this alone does not prove every downstream free allocation-free. Context delete already uses its retained context ([delete_sec_context.c:49–94][delete]); include partial `kg_new_connection` cleanup at [672–683][partial]. Keep domain/profile/library alive through all frees. Disable thread-global error-message retention in the controlled artifact; capture bounded errors within the owning call, with numeric cleanup failures. Current [disp_status.c:79–100,129–146][errors] saves messages in thread-local state keyed by minor code, insufficient for owner isolation.
4. Require the immutable profile adapter's `copy`/`cleanup` to preserve independent immutable snapshot ownership. The first [implemented profile slice](../../spikes/hdfs-credential-kernel/profile/README.md) deep-copies bounded data and deliberately rejects iteration/write operations; it does not implement the GSS owner proposed here. Any iterator later required by the selected closed call graph needs its own bounded qualification. MIT [prof_init.c:254–302][copy] copies vtable data; [copy_ctx.c:107][copyctx] copies profiles again. A generic snapshot alone does not validate security policy, eliminate compiled defaults or bound downstream MIT allocations.

## Controlled artifact closes other loading paths

Static linking alone is insufficient. [g_initialize.c:475–534,1019–1021][mech] still reads mechanism files/globs and loads interposers. Compile out that discovery/update route; register only the standard Kerberos mechanism, removing legacy aliases and IAKERB registration ([gssapi_krb5.c:997–1080][registry]). Hide raw exports and reject unsupported dispatches. Inventory and allowlist built-ins; disable dynamic registration/loading in [plugin.c:116–118,352–375,481–498][plugins]. Separately close legacy locator-directory loading ([locate_kdc.c:401–406,456–465][locator]) and Worker KDC transport entry. `plugin_base_dir` has a compiled fallback ([init_ctx.c:272–280][plugindir]); choosing a harmless path is not closure. These are explicit source/artifact policies, not environment-variable tricks.

## Ordering and public qualification seams

Create publishes only after complete admission; failure unwinds locally. Unique explicit MEMORY caches never enter default selection. Close consumes the caller's owner lease; new raw-pointer aliases are forbidden. Close first blocks new calls, drains active leases, deletes contexts, releases credentials/names and their contexts, destroys original caches with the owner's exclusively held cache-management context, then releases that context/profile. MIT cache close and destroy differ ([cc_memory.c:242–288][memory]); count every duplicate. Expiry/revocation blocks subsequent admission without refresh. Close failures remain reported owning failures, never a fabricated zero. Host AS/TGS acquisition remains a separate module and qualification.

Future red/green qualification crosses the five operations: interleave two identities/profiles, mixed-owner IDs, thread migration, partial failures and Drop; mutate/remove original profile files; trap every ambient file/plugin/cache/KDC route including errors/cleanup; expire one owner while the other continues; inject allocation/release failures and surviving aliases. Red is cross-owner selection, fallback, leaked ownership or unbounded output; green requires exact identities plus actual drain/account evidence. No tests were added or run. Remaining unknowns: complete permitted call graph, callback/reentrancy behavior, allocation/zeroization coverage, hidden library state, artifact symbol closure, and production cancellation/accounting integration.

[objects]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/krb5/gssapiP_krb5.h#L162-L248
[import]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/krb5/import_name.c#L145-L164
[credimport]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/krb5/krb5_gss_glue.c#L120-L150
[init]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/krb5/init_sec_context.c#L894-L973
[sync]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/krb5/gssapi_krb5.c#L213-L228
[getcreds]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/krb5/init_sec_context.c#L120-L224
[resolve]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/krb5/acquire_cred.c#L982-L1025
[release]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/krb5/rel_cred.c#L33-L95
[releasename]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/krb5/rel_name.c#L32-L41
[delete]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/krb5/delete_sec_context.c#L49-L94
[partial]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/krb5/init_sec_context.c#L672-L683
[errors]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/krb5/disp_status.c#L79-L146
[copy]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/util/profile/prof_init.c#L254-L302
[copyctx]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/krb5/krb/copy_ctx.c#L107
[mech]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/mechglue/g_initialize.c#L475-L534
[registry]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/gssapi/krb5/gssapi_krb5.c#L997-L1080
[plugins]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/krb5/krb/plugin.c#L352-L375
[locator]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/krb5/os/locate_kdc.c#L401-L465
[plugindir]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/krb5/krb/init_ctx.c#L272-L280
[memory]: https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/krb5/ccache/cc_memory.c#L242-L288
