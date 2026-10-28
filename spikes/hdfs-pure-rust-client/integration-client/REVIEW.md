# Independent review of the normal Rust HDFS integration

2026-10-28. Fixed baseline `d17740773f55b0f4b7866ce8f64cccead114e096`;
initial target `28eb6ed11cd3039a004832258c43b537671e4039`, followed by the
explicit-Docker-path correction and actual normal case d. Two independent
reviewers inspected source and committed sanitized evidence only; they did not
execute credentials, services, Docker or tests, or read raw runtime logs.

## Standards

One initial P2, now resolved: the replay runner defaulted to this host's Docker
CLI/socket. CONTRIBUTING requires explicit local paths in current portable
entrypoints. Both parameters are now required, the documented command supplies
them, and the final entrypoint actually passed case d.

The targeted follow-up found no remaining/new P1/P2. All26 indexed code/evidence
hashes and lengths matched. The original case-c receipt bytes are preserved,
case d binds the final controller and portable build artifact, and the recorded
20 zero child waits,13 reads/EOFs,686 CRC checks and cleanup agree. No additional
code smell was worth reporting for this explicitly finite prototype.

## Spec

Zero verified findings against the owner's request to run pure Rust HDFS
authentication and file-read integration tests in Docker in the isolated worktree.
Rust owns AS/TGS, native NN/DN, actual fresh reads, whole/range oracle comparison,
CRC and EOF. No WebHDFS, staged-result substitution or stock fallback appears.
Scope remains the finite normal Linux cohort; vault/Host-Reader/macOS/application
acceptance is explicitly unfinished and was not claimed by this change.

Final result: Standards0 outstanding (1 resolved P2); Spec0 findings.
