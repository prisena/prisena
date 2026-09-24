# P03 detached Editor owner-ingress native acceptance, 2026-09-24

**Scope:** one owner Workbench and one detached Editor Window in the default
statically compiled Parquet development build. The tested application has
receipt `81f94e7c71a59ffc8878a005b505a5bf3aed5da1ed53c2d0d012b2752b87bd8e`
from the merged #452 source candidate. The local 96,000-row × 128-column
fixture is `/private/tmp/prisena-plugin-perf-20260923/wide-96x128.parquet`,
SHA-256 `1ced461f2907b90d12eafdeb290399ff4ad8c73b5834638851e72f209044b05e`.
It is the same fixture as the [P02 baseline](parquet-plugin-p02-acceptance-20260924.md).
This is a focused native WKWebView check, not a release-profile performance
or distribution gate.

## Observed ownership and readback

1. Native picker Open published one File Tab and a ready Parquet Worker in the
   owner Window. The File Tab's context menu moved that exact Tab into a new
   Editor Window. The child URL identified `editor-window=editor-1&warm`;
   the owner Window then displayed `No source selected`, with no duplicate
   File Tab.
2. The detached Editor retained the same File Revision and presented its
   Preview Tool. A native Preview read showed logical rows 0–49 of 96,000.
   `SELECT COUNT(*) AS row_count FROM data` from that Editor produced a
   successful immutable Run Tab with the one result value `96000`. The
   Editor's title changed to that Run while the File Tab remained in the
   Editor.
3. `Move into Main Window` on the File Tab returned it to the owner without
   initiating another Open action. The detached Editor kept its Run and result
   value `96000`.
   Closing the Editor Window returned that Run Tab to the owner beside the
   File Tab. Its Execution Run and SQL summary remained present. Normal Quit
   returned exit code 0.

The owner command/projection path is implemented in `EditorWindowApp` and the
Workbench editor host; the child receives projections and forwards actions to
the owner. The native observations above confirm the intended visible
placement and readback. They do not by themselves prove absence of every
possible duplicate native call; the existing editor-host and Workspace
reducer tests cover exact owner routing and Tab membership.

The P03 Session/Tab scoped I/O migration remains open under [#444](https://github.com/prisena/prisena/issues/444).
In particular, the public legacy `FormatSessionIORuntime` types and remaining
unmigrated frontend interactions are not declared complete by this focused
Editor acceptance. Multi-owner, Worker-crash, release-profile and full
light/dark/reduced-motion acceptance remain later gates in the
[Parquet plan](../PARQUET_PLUGIN_INTERFACE_AND_PERFORMANCE_PLAN.md).
