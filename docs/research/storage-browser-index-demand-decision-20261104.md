# Storage Browser index-demand checkpoint, 2026-11-04

The coordinator does **not** start WP13-A, WP13-B, WP13-C or WP13-D at this
checkpoint. The owner's two finite native workflow responses establish no
current T1 demand for a larger searchable/sortable index. Directory size alone
is not T1. This is a current no-go under [ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md),
not a permanent claim that larger-directory workflows need no further work.

## Direct owner evidence

| Native source and fixture | Actual finite observation | Direct response |
| --- | --- | --- |
| Preserved `9665c13a` combined pair; SFTP `/data/d100k`, exactly 100,000 ordinary files | First 50 plus More; no full traversal or latency distribution claimed | “可接受，没有明显卡顿” — acceptable, no noticeable lag |
| Preserved `d4b67175` default-mode pair; Local `local-100k-20261104`, exactly 100,000 ordinary files (99,999 empty text placeholders plus the fixed Parquet oracle) | Retained 50-row windows, More/Earlier, item-limit and restart disclosures; no global order or complete-directory claim | “清楚，体验可接受，没有明显阻碍” — clear, acceptable, no noticeable workflow obstruction |

Both answers came directly from the owner in this task. The remote answer was
received after that App's normal quit; it does not relabel the later candidate
as a remote UX run. The Local answer belongs to the actual default-mode D4
process. Tool-generated timings, screenshots, fixture cardinality and component
CPU are not substituted for these answers.

## Parity and numeric policy

The [WP-P source-bound comparison](storage-browser-performance-20261031.md#8-大目录的可达范围与排序新旧对照wp13-输入)
recorded Local reach 5,000→10,000, with both paths retaining APFS's unordered
sequence. S3 reached 100,001 through bounded windows versus the old 20,000 cap.
The former compatible-endpoint prefix/object ordering defect was handled by
PS-B (#950), rather than used to justify an unrelated index. The
[ring record](storage-browser-resident-ring-candidate-20261103.md) preserves its
one matched component pair, unchanged work and finite native paging evidence;
its CPU improvement is not a native latency result or an index trigger.

Retain the current production policy: the default 50-row window setting
(the protocol/request ceiling remains 500), 20,000 resident entries,
32 MiB resident budget and 10,000-entry Local scan ceiling. The ring's complete
Lease-header assertions retain the original 16 KiB control allowance. This
checkpoint adds no continuation, seek, search, sorting, policy increase or
credential/source authority. It does not promote SFTP/FTPS/HDFS to the default.

## Remaining gates

WP-F still needs its actual Local/S3 lifecycle/default-mode native workflow;
HD-7 needs actual KDC-counted calibration/retirement and its role prerequisites.
Extended measurements, unqualified cohorts, full VoiceOver, Reader and release
gates remain separately tracked. No complete WP13-M or full native-performance
qualification follows from these two responses.

Revisit T1 when the owner identifies an obstructed operation, source and scale.
A/B still require T1 and T4; C requires T1–T4; D requires T5, C and its own ADR.
The coordinator's parity exception remains exactly as recorded in ADR-0243 and
the [execution plan](storage-browser-execution-plan-20261029.md).
