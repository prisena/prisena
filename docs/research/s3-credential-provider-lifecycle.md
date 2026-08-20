# S3 credential-provider lifecycle and trust boundary

Date: 2026-08-14

> **Post-research decision:** [#132's Resolution](https://github.com/prisena/prisena/issues/132#issuecomment-5290848058)
> accepts exactly four V1 Sources: macOS Keychain static, environment-only AWS
> key fields, one named Shared Static Profile, and anonymous. V1 resolves a
> fresh non-refreshing Credential Generation for each Connection Check or new
> Access Lease; it does not share a periodically refreshed provider cache or
> watch environment/profile changes. The refresh discussion below remains
> library evidence and a boundary for a future explicitly refreshable Source,
> not the V1 lifecycle. Connection Check proves local construction only and
> performs no network request.

## Recommendation

Do not expose Apache Reqsign's `DefaultCredentialProvider` as one opaque
"default credentials" choice in the first Connection slice. It is a broad,
ordered fallback chain that may read user files, contact SSO/STS/container/EC2
endpoints, and execute a configured process. More importantly, the chain
suppresses each provider error and continues, so an expired SSO login or a
failed credential helper can fall through to an unexpected metadata request.

Keep `object_store 0.13.2` as the one S3 data plane and signer. If Prisena adds
Reqsign, use only its source-specific AWS credential providers behind one
Prisena-owned `object_store::CredentialProvider` adapter. Construct exactly one
provider for the Credential Source selected by the user, inject it with
`AmazonS3Builder::with_credentials`, and reuse that same adapter for
`ListBuckets`. Do not use Reqsign's S3 signer or its default HTTP adapter.

For the macOS-first V1, the defensible source set is:

1. `macosKeychainStatic`, already selected by the Connection persistence
   decision;
2. an explicit anonymous/no-signing source if public S3-compatible access is a
   product requirement;
3. optionally `awsEnvironment`, restricted to access key, secret key, and
   session token; and
4. optionally `awsSharedStaticProfile { profileName }`, whose name deliberately
   says that it reads only static key fields from the shared files.

Defer a broad ambient chain, SSO, `credential_process`, web identity, ECS, and
IMDS until each is a separately selected Credential Source with its own UI
disclosure, endpoint policy, timeout/cancellation gate, and tests. In
particular, do not describe Reqsign's current profile support as full AWS
profile compatibility: it does not resolve `source_profile`/`role_arn`, and its
SSO provider implements the legacy inline SSO layout rather than the current
`sso_session` layout.

This recommendation is an architectural conclusion from the proven facts
below, not a statement that the deferred providers are unusable.

## Dependency fact check

### Implementation update — 2026-08-16

The dormant `ConnectionAuthority` implementation now directly pins
`reqsign-aws-core 3.1.0` and upgrades the shared `reqsign-core` lock to `3.3.0`.
It invokes only `EnvCredentialProvider` or `ProfileCredentialProvider` for the
matching explicit V1 Source, with Prisena-owned bounded environment/file
capabilities. It does not add `reqsign-aws-v4`, a Reqsign HTTP adapter, a
Reqsign command adapter, or the default provider chain. Focused
`prisena-core --all-targets --locked` tests and Clippy with warnings denied pass
for this dependency cohort. Network signing and transport remain unimplemented.

### Baseline when this research was performed

Before that implementation, the repository locked:

- `object_store 0.13.2`, with only its filesystem-side features active;
- `reqsign-core 3.2.1`, `reqsign-aliyun-oss 3.1.3`, and
  `reqsign-file-read-tokio 3.0.4`, all arriving through Paimon's default
  OpenDAL OSS support; and
- no `reqsign-aws-core`, `reqsign-aws-v4`,
  `reqsign-command-execute-tokio`, or `reqsign-http-send-reqwest` package.

See the repository's [`object_store` lock entry](../../Cargo.lock#L4016-L4040),
[OpenDAL packages](../../Cargo.lock#L4048-L4117), and
[Reqsign packages](../../Cargo.lock#L5109-L5156). `cargo tree --locked --offline
-e features` confirms that `object_store` has `fs`, `tokio`, and `walkdir`, not
`aws`/`cloud`, while the locked `reqsign-core` is used only by OpenDAL/OSS.

At that baseline, Reqsign AWS support was **not** an already selected runtime
capability. Cached crate source from an earlier disposable probe was not
lockfile evidence.

### What the disposable probe actually selects

An offline disposable resolution with exact `object_store = 0.13.2` and
`reqsign-aws-v4 = 3.2.0` selected this cohort:

| package | resolved version |
| --- | --- |
| `reqsign-aws-v4` | 3.2.0 |
| `reqsign-aws-core` | 3.1.0 |
| `reqsign-core` | 3.3.0 |
| `reqsign-command-execute-tokio` | 3.0.5, only if explicitly added |
| `reqsign-file-read-tokio` | 3.0.5, only if explicitly added |
| `reqsign-http-send-reqwest` | 4.0.5, only if explicitly added |

Pinning `reqsign-core = 3.2.1` alongside `reqsign-aws-v4 = 3.2.0` fails
resolution because that AWS V4 release requires `reqsign-core ^3.3.0`. The
published crate manifests at immutable source commit
[`a8a8d439`](https://github.com/apache/opendal-reqsign/tree/a8a8d43955b7ea3f231fbaff00db6767c26f5274)
show the same dependency cohort. Therefore “Reqsign 3.2” is not a single common
version: it means AWS V4 3.2.0, AWS Core 3.1.0, and Core 3.3.0.

Because `object_store` owns SigV4, Prisena does not need
`reqsign-aws-v4` merely to load credentials. The narrow dependency candidate is
`reqsign-aws-core 3.1.0` plus the now-required `reqsign-core 3.3.0`. That still
changes the existing Reqsign core lock and must pass the complete locked
workspace gate. A second offline disposable probe compiled a minimal adapter
from `reqsign_aws_core::StaticCredentialProvider` to
`object_store::CredentialProvider<Credential = AwsCredential>` using only that
narrow cohort; no Reqsign request signer or HTTP adapter was required.

`object_store`'s AWS feature uses `reqwest 0.12` and `quick-xml 0.39`; the
published Reqsign HTTP adapter uses `reqwest 0.13`. The disposable probe
contains both reqwest lines and both XML lines. A Reqsign HTTP adapter therefore
cannot share the exact `reqwest::Client` used by `object_store`. A small
Prisena-owned implementation of Reqsign's public `HttpSend` trait over the
policy-controlled reqwest 0.12 client avoids a second transport and is the
recommended seam. The relevant dependency declarations are in
[`object_store 0.13.2`'s manifest](https://github.com/apache/arrow-rs-object-store/blob/v0.13.2/Cargo.toml#L45-L83)
and Reqsign's
[`reqwest` adapter](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/context/http-send-reqwest/src/lib.rs).

## What `object_store 0.13.2` does by itself

`object_store` publishes the small async `CredentialProvider` interface and
accepts an explicit `AwsCredentialProvider`; `AmazonS3::credentials()` also
returns the provider for reuse. See
[`CredentialProvider`](https://github.com/apache/arrow-rs-object-store/blob/v0.13.2/src/client/mod.rs#L903-L925),
[`with_credentials`](https://github.com/apache/arrow-rs-object-store/blob/v0.13.2/src/aws/builder.rs#L873-L878),
and
[`AmazonS3::credentials`](https://github.com/apache/arrow-rs-object-store/blob/v0.13.2/src/aws/mod.rs#L93-L98).
These APIs are sufficient for a Prisena adapter that returns an
`object_store::aws::AwsCredential` without giving Reqsign ownership of request
signing.

Two defaults are unsafe to leave implicit in the Connection module:

- `AmazonS3Builder::new()` does not read shared profiles. If it receives no
  explicit provider, no static keys, no web-identity pair, and no container
  URI, `build()` selects the instance-metadata provider. See the exact
  [selection ladder](https://github.com/apache/arrow-rs-object-store/blob/v0.13.2/src/aws/builder.rs#L1088-L1181).
- `AmazonS3Builder::from_env()` evaluates every recognized `AWS_*` setting, not
  just credential fields. That includes endpoint, region, HTTP allowance, and
  other transport behavior, which would let ambient process state override the
  durable Connection security policy. See
  [`from_env`](https://github.com/apache/arrow-rs-object-store/blob/v0.13.2/src/aws/builder.rs#L557-L599).

Therefore every Prisena S3 store must use `AmazonS3Builder::new()`, set endpoint
and transport fields from the validated Connection Revision, and inject either
the exact selected provider or an explicit no-signing policy. It must never
fall through to builder-selected IMDS.

## Reqsign capabilities are explicitly injected

Reqsign's `Context::new()` contains no-op environment, file, HTTP, and command
implementations. The caller separately enables each capability with
`with_env`, `with_file_read`, `with_http_send`, and `with_command_execute`; an
unconfigured capability returns empty values or an error. See the
[`Context` contract](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/core/src/context.rs#L26-L114)
and its
[`Noop*` implementations](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/core/src/context.rs#L386-L450).

This is a useful trust-boundary primitive, but it is not by itself a source
policy. The default provider chain catches every provider error, logs it, and
continues to the next provider; when every source fails, it returns `Ok(None)`.
See
[`ProvideCredentialChain`](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/core/src/api.rs#L469-L503).
For example, omitting command execution makes the process slot fail, but the
chain then moves on to ECS and IMDS. Prisena should remove unused slots as well
as omit their capabilities.

## Exact default-chain lifecycle

Reqsign AWS Core 3.1.0 documents and builds this order:

1. environment;
2. shared profile files;
3. SSO;
4. web identity;
5. external process;
6. ECS/container credentials; and
7. EC2 IMDSv2.

The builder has a hard `no_*` method for every slot. Its `with_profile(name)`
changes only the shared-profile, SSO, and process slots; environment remains
first, and web identity/ECS/IMDS remain ambient. See the
[`DefaultCredentialProvider` source](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/services/aws-core/src/provide_credential/default.rs#L27-L40),
[`with_profile`](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/services/aws-core/src/provide_credential/default.rs#L123-L151),
and
[`no_*`/build methods](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/services/aws-core/src/provide_credential/default.rs#L153-L280).

| order/source | exact inputs | file/network/process side effects | expiration and refresh evidence | prompt behavior | hard disable |
| --- | --- | --- | --- | --- | --- |
| 1. Environment | `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, optional `AWS_SESSION_TOKEN`; both key fields must exist | Reads the injected environment map only | Returns no expiration, even when a session token exists | None | `no_env()` or omit the env capability |
| 2. Shared static profile | explicit profile, else `AWS_PROFILE`, else `default`; explicit paths, else `AWS_SHARED_CREDENTIALS_FILE`/`AWS_CONFIG_FILE`, else `~/.aws/credentials` then `~/.aws/config` | Reads the credentials file first, then config; no network/process | Returns no expiration; reads only key, secret, optional token | None | `no_profile()` or omit file/env capabilities |
| 3. SSO | same profile precedence; inline `sso_account_id`, `sso_region`, `sso_role_name`, `sso_start_url`; cache at `~/.aws/sso/cache/<sha1(start-url)>.json` | Reads config and cached token, then GETs the SSO portal role-credential endpoint | Rejects an expired cached access token; returned role credentials carry expiration | Reqsign does not log in or prompt; it asks the user to run `aws sso login` | `no_sso()` or omit file/HTTP capabilities |
| 4. Web identity | explicit values or `AWS_ROLE_ARN`, `AWS_WEB_IDENTITY_TOKEN_FILE`, optional `AWS_ROLE_SESSION_NAME`, `AWS_REGION`, `AWS_STS_REGIONAL_ENDPOINTS` | Reads the token file and sends an HTTPS STS `AssumeRoleWithWebIdentity` request | STS response expiration is retained | None | `no_web_identity()` or omit file/HTTP capabilities |
| 5. Process | explicit command or `credential_process` from the selected `~/.aws/config` profile | Reads config and executes the parsed program directly; stdout/stderr are captured | Optional output `Expiration` is parsed; missing/invalid expiration becomes non-expiring | Reqsign itself has no prompt, but the arbitrary helper can prompt, open UI, or make network requests | `no_process()` and omit command execution |
| 6. ECS/container | explicit endpoint/relative URI/auth token/file or `AWS_CONTAINER_CREDENTIALS_*` and `ECS_CONTAINER_METADATA_URI` | May read an auth-token file and sends GET to the selected full or metadata URI | Response expiration is retained | None | `no_ecs()` or omit file/HTTP capabilities |
| 7. IMDSv2 | explicit endpoint, else `AWS_EC2_METADATA_SERVICE_ENDPOINT`, else `http://169.254.169.254`; `AWS_EC2_METADATA_DISABLED=true` is a soft off switch | PUTs an IMDSv2 token, GETs the role name, then GETs credentials | Credential expiration is retained; IMDS token is cached until ten minutes before its six-hour TTL | None | `no_imds()`; this is stronger than relying on the environment switch |

Primary implementations:

- [environment](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/services/aws-core/src/provide_credential/env.rs#L21-L54);
- [shared static profile](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/services/aws-core/src/provide_credential/profile.rs#L29-L229);
- [SSO](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/services/aws-core/src/provide_credential/sso.rs#L34-L360);
- [web identity](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/services/aws-core/src/provide_credential/assume_role_with_web_identity.rs#L116-L257);
- [process](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/services/aws-core/src/provide_credential/process.rs#L27-L220);
- [ECS](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/services/aws-core/src/provide_credential/ecs.rs#L31-L309); and
- [IMDSv2](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/services/aws-core/src/provide_credential/imds.rs#L28-L250).

## Profile compatibility is narrower than the name suggests

The following are proven limitations of this cohort:

- `ProfileCredentialProvider` looks only for `aws_access_key_id`,
  `aws_secret_access_key`, and optional `aws_session_token`. It does not parse
  `credential_process`, SSO settings, `role_arn`, `source_profile`, or
  `credential_source`; those are not one compositional profile resolver.
- A credentials-file profile wins over the config-file profile with the same
  name, matching the basic AWS file precedence, but credentials are returned
  with no expiration metadata.
- `credential_process` and legacy SSO are separate chain slots that independently
  reopen `~/.aws/config` for the same selected profile.
- The SSO source declares `sso_session` only as an unused constant. It requires
  `sso_region` and `sso_start_url` directly in the profile and hashes the start
  URL to find the cache file. It neither resolves a `[sso-session name]` section
  nor refreshes an SSO access token. AWS's current recommended layout instead
  links a profile to a separate `sso-session` section and supports refresh over
  the extended session. See AWS's official
  [IAM Identity Center credential-provider contract](https://docs.aws.amazon.com/sdkref/latest/guide/feature-sso-credentials.html).
- Reqsign has an explicit `AssumeRoleCredentialProvider`, but it is not built
  from `role_arn`/`source_profile` by the profile or default provider. AWS
  defines those as shared-profile settings in its
  [Assume Role provider](https://docs.aws.amazon.com/sdkref/latest/guide/feature-assume-role-credentials.html).

Therefore a UI label such as “AWS named profile” would promise more than this
implementation delivers. “Shared static profile” is the honest source kind.
SSO and process, if later accepted, need their own kinds and status/error UX.

## Expiration, caching, and refresh

Reqsign's AWS `Credential` retains an optional absolute expiration. Its
`is_valid()` refresh threshold is two minutes: a credential with 120 seconds or
less remaining is no longer cache-fresh, while `is_valid_at(timestamp)` checks
exact usability. See
[`Credential`](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/services/aws-core/src/credential.rs#L23-L60).

The individual providers do not cache returned credentials. Reqsign's `Signer`
owns a private credential cache and reloads once the credential is no longer
fresh; a provider error is returned, with no fallback to the prior cached
credential. See the
[`Signer` refresh path](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/core/src/signer.rs#L100-L151).
That cache cannot be reused by `object_store`, because `Signer` exposes signing,
not a credential getter.

If a future Source permits shared automatic refresh, its
`object_store::CredentialProvider` adapter must therefore own:

- the original Reqsign credential, so expiration is not lost when it is mapped
  to `AwsCredential`;
- single-flight refresh per Credential Binding;
- the two-minute proactive refresh boundary, or another explicitly decided
  boundary;
- a terminal distinction between source absent, source misconfigured, source
  denied, refresh failed, and expired; and
- cache invalidation when a Credential Binding is revoked or replaced.

Environment and shared-file credentials carry no expiration. If the adapter
caches them indefinitely, rotation in the environment or files is invisible;
if it calls the provider for every S3 request, it repeatedly reads ambient
state and files. This cohort supplies no middle policy. A bounded re-resolution
TTL or an explicit “Reload credentials” operation is therefore a Prisena
decision, not library behavior. Any refresh stays within the same Credential
Binding and Connection Revision; changing the selected source configuration
creates a new Binding/Revision.

#132 resolves V1 without that shared cache: each Check or newly acquired Lease
resolves an independent Generation, and a lease never observes later
environment/profile changes. Automatic refresh remains a future Source design.

## Timeout and cancellation audit

### Proven library surface

- `ProvideCredential`, `FileRead`, `HttpSend`, and `CommandExecute` accept no
  cancellation token or deadline. Their async futures can be dropped, but the
  traits make no stronger cancellation guarantee.
- `reqsign-http-send-reqwest` accepts a caller-built reqwest client, so connect
  and request timeouts can be configured there. Its implementation buffers the
  complete response body and adds no response-byte ceiling. See the
  [HTTP adapter](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/context/http-send-reqwest/src/lib.rs#L88-L139).
- `reqsign-file-read-tokio` calls `tokio::fs::read`, reading the complete file
  with no size or path policy. See the
  [file adapter](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/context/file-read-tokio/src/lib.rs#L57-L69).
- `reqsign-command-execute-tokio` runs `tokio::process::Command::output()` with
  piped stdout/stderr, but configures no timeout, output ceiling,
  `kill_on_drop(true)`, or null stdin. See the
  [command adapter](https://github.com/apache/opendal-reqsign/blob/a8a8d43955b7ea3f231fbaff00db6767c26f5274/context/command-execute-tokio/src/lib.rs#L88-L115).
  Tokio documents that a child continues after its handle is dropped unless
  `kill_on_drop` is enabled. See
  [`tokio::process::Command`](https://docs.rs/tokio/latest/tokio/process/struct.Command.html#method.kill_on_drop).

### Architectural inference

An outer `tokio::time::timeout` is sufficient to stop waiting for a normal
reqwest request, but is not a complete process-cancellation contract for the
published command adapter. Prisena would need a custom `CommandExecute` that
sets null stdin, bounded stdout/stderr, `kill_on_drop(true)`, a process-group
kill policy, and a deadline. Even then, a helper may have already created
children or external side effects.

Likewise, a safe HTTP adapter must enforce the Connection's endpoint allowlist,
TLS/redirect policy, connect/request deadlines, and response-size caps for
SSO/STS/container/IMDS requests. A safe file adapter must restrict accepted
paths by the selected source and cap bytes before parsing. None of those gates
comes from Reqsign's default adapters.

## Process and prompt behavior

Reqsign never performs an interactive SSO login. Its SSO provider uses a valid
cached token or returns an error instructing the user to run `aws sso login`.
Environment, file, web-identity, ECS, and IMDS providers have no prompt path.

`credential_process` is different: Reqsign launches an arbitrary configured
program. The provider uses `split_whitespace`, so it does not honor the quoted
argument grammar shown in AWS's standard contract. The published Tokio adapter
also leaves stdin inherited, which permits a helper to wait for terminal input;
the helper can independently open a browser/UI or perform network access.
Reqsign has no way to declare or constrain those helper effects. AWS itself
warns that process stderr can be captured and logged and therefore must not
contain secrets; see the official
[Process credential provider](https://docs.aws.amazon.com/sdkref/latest/guide/feature-process-credentials.html).

This is why process credentials are not just another file-backed source. They
introduce native program execution and require a separate product/security
decision.

## Secret and endpoint hazards

### Proven

- Reqsign's `Credential` implements redacted `Debug`, including the access-key
  ID, secret key, and session token.
- The default chain logs each provider with `Debug` and logs provider errors at
  warning level before continuing.
- `ProcessCredentialProvider` derives `Debug` over its optional full command
  and logs the command before execution. A command containing a sensitive
  argument can therefore enter logs.
- A failed process includes captured stderr in the error. A misbehaving helper
  can therefore leak secrets into logs/errors.
- `ECSCredentialProvider` derives `Debug` over an explicitly configured
  `auth_token` field, and it accepts a full URI or metadata-URI override.
- SSO accepts `AWS_SSO_ENDPOINT`; ECS accepts arbitrary full-URI/metadata
  overrides; IMDS accepts an endpoint override. The provider source performs no
  Prisena host allowlist validation. AWS documents the ambient container inputs
  in its official
  [Container credential provider](https://docs.aws.amazon.com/sdkref/latest/guide/feature-container-credentials.html).
- Web identity puts the identity token in the STS request query string. Its
  explicit error context omits the token, but the request URI itself contains
  it.

### Inference requiring adversarial tests

Debug formatting of a nested HTTP error may preserve a request URL. Therefore
the web-identity query token could reach an error or trace through the injected
HTTP implementation even though Reqsign's own context omits it. SSO and ECS
bearer headers need the same redaction test. Prisena must treat “library uses a
redacted credential type” as insufficient proof that every transport error is
secret-free.

Use source-specific wrappers with custom `Debug`, sanitize all provider errors
before they cross the Connection module, and never return provider names,
paths, commands, endpoints with query data, raw response bodies, access-key IDs,
or tokens to the WebView. Bucket/object operations receive only normalized
availability and access-error categories.

## Recommended lifecycle contract

1. Persist only `CredentialBindingId`, source kind, and non-secret source
   selectors such as a profile name. A Keychain static binding retains its
   secret only in Keychain as already decided.
2. Restore Connections and Mounted Roots without resolving credentials, reading
   profiles, contacting the network, or executing a process.
3. Resolve lazily only for an explicit Connection Check, Bucket Discovery,
   Mounted Root Check, target open, preview, or query operation.
4. Resolve the exact selected source. Do not silently fall through to another
   source when it is absent, expired, denied, or misconfigured.
5. Bind each completion to the exact Connection Revision and operation
   generation. Drop stale completions and zeroize/drop native credential values
   as soon as their binding/cache lifetime ends.
6. Give each source an explicit effect declaration: environment read, file
   read, network destinations, or process execution. The UI should never call a
   network/process-capable source merely to render settings.
7. Share one Prisena-owned credential adapter and one policy-controlled HTTP
   client between bucket-bound `object_store` instances and `ListBuckets`.
8. Revocation prevents new resolution and refresh immediately. An in-flight
   refresh may complete in native code, but its result must fail the binding
   generation check and never enter the cache.

## Historical fog and deferred dynamic sources

The first two questions below were resolved for V1 by #132 as described at the
top of this note. The remaining items stay deferred and must not be inferred
from the four accepted Sources.

- **Resolved for V1:** environment-only and Shared Static Profile are accepted
  beside Keychain static and anonymous; no Source falls back to another.
- **Resolved for V1:** a live lease does not watch environment/shared-file
  changes; each Check or new lease resolves a fresh independent Generation.
- Whether a future SSO source should wait for Reqsign to support the modern
  `sso_session`/refresh model or use another first-party-compatible provider.
- Whether any credential-process feature is acceptable in a macOS application,
  and if so, its executable authorization, sandbox, process-group, output,
  timeout, UI, and logging contract.
- Exact allowlists for SSO, STS, ECS, and IMDS endpoints and whether compatible
  non-AWS identity endpoints are ever allowed.
- Fault behavior when refresh fails while an older credential remains exactly
  valid but is inside the proactive refresh window.
- Memory zeroization guarantees across Reqsign `String` clones,
  `object_store::AwsCredential`, request headers, and the native HTTP stack.
- License/advisory review for the now-selected narrow Reqsign AWS Core cohort;
  the exact `3.2.1` to `3.3.0` lock transition and focused locked verification
  are complete.

Those deferred questions add no hidden fallback to V1. Environment-only and
the exact named shared static profile now have bounded, source-specific runtime
implementations; `macosKeychainStatic` remains the only credential-bearing
source whose persistence boundary is specified but whose concrete runtime
adapter is still pending.
