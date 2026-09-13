# ADR-0135: Prove native format workers before extracting plugins

- **Status:** Owner-directed revision on 2026-09-13; excluded native experiment,
  not production plugin support.
- **Tickets:** [native experiment #250](https://github.com/prisena/prisena/issues/250)
  and [build attribution #256](https://github.com/prisena/prisena/issues/256).
- **Revises:** ADR-0133's worker cardinality, local transfer and independent
  frontend assumptions; ADR-0134's relationship between function selection and
  build selection. Complete required Open capture remains unchanged.

The review identified an unproved premise: separate processes do not imply
faster cold builds. Core/Tauri invalidation, frontend hooks and repeated engine
linking must be measured before committing to a production extraction.

Fine format-native functions select presentation and runtime availability.
Rust build units are **format × inspect / query / generate**, including their
required private dependencies. Fine function IDs need not each become a Cargo
feature or an independently linked artifact.

A worker advertises one or more formats. Binary grouping is a packaging choice;
the development direction is one worker containing the selected formats and
one engine. Keep Query and each exact executed plan inside that binary. The
Parquet experiment advertises a list but implements only Parquet.

Plugins declare bounded lightweight recognition rules for the host to execute;
Explorer must not broadcast each entry to every worker. Nontrivial Iceberg
validation needs a separately bounded path. Local sources may use read-only
descriptor transfer or host range proxying. Remote credentials and transport
remain host-owned. Passing a descriptor does not sandbox a trusted process.

Keep one frontend build for now, with capability-gated format-native views.
Defer independently loaded frontend assets. Prefer existing serde/framing and
child-process patterns; consider Rust-derived TS/schema identity when the
actual interface is known rather than first constructing a public SDK.

The [excluded native prototype](../../spikes/format-worker-prototype/README.md)
tests real retained Parquet capture, a projection and DataFusion Query over a
socketpair, with descriptor/proxy comparisons. It precedes #248/#249. The
production core, Tauri command facade and frontend still compose statically.
Paimon/static children, Generator, full admission/publication, cancellation,
multi-format workers, remote access and signed macOS packaging remain unproved.

## Prototype follow-up — 2026-09-14

The [v2 measurements](../../spikes/format-worker-prototype/MEASUREMENTS.md)
correct descriptor Open to the existing local File algorithm, exercise a real
file over 2 GiB, and prove the tested Query cancellations through Runtime drop,
thread join and zero active ownership. One executable now serves Parquet or CSV
with explicit format selection; one source per invocation remains the bound,
so multi-Session scheduling and the larger production gates above stay open.
The [static adapter comparison](https://github.com/prisena/prisena/pull/262)
separately proves implementation isolation through dependency inversion without
a worker. These results refine the initial Parquet-only experiment; they do not
select a production loading route or close frontend/startup integration.
