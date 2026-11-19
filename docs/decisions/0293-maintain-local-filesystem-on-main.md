# ADR-0293 Maintain local filesystem support on main

> **Superseded in part, 2026-11-19:** [ADR-0298](0298-read-remote-sources-through-a-host-storage-access-layer.md) item 9 replaces the rule that the remote implementations and their acceptance work stay on `remote-storage-development`: remote storage resumes on `main` in stages, restoring modules selectively from commit `71f2d41a1`, and that branch becomes an archive that is not merged back. Until each stage lands, `main` offers local filesystem sources only, as this record states. The stages are in the [restart plan](../research/remote-storage-restart-plan-20261119.md). Decided on 2026-11-19: the owner set the direction and accepted the restart plan's listed items through the reply "全部按推荐" without item-by-item review. Not implemented. The body below is unchanged.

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
