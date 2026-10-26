# Historical native artifact and rejected-case records

These are sanitized observations of the finite experiment, not active runtime
configuration or application acceptance. Non-secret observed temporary paths,
source hashes and exact build/link arguments are retained for cohort review.
Libraries, executable files, raw logs, ticket/keytab/cache bytes and private
configuration are excluded.

- `native-artifact-cohort.json` records the actual incremental v3 MIT repair,
  bridge/helper source identities, dylib graph and native artifact hashes. A
  clean source replay is a separate result; path-dependent linked artifacts
  need not have identical hashes at a new prefix.
- `rejected-first-matrix.json` keeps the failed NN tamper/replay **overall
  successes** visible. Peer error text is omitted and hashed; fixed event tags,
  principal/algorithm metadata and counts are retained. That matrix is not an
  accepted pass.
- `historical-retry-terminal-fix.patch` is the exact two-file delta from the
  rejected client snapshot to the final client snapshot. The two matrices
  record both sides' source hashes. It can be reversed on a reconstructed final
  vendor tree to audit the rejected source without shipping another full copy.

The final cases, stock control, server cohort and cleanup are in the separate
[runtime evidence](../runtime/evidence/README.md). Their original sanitized
records remain byte-preserved. Neither a source-only verifier nor a source
rebuild reruns those native cases.
