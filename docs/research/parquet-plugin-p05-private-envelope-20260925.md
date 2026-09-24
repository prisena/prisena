# P05 common Run envelope and private payload checkpoint

Native complete Parquet Query now returns a shared completed-Run envelope
(Run ID, duration, accepted SQL, target Revision and producer) with the
plugin's validated result kept as `unknown` in `privateResult`. Its admitted
per-Run page keys are frozen on that envelope. The Workbench retains that one
snapshot in Session latest-success and Run Tab state; it does not copy the
rows, Plan or Arrow evidence into a second owner. Development formats and
Browser Mock continue to return their explicit legacy `QueryResult` variant.

The Query decoder still uses DataFusion's existing normalized Parquet result
*inside* the Parquet plugin. The public decoder return type no longer requires
that shape, and tests verify the native Run has no top-level `rows` field.
An explicit temporary `projectLegacyResult` contribution hands the same
decoded object to the existing Run pages, Result Tool and Evidence view;
the Workbench neither casts nor reads the private fields. It checks that the
projection agrees with the envelope's immutable Run ID, status, SQL and
duration. The producer-qualified page admission continues to use the frozen
keys delivered with the envelope.

The producer-routing test was red before this change because the native API
returned `QueryResult` directly. It now distinguishes two plugin producers'
private snapshots, validates the existing private decoder through each
producer, and keeps the legacy Paimon development result unchanged. The full
local Bun suite passes 2,028 tests with no failures; TypeScript, production
frontend build, generated asset/import checks and all 15 selected frontend
profiles pass.

The default macOS arm64 development application built and passed
`prisena:verify` with receipt
`00c1bcbb95f2dde9b3fb186111a820eb23510285ad3dbc96885e285b6b320c6f`.
WKWebView opened `prisena-demo.parquet`, completed `SELECT COUNT(*) FROM data`
with `6000` in the Run Result Tool, then completed
`SELECT COUNT(*) + 1 FROM data` with `6001` in a second Run Tab. Switching
back preserved the first Run's Summary and `6000` result. The temporary
legacy projection did not create a new native read or replace the earlier
Run.

This is a migration checkpoint. Complete-plugin UI presentation still
requires the temporary `QueryResult` projection, so P05 has not yet met its
different-private-result acceptance. The next slice moves Run page, Result
Tool and shared Evidence summary presentation to plugin-owned readers and
removes that temporary method.
