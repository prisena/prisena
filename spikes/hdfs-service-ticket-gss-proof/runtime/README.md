# Service-ticket-only GSS runtime prototype

This excluded [Prove service-ticket-only GSSAPI for native HDFS with controlled DataNode changes](https://github.com/prisena/prisena/issues/776) prototype changes no application dependency or accepted ADR. The final sanitized observations are under [evidence/](evidence/README.md). They establish a finite native range experiment, not application, UI, release, general Hadoop interoperability or complete resource-accounting acceptance.

## Offline verification

From any checkout, without Docker, credentials or the old temporary directory:

```sh
python3 spikes/hdfs-service-ticket-gss-proof/runtime/verify_evidence.py
python3 spikes/hdfs-service-ticket-gss-proof/runtime/test_offline.py
python3 spikes/hdfs-service-ticket-gss-proof/server/verify_source.py
```

The verifier fixes all eight original runtime JSON hashes and checks the exact eight final cases, the rejected first matrix's two erroneous NN successes, actual GSS BAD_MIC/DUPLICATE results, service-ticket expiry, same-binary stock refusal and owned cleanup. It keeps source quiescence, Job account-zero, actual four-lane Worker protocol and application acceptance explicitly unproved. Fixed server WARN/template evidence is source-bound; an authenticated BlockOpResponse status was not captured. `DataXceiver.class` SHA `55c4f9418cdb4fafece5a606a1b2a1f824daa6df4376a26273d8f8a920fe14d2` differs from its containing JAR SHA `d4521ec634ad4dec8cb6d9a0f187763854191eccb6763eccc642df90e9940982`.

The original lease deadline was 2026-10-26T15:47:29.044319+00:00. Its timeout process exited at 15:47:30.479704377Z; owned container/volume/network and generated credentials were removed at 15:50:22.971803+00:00, **after** the deadline. It was not extended. Historical paths in evidence identify that cleaned run and are not active defaults. The retained cached image consumes storage.

## Exact fixture contract

- Realm `PRISENA.GSS.PROOF`; only synthetic AES-SHA2 keys/types 20 and 19.
- NN `hdfs://localhost:19100`, SPN `nn/localhost@PRISENA.GSS.PROOF`.
- DN `localhost:19966`, SPN `dn/localhost@PRISENA.GSS.PROOF`.
- KDC `localhost:61188` TCP/UDP; loopback publications only. No system DNS/Kerberos edits.
- Host-only identities: separate fixture admin `hadoop`, `reader`, `denied`, and 45-second `shortreader`. Worker receives finite exact NN/DN service credentials, no Host keytab/TGT/cache-directory grants. Its explicit profile points at unusable KDC `127.0.0.1:9`; actual confinement remains separate evidence.
- Canonical fixture: unchanged 346300 bytes, SHA `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`; HDFS target `/prisena-tests/service-ticket-gss/proof.parquet`, block size 65536, seeded permission 0640 `hadoop:users`.
- Exact cached linux/arm64 image `sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775`, Hadoop 3.5.0, Temurin 17.0.18+8, fixture MIT KDC package 1.20.1-6ubuntu2.10. Exact cached-image replay is possible; its floating apt build inputs are not a reproducible image-reconstruction recipe.

The two checked Java classes preserve untouched `readBlock` token validation. Both daemons select HmacSHA256/256 before initialization, privacy RPC/data protection, block tokens and HTTPS_ONLY, with no raw cipher upgrade. Configuration is not negotiated-protection evidence. [Server scope/build](../server/README.md) owns the exact patch and finite framing rules.

## Active local entry points

All Docker entry points require an explicit existing local Unix `--docker-host` (UTF-8 path at most 103 bytes, no controls or URI escapes). They reject TCP/remote/context selection, remove inherited `DOCKER_*`, and use a runtime-owned empty Docker config. They do not read the user's Docker configuration, pull images, install dependencies or edit host configuration. Set `LOCAL_DOCKER_HOST` below to the chosen `unix:///absolute/local/socket`; it is passed explicitly, not discovered from Docker environment variables.

```sh
python3 spikes/hdfs-service-ticket-gss-proof/server/build_container.py \
  --docker-host "$LOCAL_DOCKER_HOST" --output /absolute/fresh/server-build
python3 spikes/hdfs-service-ticket-gss-proof/runtime/prepare_runtime.py \
  --runtime-parent /absolute/existing/scratch-parent
python3 spikes/hdfs-service-ticket-gss-proof/runtime/launch.py \
  --docker-host "$LOCAL_DOCKER_HOST" --runtime-root <printed-owned-root> \
  --mode patched --patch-jar /absolute/fresh/server-build/prisena-hdfs-gss-patch.jar
```

Preparation performs no Docker operation and writes no global current-path pointer. Keep its printed path. New roots use schema `prisena-owned-service-ticket-proof-v2`; historical v1 roots are evidence, refused by active controllers. Sources and bind paths may be anywhere directly accessible to the local Docker engine, without commas. The sources, fixture and patch mounts are read-only. Services have an owned labelled volume/bridge, 2 GiB memory, two CPUs, 512 PIDs, 128 MiB tmpfs, bounded logs and 16 MiB per-file allowance. The first launch accepts `--lease-seconds 60..3600`; restarts retain the original endpoint and absolute deadline without renewal. The relative timeout is recomputed immediately before Docker dispatch; dispatch/start latency and at most 20 seconds kill-after drain are separate from the requested lease timestamp.

After bootstrap/readiness is observed, export only the owned synthetic material:

```sh
python3 spikes/hdfs-service-ticket-gss-proof/runtime/capture_state.py \
  --docker-host "$LOCAL_DOCKER_HOST" --runtime-root <owned-root> --label ready
python3 spikes/hdfs-service-ticket-gss-proof/runtime/export_host.py \
  --docker-host "$LOCAL_DOCKER_HOST" --runtime-root <owned-root>
```

`contract.json` then contains exact Host/profile/oracle paths. A fresh export refuses merging old credential cohorts. The native admin writer seeds only the bounded oracle through the same NN/DN GSS privacy route; there is no legacy/plaintext setup fallback. Use the separately built native artifact described by its owner, then `run_native_cases.py --runtime <owned-root> --binary <exact-native-binary>` for its finite eight-case matrix. A stock comparison can restart the **same** owned namespace with `launch.py ... --restart --mode stock-gss`; it removes the DN patch and applies `HADOOP_SASL_MECHANISM=GSSAPI` only to that stock DN. The observed refusal does not isolate two-round framing from naming/Subject differences.

The finite service timeout does not delete Docker objects or secret state. A live replay owner must stop/remove only the exact labelled container, then its same-name volume/network, and remove its generated Host keytabs/profiles/Worker inputs/private Docker config after native cases terminate. Do not prune global Docker state or preserve raw server logs/credentials in the repository. No service replay or cleanup procedure was run by the portability audit; only bounded network-none compiler containers ran.

## Historical boundary

`history/audit-entry-20261027/` preserves the old controller/bootstrap bytes and hashes before portability repairs. This is an audit-entry snapshot, not a claim that every historical launch executed precisely those bytes. The initial internal network failed Host publications and was replaced with an owned bridge. The first patched launch hashed on-disk scaffold files at completion without capturing an immutable executed controller snapshot. Those limitations remain in the sealed records; the patch's exact source/build/JAR and actual daemon class origins are independently bound. Active repair does not rewrite historical acceptance.
