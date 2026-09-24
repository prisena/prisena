# P04 full versus minimum Parquet Open evidence (2026-09-24)

This is a focused checkpoint for #455, not final P04 acceptance. The
standalone `FileOverview` union now distinguishes a full Parquet Overview
from a minimum Open summary. The Open-only `parquet-basic` decoder accepts
only the common source/Revision fields, returns a `minimum` state without
`rowCount`, `schema` or other absent structural values, and its Session
data/renderer expose no fabricated metadata. Full Parquet pages require
full evidence. Host route normalization limits a minimum Session to its
Overview and admitted plugin-private page; table-owned Parquet child
routes and other formats keep their existing full evidence types.

The production frontend build and generated asset/import checks pass. The
full Bun suite passes 2,016 tests with no failures, and all 15 selected
frontend bundle profiles pass. The Host graph gate passes on both macOS
targets after running its icon step with native macOS permissions. The
default app built and verified with receipt
`6be32348213d25b981c3c6f33771f4b22ed109cb2790bb102d696cb0b277dbab`;
the two-plugin development app built and verified with receipt
`f8e7c59de23d784565dc54c86ab59262efc92bc329e7d38073bc8214d9b904e8`.
The full development-format Worker gate passed on the preceding minimum
wire-payload slice; this checkpoint changes frontend model code only.

Native WKWebView presentation on this exact candidate remains pending:
macOS Computer Use reports `AXError.apiDisabled`. This report does not
substitute a Browser Mock or package build for the native File/Tool/Editor
matrix. The Open-only adapter still reuses the full Parquet parser internally;
independent adapter and Run-model conformance remain P05/P06 work.
