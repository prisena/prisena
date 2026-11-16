# ADR-0293 Maintain local filesystem support on main

- Date 2026-11-16
- Status Accepted by the owner
- Scope Application builds, Storage Browser, file reads and development branches

## Context

The owner paused development of the HDFS and other remote storage paths after
the Stage F integration and follow-up. Local filesystem work uses the same
Workbench, Storage Browser observation core and Format Worker.

## Decision

Keep the S3-compatible, HDFS, SFTP and FTPS implementations and their native
acceptance work on `remote-storage-development`. The branch starts at
`4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b` and includes the Stage F draft
and its merged prerequisites. Continue local filesystem maintenance on
`main`.

The application on `main` offers native filesystem pickers and descriptor-based
browsing and reads. The Host exposes local preferences through its native
settings owner. That owner retains the existing settings document and its
saved remote configuration so another branch can read it later. Application
startup has no credential vault or remote mount registration. Format Workers
consume delivered descriptors and keep their local confinement profile.

## Consequences

Local Parquet and the explicit local development formats keep their existing
Open, Preview, Query and generation scope. The remote branch owns the protocol
clients, credential handling and unfinished native acceptance. Its prior
acceptance records stay tied to their measured artifacts.
