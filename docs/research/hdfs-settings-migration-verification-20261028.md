# HDFS protocol-qualified settings verification

This increment stores validated HDFS configuration without enabling HDFS access.
Local settings V6 and portable V5 distinguish S3/HDFS access and mounted-root
variants. Existing V5/V4 S3 records migrate structurally; local authority,
preferences, cleanup obligations and atomic/OCC semantics survive. Portable
import still mints local identities and requires native credential re-entry.
The implementation contract is [HDFS Connections](../HDFS_CONNECTIONS.md).

## Source and scope

The source increment is `4a460465`, integrated with main at `7b1a2ba1`. Independent
Standards review found a lost nonempty S3 bucket schema bound. Final source
`327f8186b1193e53b47253a6e0358bac48fae924` restores it, regenerates both registry
schemas/validators, adds a regression covering both response roots, and permits
only the dependency-free `prisena-hdfs-contract` package in the Host graph gate.
Spec review found no scope mismatch; Standards has no remaining findings.

The application still does not select the controlled Kerberos provider. It has
no HDFS credential editor, authentication, directory or Parquet access. Restored
HDFS projects Unchecked, displays its actual endpoint and literal mount path,
and refuses access before AWS credentials/S3 operations. No Tauri permission,
SQLCipher pin or format/Worker authority changes. This is scoped settings/native
regression evidence, not authentication, source or distribution acceptance.

## Automated verification

The earlier complete suites at `7b1a2ba1` pass 3,042 Rust tests (32 explicitly
ignored) and 2,452 Bun tests / 39,859 assertions. Initial broad runs exposed two
prerequisites: three ignored Delta ordinary-data fixtures were absent in the
fresh worktree, and the unchanged Hudi fixture pointer test relied on repeated
constant promotion. The exact existing Delta generator restored only the three
missing ignored files. [Keep Hudi fixture identity stable across test builds](https://github.com/prisena/prisena/pull/868)
fixes the test's one retained reference without changing assertions/production.
No tracked recordings or canonical Parquet fixture were rewritten.

The final source's format, generated wire/plugin, plugin-import, engine-free
Host (ARM and Intel graphs), all 22 frontend-selection configurations and diff
checks pass. `wire:write` actually regenerated the Rust-owned schemas; its
preceding drift failure remains recorded. The Host graph's initial eight
failures all named the new pure contract package; the correction adds exactly
that package, with no broader wildcard, engine or authentication allowance.
The new wire regression passes in the 17-test / 60-assertion validator file.
The full frontend build and isolated debug native bundle build pass.
Fresh final-source reruns pass all 3,042 Rust tests (32 ignored), all 2,453 Bun
tests / 39,861 assertions and workspace all-target Clippy with `-D warnings`.
Controlled third-party dependency warnings remain in the ordinary Cargo output;
the workspace command exits zero. No HDFS authentication runtime is among these
ordinary application checks.

## Actual isolated native workflow

The ad-hoc signed debug App and Worker embed the actual frontend (no dev server),
with identifier `app.prisena.hdfs-settings-20261028` and product name
`Prisena HDFS Settings`. Their original source is final `327f8186`; later
verification prose does not change compiled inputs. The separate application
configuration directory contained only disposable nonsecret test settings; the
user's existing settings/vault and primary checkout were not edited.

| Artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| Host | 102606176 | `0918d5e3aa940aab0c699947a3238b5756beff1e45f0016dbaca78f699b38c9e` |
| Worker | 418532896 | `bdeabf5f3568343e7a43e1cadd9c225e33ab79346eb33ee2adfd4ee269c4e7fa` |

Actual native UI observations and independent filesystem/process checks:

- A V5 S3 fixture starts with its original bytes unchanged and no backup created.
  Its endpoint, regions, addressing, transport, saved bucket/prefix and native
  credential status render correctly. Canceling Edit Access changes nothing.
- Renaming the test Connection through the actual UI commits V6, revision 8,
  and equal main/backup mirrors. Connection ID, Connection Revision, Binding,
  Mount ID and all six preference sections remain equal. Normal Quit/restart
  restores the committed name and leaves the new document unchanged.
- A separate mixed V6 fixture renders `hdfs://[2001:db8::1]:8020`, Unchecked,
  the explicit unavailable notice and literal `/warehouse/%2e%2e/orders`.
  Check/Edit Access/Add Path/Open are disabled. No credential sheet opens and
  the vault stays uninitialized. The mixed document stays byte-identical.
- The same App opens the existing local Parquet fixture: 6,000 rows, 12 Row
  Groups and Preview 0–49. An initial UI automation text-entry attempt omitted
  `SELE`, producing an honestly retained failed Run; it is not SQL acceptance.
  After pasting and visually confirming the complete query, `SELECT COUNT(*)
  AS rows FROM data` succeeds with 6,000, four real plan phases and 255 metric
  observations (37 ms). The successful Run survives File Tab closure.
- After both Runs close, the same live Host 33513 / Worker 33851 have zero
  source-file descriptors (Worker previously had one). Ordinary Cmd+Q leaves
  both PIDs absent and removes their exact observed Worker scratch directory.
  This is observed normal exit/cleanup, not a fabricated child exit-code receipt.

The canonical fixture's unchanged SHA-256 is
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
Screenshots and AX observations reside in the task's private native evidence
folder. Its 19-file index SHA-256 is
`2d8553c30ce4bdc25f1e02f0aa94b45e6689b42c87f7780fc304beca8137e6a7`;
this index binds observations, not an additional automated acceptance test.

## Presentation and limits

The actual browser presentation was separately checked in System, Light and
Dark, including the 400×270 minimum viewport with reachable scrolled actions,
correct literal HDFS paths, disabled access and unchanged S3 editing. No console
warning/error was observed. That private Browser Mock fixture used generated
Rust validators and is presentation evidence only; it is not native HDFS proof.
Native screenshots separately confirm the real Tauri settings display.

The first native launch tool call returned slowly with an initially empty AX
WebView; the subsequent state was loaded. Later normal relaunches were prompt.
No startup-performance conclusion is claimed. Native keytab/vault transactions,
actual HDFS transport, Reader confinement/funding/final fences, remote Parquet
Open/Preview/SQL, adverse authentication qualification and release distribution
remain separate unfinished stages. No stopped authentication workload resumed.

## Later main integration

Commit `361d043c46793f90b04975319666b01d5a1a4910` integrates main
`6f2b5078` (Paimon held-footer pages and page-read CSS). Only CHANGELOG conflicted;
both independent entries were retained. The HDFS contract/core/Tauri, connection
UI/API/wire and Parquet native source are byte-identical to the accepted settings
source. All 823 lock package identities remain; the only additional lock edge
is main's Paimon → existing shared footer leaf.

The integrated source passes 3,046 workspace Rust tests (32 ignored), strict
all-target Clippy, frontend build, 2,455 Bun tests / 40,063 assertions, wire and
plugin generation checks, both Host target graphs, formatting and diff checks.
The 22-selection and actual native observations above retain their original
source/artifact bindings; they are not relabelled as rerun on this integration.
The main additions introduce no new HDFS access or credential behavior.
