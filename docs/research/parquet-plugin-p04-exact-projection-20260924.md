# P04 exact Parquet data projection

The public complete-plugin data contract was narrowed in the preceding
projection-boundary checkpoint, but its runtime Parquet argument was still
the shared metadata object. That object also has Paimon/ORC/Avro member
fields. A Parquet plugin could have read them despite the narrower static
type, and a legacy development format was asked to construct the Parquet
argument unnecessarily.

The Workbench now projects only the seven bounded Parquet level fields for a
complete plugin. The projection is shallow-frozen and cached by the immutable
metadata object's identity, so repeated Tab projections reuse the same
structure and contained page references. Development formats continue to
receive their full legacy metadata through their named adapter; no Parquet
projection is built for them. A producer-qualified test observes the actual
runtime argument, checks that neither the shared Session nor foreign format
fields cross the complete-plugin interface, and checks identity reuse.

The focused producer-routing and lifetime suites pass. The full local Bun
suite passes 2,018 tests with no failures; TypeScript, the production frontend
build, plugin import gate and 15 selected frontend profiles pass. The generated
startup inventory was refreshed. Native WKWebView and same-fixture performance
acceptance remain separate P04 gates. The default macOS arm64 development
application built and verified with receipt
`ed4fb3e1195a054534f62e90bfd19c99db96e8bb496e2d3a4b56d02e8ce51522`.
