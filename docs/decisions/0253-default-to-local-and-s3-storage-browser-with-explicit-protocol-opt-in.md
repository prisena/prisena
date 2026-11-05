# ADR-0253: Default to the Local/S3 Storage Browser with explicit protocol opt-in

- **Date:** 2026-11-03
- **Status:** Accepted direction under the owner's standing recommendation delegation and WP-F of the accepted execution plan. This implementation is a review candidate; its merge and default-path native acceptance gates are recorded separately below.
- **Refines:** ADR-0239's legacy-default choice and ADR-0245 D-H11's timing of HDFS default activation. ADR-0240 and ADR-0241 retain their explicit protocol opt-in boundary.

The bounded Storage Browser becomes the default for Local and S3. Native freezes
one selection per process: an unset `PRISENA_STORAGE_BROWSER` uses that default;
`PRISENA_STORAGE_BROWSER=0`, or the presence of
`PRISENA_STORAGE_BROWSER_LEGACY` with any value, selects legacy. Explicit `=1`
keeps the existing opt-in protocol path. Empty or other values use the Local/S3
default. The renderer can read the two resulting booleans and cannot choose them.

SFTP/FTPS native trust-transition acceptance is not closed by ordinary browsing,
Open Copy or the finite WP14 layout-hint acceptance. They and the existing HDFS
entry points therefore continue to require `PRISENA_STORAGE_BROWSER=1`. The
Connections availability projection and SFTP/FTPS native mutation, trust,
credential, Check and Mounted Root entry points read this narrower decision.
HDFS Check retains its existing opt-in; saved HDFS configuration and native
keytab administration retain their existing scope. No credential
source, protocol permission, HDFS role gate, Browser wire field or budget changes.

Under the same standing recommendation delegation, the coordinator refines
[ADR-0245 D-H11](0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md):
WP-F unifies the Local/S3 paths only. HDFS keeps explicit `=1` until C1/WP-H2
and HDFS's own default-path native gates are separately closed and a reviewed
activation change admits it. WP-F's default flip cannot qualify or activate
HDFS automatically. Saved HDFS configuration/keytab administration and all
existing opt-in role gates remain unchanged. This changes D-H11's activation
timing, not its accepted HDFS source, credential or protection policy.

The legacy implementation and its explicit fallback remain until WP-L. WP-F
merges only after its Local/S3 native workflow and WP-P/D8/parity gates are
closed; the default mode then receives its own native smoke before WP-L. The
[gate inventory and run-sheet](../research/storage-browser-default-path-gates-20261103.md)
retain prior source-bound evidence and the actual remaining work. Preparing this
patch does not mark those gates complete.
