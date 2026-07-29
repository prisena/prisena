# Security Policy

## Supported versions

Prisena has no supported production release.

| Version | Status |
| --- | --- |
| `main` / `0.1.x` | Experimental development prototype; best-effort fixes only |

This policy documents the current trust model and known limitations. It is not
a security guarantee.

## Trust model

The current application is designed for one trusted local macOS user inspecting
one local Parquet file. It has no remote source, authentication, authorization,
multi-user isolation, server, telemetry, or update channel.

The native process is trusted to:

- open the file selected through the macOS/Tauri picker;
- read Parquet metadata and query data from that file;
- execute read-only DataFusion SQL;
- return JSON metadata and summaries to the local WebView, with explicit item
  and cell limits on selected collections.

The WebView is not trusted with arbitrary filesystem paths or complete Arrow
buffers. Its Tauri capability grants the default core permissions and the open
dialog only.

## Existing controls

- The native picker is the only interface that introduces a file path.
- The selected path is canonicalized and must identify a regular file.
- DataFusion `SQLOptions` rejects DDL, DML, and non-query statements.
- Metadata and query commands reject a file when its observed size or
  modification time differs from the opening snapshot.
- Result rows, batch descriptors, metadata pages, and cell strings have count
  or length limits before crossing the Tauri interface.
- The application has no deliberate network or shell/process interface.
- Generated and secret-bearing paths are excluded from Git.

These controls reduce accidental capability. They do not make the application
a sandbox for hostile files or hostile SQL.

## Known limitations

- Tauri Content Security Policy is currently disabled with `csp: null`.
- The app is not packaged, code-signed, notarized, sandbox-entitled, or updated
  through a trusted channel.
- Query execution has no cancellation, timeout, memory limit, disk limit, or
  scan-byte budget. Count-limited WebView collections do not imply bounded
  native work.
- IPC responses have no total-byte ceiling. Complete schema/plan text,
  metadata strings, SQL, and result column count can still produce a large
  payload despite the collection and cell limits above.
- The query mutex serializes execution; additional calls may wait rather than
  being rejected.
- A malformed or adversarial Parquet file still exercises the Rust Parquet and
  DataFusion dependency stack.
- The source revision guard is based on path, size, and modification time. It
  is not a cryptographic integrity check and can miss a same-size replacement
  with the same timestamp.
- Non-null query values are formatted to strings before transport. The preview
  is for inspection, not lossless export.
- Browser development mode uses mock data and provides no native security
  evidence.
- Dependency installation and the first Rust build may access package
  registries even though the running application has no intended network path.
- The provisional application identifier is not tied to a verified domain or
  signing identity. It must be reviewed before distribution.

## Safe use

- Run the prototype as a normal, unprivileged user.
- Prefer copies of valuable Parquet files while the revision and failure model
  is still experimental.
- Do not open untrusted files on a sensitive workstation.
- Do not execute untrusted or unexpectedly expensive SQL.
- Monitor disk and memory use for large files or full scans.
- Do not expose the development WebView or Tauri commands to remote content.
- Do not redistribute a development binary as a trusted application.

## Reporting a vulnerability

There is no public vulnerability-reporting address or remote issue tracker
configured for this local repository. Report suspected vulnerabilities
privately to the repository owner through the existing internal communication
channel. Do not place credentials, private data, exploit code, or an unpatched
vulnerability in a public issue.

Before any public release, this section must be updated with a monitored private
contact, expected acknowledgement time, supported versions, and disclosure
process.

## Security gates before distribution

At minimum, a distributable build requires explicit decisions and verification
for:

- application identity, ownership, and license;
- a restrictive CSP and audited Tauri capabilities;
- query cancellation and enforceable resource budgets;
- dependency and supply-chain scanning;
- hostile/corrupt Parquet tests and fuzzing strategy;
- `.app` bundling, entitlements, signing, notarization, and update integrity;
- a private vulnerability-reporting channel;
- privacy and telemetry policy, even if the policy remains “no telemetry.”
