# P04 plugin-qualified private File route: local checkpoint (2026-09-24)

This is a focused checkpoint for #455, not P04 completion. A standalone
Parquet File Tab can now carry one bounded `plugin` route key qualified by
the producing Provider Identity. That one route variant accommodates new
private pages without adding a Host page variant for each plugin page.
Host navigation checks the bound producer and the compiled plugin's key
admission before accepting the route. The exact route key distinguishes
Provider and page in scroll/focus identity; Open Latest returns to Overview
instead of copying an unvalidated private address. Table-owned Parquet
children still use the original `ParquetFileRoute` type and cannot inherit
this standalone plugin route.

The non-shipping Open-only `parquet-basic` contribution declares and renders
one `open-proof` page using only the File Tab's source name and Revision. Its
Overview exposes a route action to reach that page. The default shipped
Parquet contribution declares no private page, and a wrong Provider or
undeclared key is rejected. This proves route composition, not an independent
Open decoder or minimum native Open payload; the remaining `parquet-basic`
frontend alias and full Open result are P04/P06 migration work.

The production frontend build, generated asset/import checks, all 15
selected frontend bundle profiles and 2,015 Bun tests passed. The default
macOS arm64 development app built with receipt
`3881a45f48cd927a2da6388628755191d35fd2edebdfdeddc33187639531eec9`;
its staged package verified. A separate two-plugin development build with
receipt `16baf3c53c576a23783396bbba3d93ad4c95f3824c54a696e14ab4db00a64fbb`
also verified and staged two Worker packages: `parquet` provides 11 selected
Functions and `parquet-basic` provides only Open and Recognize. The full
development Worker gate passed after #467/#468 on the preceding source;
this route slice changes frontend source only.

Native WKWebView navigation of the private page remains pending while the
Mac's accessibility surface is unavailable. Minimum Open payload and final
P04/P09 native/performance acceptance are separate gates.
