# Silo integration and shipping-exclusion evidence

Status: research evidence for issue #139; not an implementation or shipping
claim.

## Question

What can a pinned PGSTY Silo service prove for Prisena's first direct,
read-only S3-compatible slice, what must remain deterministic protocol testing,
and how can the final macOS application prove that the test service and its
materials were not shipped?

## Sources and immutable pin

Primary sources inspected on 2026-08-15:

- [Silo release `RELEASE.2026-08-06T00-00-00Z`](https://github.com/pgsty/silo/releases/tag/RELEASE.2026-08-06T00-00-00Z)
- [release source at commit `3be10fcc1a44f6620ded0bd303461f9d688cca23`](https://github.com/pgsty/silo/tree/3be10fcc1a44f6620ded0bd303461f9d688cca23)
- [successful Docker publication run](https://github.com/pgsty/silo/actions/runs/31111910897)
- [classic release Dockerfile](https://github.com/pgsty/silo/blob/3be10fcc1a44f6620ded0bd303461f9d688cca23/Dockerfile.goreleaser)
- [release Docker workflow](https://github.com/pgsty/silo/blob/3be10fcc1a44f6620ded0bd303461f9d688cca23/.github/workflows/docker-release.yml)
- [release README and verification instructions](https://github.com/pgsty/silo/blob/3be10fcc1a44f6620ded0bd303461f9d688cca23/README.md)
- [release license](https://github.com/pgsty/silo/blob/3be10fcc1a44f6620ded0bd303461f9d688cca23/LICENSE)
- [release `ListBuckets` handler](https://github.com/pgsty/silo/blob/3be10fcc1a44f6620ded0bd303461f9d688cca23/cmd/bucket-handlers.go#L301-L410)
- [AWS `ListBuckets`](https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListBuckets.html)
- [Apple bundle structure](https://developer.apple.com/library/archive/documentation/CoreFoundation/Conceptual/CFBundles/BundleTypes/BundleTypes.html)
- [Tauri bundle configuration](https://v2.tauri.app/reference/config/#bundleconfig)

The release tag resolves directly to the source commit above. The publication
run completed successfully at that same commit. The selected cross-platform
runtime pin is:

```text
release tag: RELEASE.2026-08-06T00-00-00Z
source commit: 3be10fcc1a44f6620ded0bd303461f9d688cca23
classic multi-architecture OCI index:
  docker.io/pgsty/silo@sha256:29a498b24669cae1fed11c1a2fb2b3d73c68829a0a9c0b14e71b386671d38fac
linux/amd64 runtime child manifest:
  sha256:da1284931914c3de5fc8e8ad0c43b88e4eb930d20064b36867daba4dfd546a00
linux/arm64 runtime child manifest:
  sha256:2c00469c7b3b9537115727c059873869ec6d82b15fcabf8c75ff9961ae89161f
```

The architecture build outputs named by the publication workflow are
provenance/SBOM subjects and are not the runtime child manifests referenced by
the final multi-architecture index. A gate must not substitute one kind for the
other. The multi-architecture digest is the normative run reference; the
runtime child digest is checked after platform resolution.

The image is maintained and published by the Silo project, but it is not a
Docker Library “Official Image.” The release tag itself is not a signed Git
tag. The project instead documents digest verification and GitHub artifact/
container attestations. CI should therefore verify the exact digest with:

```text
gh attestation verify \
  oci://index.docker.io/pgsty/silo@sha256:29a498b24669cae1fed11c1a2fb2b3d73c68829a0a9c0b14e71b386671d38fac \
  --repo pgsty/silo
```

The classic image contains `/usr/bin/silo`, the release-pinned `mcli` client,
an `mc` compatibility symlink, CA certificates, the normal entrypoint, and
license/notice files. Its OCI revision label is the pinned source commit. The
source and image label describe the license as `AGPL-3.0-or-later`; GitHub's
repository metadata reports `AGPL-3.0`. Silo remains a separate external
program and is not linked, embedded, or redistributed by Prisena.

The classic image is preferable to the distroless pilot for this test gate:
the bundled, release-pinned client can provision test users, policies, buckets,
and fixture objects through public service behavior without adding a second
floating client image or editing the server's private data directory.

## What the pinned service can prove

Used only as a black-box external process, this pin can provide end-to-end
evidence for the compatible subset it actually implements:

- signed static-key requests and explicitly anonymous object reads where the
  configured bucket policy admits them;
- an explicit cleartext custom endpoint and path-style addressing;
- bucket/object provisioning and bounded object listing;
- range-native standalone Parquet inspection, Preview, Page Detail, retained
  Stored payload, and read-only DataFusion queries;
- Paimon fixture opens and queries through Prisena's proposed injected,
  contained, read-only access boundary; and
- explicit endpoint-unavailable behavior across a bounded service stop and
  restart.

The service must be observed only through its public S3/Admin behavior. Its
database, internal logs, and private data layout are not evidence of a client
request or authorization outcome. Prisena's own request ledger remains the
authority for request counts, range use, cache behavior, and absence of a
full-object fallback.

## `ListBuckets` boundary at the pin

The release handler routes service-root `GET /` to `ListBucketsHandler`, but
the handler does not read AWS's newer `max-buckets`, `continuation-token`,
`prefix`, or `bucket-region` parameters. It obtains the complete internal
bucket list and emits the legacy Owner/Buckets response without a continuation
token or per-bucket region.

When the caller lacks account-wide `ListAllMyBuckets`, this implementation may
filter the response to buckets for which the principal has `ListBucket` or
`GetBucketLocation`; it returns access denied only when that filtered set is
empty. Anonymous callers are rejected for `ListBuckets`.

Consequences:

- Silo is useful for Prisena's bounded legacy-response snapshot followed by
  local filter and UI paging with no later network request.
- A filtered response must not be mislabeled as complete AWS account inventory.
- Permission denied or filtered visibility must leave manual bucket/prefix
  Mount available; Root Check is a distinct bucket-scoped observation.
- Injected independent XML fixtures, not Silo, must prove AWS continuation,
  `BucketRegion`, regional endpoint matching, cyclic/oversized tokens,
  malformed XML, and response-budget failures.

## What Silo does not prove

A passing Silo job is not evidence for:

- complete S3 compatibility or every compatible provider;
- AWS IAM, account inventory, service quotas, regional endpoint enforcement,
  continuation pagination, or `BucketRegion` semantics;
- AWS object-version retention, null versions, delete markers, or the complete
  Version ID lifecycle;
- a provider honoring every `If-Match` conditional range and returning all
  identity headers Prisena requires;
- AWS TLS, certificate-chain, redirect, or signing behavior;
- environment/profile credential mutation, declared temporary-credential
  expiry, Keychain locking, or macOS native secure handoff; or
- malicious ignored conditions, same-observation replacement, malformed/
  oversized bodies, deterministic retry timing, cache races, or every Paimon
  containment adversary.

Those are required deterministic tests at the external HTTP seam, with fake
monotonic time and seeded jitter where needed. A small optional real-AWS smoke
may add provider evidence but cannot replace deterministic or Silo gates.

## Hermetic integration lifecycle

The integration controller should:

1. create one unique temporary root outside the repository and release output;
2. generate per-run credentials, register exact values with CI masking before
   use, avoid shell tracing, and pass them only inside the test boundary;
3. verify the exact multi-architecture digest, attestation, platform child,
   version/revision/source labels, and fail without a fallback;
4. start one exact-name, exact-label container on loopback with an automatically
   assigned host port and no repository/release-output mount;
5. poll a bounded readiness check for at most 60 seconds;
6. provision only through the bundled pinned client and public service APIs;
7. execute black-box `Workbench` scenarios through the explicit endpoint; and
8. unconditionally stop/remove only the run's labeled resources, erase its
   exact temporary files, and verify that no matching process/container/
   network/data path remains.

Do not run broad Docker cleanup. A shared developer runner may retain the
immutable image as a cache; optional cleanup may remove only the verified
digest after proving no container uses it. Never upload raw server logs,
credential/config files, data directories, image archives, or fixture data.
Failure diagnostics are bounded, redacted, and scanned for generated secret
sentinels.

This job is required for remote-access changes and release candidates, but
ordinary Rust/TypeScript unit tests neither require nor start Silo. Failure to
obtain or verify the exact service is a required-job failure, not a skip or a
reason to use another server.

## Shipping-exclusion gate

“Tests do not enter the final delivery” is an artifact property, not a source
layout convention. Build the candidate in a separate clean macOS job which is
never given Docker/Silo, its cache, integration credentials, integration
workspace, or fixture data. Inspect the exact `.app` and every archive,
installer, notarization input, and notarized/stapled output that will be
delivered.

The gate uses a positive inventory first:

- enumerate all bundle/archive members, file types, sizes, executable/Mach-O
  files, frameworks, resources, and resolved symlink targets;
- compare executables and resources with the reviewed Tauri allowlist;
- require no configured Tauri sidecar/external binary and no unexpected normal
  or build dependency edge; and
- validate signatures, then hash the exact audited bytes and re-audit any
  notarization/stapling output whose bytes differ.

It also rejects Silo/mcli/mc server-client binaries, Docker/OCI layers or
manifests, Compose/container configuration, integration controllers, test
binaries, `test-data`, fixtures/XML, coverage/JUnit/log outputs, temporary
service data/config, `.env` or credential/profile files, Keychain-test
namespaces, CI scripts, and research notes. Scan names and bytes for the exact
release/source/image pins, generated credential sentinels, test endpoints and
fixture markers. Use exact markers rather than a generic word such as `silo`,
which can occur innocently in compiled text.

The current Tauri configuration intentionally lists its application resources;
it must remain an allowlist rather than a glob over repository/test paths.
Unreadable archives, unknown executables/resources, a marker match, audit-tool
failure, or a hash mismatch is a shipping failure. Test source may remain in
the repository under test-only paths; it must not be a Tauri resource, normal
application dependency, or release input.

## Decision consequence

Use the pinned classic Silo image only as an opt-in local and required CI
external service for its measured compatible subset. Keep exact AWS/protocol,
revision, containment, retry, budget, and adversarial behavior in deterministic
tests. Keep Browser Mock evidence presentation-only and native macOS/WKWebView
acceptance separate. Make final artifact inventory and exclusion a blocking
release gate. This research adds no production Silo dependency or remote
implementation.
