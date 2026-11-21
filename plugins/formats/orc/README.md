# ORC format plugin

Before changing the adapter, read the
[local format plan](../../../docs/FORMAT_REINTRODUCTION_PLAN.md#required-reading-before-changing-orc-or-avro).
It records the admitted profiles and native acceptance. Follow the
[checked-reader source and harness gates](../../../docs/FORMAT_REINTRODUCTION_PLAN.md#required-checked-reader-source-and-harness-gates)
when changing the checked API or its leaf handoff. Before changing capture, metadata
bounds or checked rows, read the [ORC leaf guide](../../../crates/prisena-orc/README.md)
and the [pinned reader guide](../../../third_party/orc-rust/README.prisena.md).

## Format support summary

| Format | Recorded scope |
| --- | --- |
| ORC (`.orc`) | `orc-development.json`: bounded local inspection, Schema, Stripe/Column/Stream pages, Row Index/Bloom details, raw Stream Bytes, Preview and read-only SQL through the checked reader; no generation or remote reading |

## Product role and supported workflow

| Plugin | Capabilities | Recorded product role |
| --- | --- | --- |
| `orc` | Open, Metadata Preview, Data Preview, Query, Stream/index detail and Bytes | Local read-only development (`orc-development.json`); no frontend module |

## Named development build selections

| Configuration | Recorded selection |
| --- | --- |
| `orc-development.json` | `parquet` and the read-only `orc` plugin, Query, Parquet Generate and `testControls` |

## Required ORC source checks

- ADR-0186 selects the inventoried `third_party/orc-rust` snapshot through one
  root Cargo patch. Application rows use only its checked `bounded` API over
  the leaf's exact captured metadata and measured tail proof. Preserve the
  source inventory, original archive identity, exact patch and published
  dependency/features; run `bun run orc-source:check` and the locked reader
  harness when changing that source or handoff. The engine and credential
  adapter retain their separate pinned-source policies.
