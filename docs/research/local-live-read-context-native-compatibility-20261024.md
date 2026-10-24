# Actual local-context change: source-bound native compatibility — 2026-10-24

Source **89f3befdefa17cd09898cc2e8b2a583996d622c2**, merged base
**586a724a7bebbd12e0ac897b853d2388bc0f1411**. This verifies existing callers
while every production local-profile hook is None; it grants no Some-profile,
complete allocation/provider-row or Delta/Iceberg migration acceptance. The
[component proof](local-live-read-context-snapshot-proof-20261024.md) separately
binds Snapshot18, focused10, paired filters, current13standard and the current23
source hashes; its historical638/22-path/417-event evidence remains distinct.

The ordinary release-Worker/debug-Host app build passes in227.370s, selecting
Parquet/ORC/Avro/Delta/Iceberg,Query,Parquet Generate and test controls.

| Binary | Bytes | SHA-256 |
| --- | ---: | --- |
| Host |101510632|`978952ebe0e0e1af6c9f4666d6169c0fb03809ce0f3e37f57f94df7054a40fbd`|
| Worker |167437360|`eaf0fc9102b5e3fd78cde411e9b51c6408d8dc1e5d6a82bc88caed7fe1e1baf4`|

| Actual native observation | Result |
| --- | --- |
| Parquet |Preview0–49 then50–99of6000;COUNT6000;4Plan phases/255Profile observations on6operators.|
| ORC |Preview IDs1–4;COUNT4/SUM(id)10;4phases/214observations on6operators.|
| Avro |Sample3rows×15columns,nested−1/−2/−3;aggregate3/6/−6;4phases/223observations on7operators. DELETE visibly fails with queryPlanningFailed(sql) only; subsequent identical aggregate recovers3/6/−6. No specific read-only cause is inferred.|
| Delta |Selected9/checkpoint8,2members,captured checkpoint50.0KiB;member0 Bytes reports1505rows×16bytes and16.0KiBof23.5KiBloaded, not complete GUI byte reconstruction.|
| Iceberg |Explicit controls-member selection,Snapshot9007199254740993,Raw0originalUTF-8/8192labelledhex. AX's512hex characters independently match only256original bytes at8192.|

The same native cohort is Host4450,Parquet4548,ORC4817,Avro4960,Delta5220,
Iceberg5308. Source FDs are0/1/1/1/4/2 before close. Closing5Files retains4
successful Run tabs1/2/3/5 at0/1/1/1/0/0, all6processes still alive. Saved full
post-close Results/Profile AX directly witnesses1/2/5; Run3 remains a tab with
its earlier execution evidence. After allRuns close, the same6alive processes
have all sourceFD0. Normal Cmd+Q then produces App quit and independent
processes[]/other_processes[]. All13input/newpair hashes remain unchanged; no
forced termination supplies cleanup. Actual screenshots are CUA captures;
5120×2820 retained-Parquet pixels are not a minimum-window measurement. No new
appearance/minimum/source-mutation/remote acceptance is claimed.

Exact raw AX/JPEG/process evidence is under
`/tmp/prisena-local-context-main719/native/`, including
`acceptance-facts-89f.json`. The raw inventory is
`/tmp/prisena-local-context-main719/native-raw-record-inventory.json`. Build/inputs'
not-yet-native wording is their historical prepare/build-time snapshot and is
preserved unchanged. The original dated facts preparation is retained before
the later actual all13-complete standard addendum. Prior305/374/2f33 native
pairs and old Snapshot02's53artifacts keep their own preserved identities.
ADR-0206's original94-line Proposed body remains an exact prefix; this evidence
does not accept production profiles, full native budgets or dependency adoption.
