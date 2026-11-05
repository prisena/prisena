# HDFS native acceptance — owner checklist draft (HD-8)

**Draft, not a `docs/LOCAL_ACCEPTANCE.md` section yet, and not native
acceptance.** HD-6 moves the WP-H2 part, and HD-16 the Stage F part, into
`docs/LOCAL_ACCEPTANCE.md` once the application behaviour exists; they replace
every `[HD-6: …]` / `[HD-16: …]` placeholder with the English catalog
sentence the app actually shows. Scenario IDs (B-HD…) are those of the HDFS
track's acceptance table (`research.md` §10); evidence categories stay as
assigned there. Running this list is evidence, not a decision (D-H15).

## Before every session

- Record the exact commit, macOS version, build selection and App/Worker pair
  identity. Run a fresh `PRISENA_STORAGE_BROWSER=1 bun run dev` (opt-in path)
  unless a step says otherwise.
- Use an isolated test vault with a master password (the step deferred on
  2026-10-28), never your everyday vault.
- Start the fixture from the repository root and keep its printout:

  ```sh
  A=spikes/hdfs-app-acceptance/acceptance.py
  python3 -I -B $A up --profile browse      # Stage F: down, then --profile read
  ```

  `up` must end with `"passed": true` (KDC and NameNode reachable from the Mac,
  clock skew under 5 minutes, seed verified). It prints the Connection
  settings and the two keytab paths under
  `/private/tmp/prisena-hdfs-acceptance/keytabs/`.
- Around each numbered step run `python3 -I -B $A observe mark <step>` before
  and `python3 -I -B $A observe diff <step>` after, and keep the JSON. In every
  report, `external` is the app (traffic through the published ports) and
  `internal` the fixture itself.
- Never put keytab files, their bytes or vault files in evidence. End with
  `python3 -I -B $A down --keep-observations <dir>`; `down` must report
  `"clean": true` (container, labelled volumes and the keytab directory gone,
  ports free).

Connection values (non-secret): realm `PRISENA.TEST`; client principal
`alice@PRISENA.TEST` (second Connection: `bob@PRISENA.TEST`); KDC
`127.0.0.1:18088`; NameNode `127.0.0.1:18020` with
`nn/fixture.test@PRISENA.TEST`; one DataNode mapping, advertised
`127.0.0.1:19866` → connect `127.0.0.1:19868` with
`dn/fixture.test@PRISENA.TEST`; protection `aes256Sha2GssapiPrivacyV1`.
Mount paths: `/acceptance/alice`, `/acceptance/bob`.

## HDFS browsing WP-H2 — owner smoke pending (profile `browse`)

1. **Keytab import and Connection Check (B-HD1).** Create the alice
   Connection and import `alice.keytab` through the native sheet; confirm the
   principal shown before the picker. Also complete the deferred positive
   steps: replace the keytab once with the same file, quit and relaunch, and
   confirm the vault still reads it. Run Check Connection.
   - App: the proof states enctype 20, a 32-byte key, auth-conf, a verified
     AP-REP and the NameNode SPN `nn/fixture.test@PRISENA.TEST` [HD-6: exact
     proof sentences].
   - Fixture: `kdc` shows, from `external`, one AS_REQ ending in ISSUE for
     alice (a NEEDED_PREAUTH line before it only if the client sends no
     pre-authentication first) and one TGS_REQ ISSUE alice →
     `nn/fixture.test`, with `tkt`/`ses` enctype 20; `rpc.negotiatedQop` is
     `auth-conf`; `rpc.callsByMethod` has no `external` ClientProtocol call;
     `audit` has no alice line.
2. **Mounted Root Check outcomes (B-HD6).** Mount and check, in turn:
   `/acceptance/alice` (directory), `/acceptance/alice/oracle.parquet` (file),
   `/acceptance/alice/does-not-exist` (missing),
   `/acceptance/alice/link-to-mixed` (symlink), `/acceptance/alice/link-to-mixed/数据`
   (path through a symlink) and `/acceptance/alice/locked` (mode 000).
   - App: one typed result each [HD-6: sentences]; none reports success for
     the symlink or the locked directory.
   - Fixture per check: `external` RPC methods are only `getFileInfo` plus at
     most one `getListing`; `audit` for alice shows only `getfileinfo` and
     `listStatus` (the locked listing as `denied`); no `open`.
3. **Mixed names across batch boundaries (B-HD7).** Browse
   `/acceptance/alice/mixed` (the fixture starts with `dfs.ls.limit=7`).
   - App: all 21 names, in the NameNode's order (`中文 仓库 数据 日志 统计
     表格 订单 Alpha Beta Gamma-数据 Zeta data-01 data-02 data_数据 data_x
     data_y orders orders-订单 summary zz zz-最后`); no ordering refusal.
   - Fixture: three `external` `getListing` calls per complete listing; the
     boundaries are `订单`→`Alpha` and `data_数据`→`data_x`.
4. **Changed paths (B-HD8).** Browse the alice Root with `transition-file`,
   `transition-recreate` and `transition-remove` expanded. Between refreshes
   run `python3 -I -B $A mutate dir-to-file`, then `mutate recreate`, then
   `mutate remove`; refresh after each. Also look at `link-to-mixed` in the
   listing.
   - App: "replaced by a file", "directory recreated", "does not exist" and
     "symlink not followed" [HD-6: sentences]; never an entry with an empty
     name; old cursors are not reused after the recreate.
   - Fixture: each `mutate` prints the fileId/type change it made; `diff`
     shows the matching `namespace.typeChanged` / `fileIdChanged` / `removed`.
   - Afterwards: `python3 -I -B $A mutate reset`.
5. **Access edit of an activated Root (B-HD11).** With the alice Root open,
   edit the Connection's access (for example add a second, unused DataNode
   mapping) and save. Wait at least 60 s without touching the Root, then
   browse once.
   - App: the old projection stays, labelled "configuration changed" [HD-6];
     the next gesture activates the new generation.
   - Fixture: the waiting window has no `external` entry in `kdc`, `rpc` or
     `audit`; the gesture window has a new AS/TGS pair.
6. **Browse-only footprint (B-HD13).** Browse both Roots for a few minutes:
   expand folders, select (do not open) `oracle.parquet`, `oracle-copy` and
   `not-parquet.txt`, refresh.
   - Fixture: `audit` has no `open` for alice or bob;
     `namespace.atimeChanged.count` is 0 (`dfs.namenode.accesstime.precision=1`,
     so any open would move it — `observe atime-selftest` proves the detector);
     `external` RPC methods are a subset of `getFileInfo` and `getListing`;
     `dataNode` has no event at all (no DataNode port is published in this
     profile).
7. **Directory over 5,000 entries (B-HD14).** First
   `python3 -I -B $A ctl ls-limit 1000` (at 7 per batch the 64-batch limit
   stops at 448 entries). Browse `/acceptance/alice/large` (5,005 entries),
   refresh once. Then `ctl ls-limit 7`.
   - App: the first 5,000 entries and a coverage-limited label [HD-6]; the
     refresh starts from the beginning.
   - Fixture: per listing at most six `external` `getListing` calls.
8. **Vault lock and keytab replacement (B-HD15).** Lock the vault and make a
   gesture; unlock. Then `python3 -I -B $A ctl kvno-rotate alice` (it exports
   `alice-kvno2.keytab` next to the others), run Check Connection twice a
   minute apart, then replace the keytab with `alice-kvno2.keytab` and check
   again. Finish with `ctl kdc-restore` and replace back with `alice.keytab`.
   - App: locked → paused without a sheet, resumes after unlock; after
     rotation the Binding is authentication-paused and the explicit Check is
     rate-limited; the replacement clears the pause [HD-6].
   - Fixture: while locked, `kdc` is silent; after rotation each explicit
     Check adds exactly one PREAUTH_FAILED (plus at most one NEEDED_PREAUTH)
     and nothing between Checks; after the replacement an AS/TGS ISSUE.
9. **Two identities (B-HD16).** Add the bob Connection (import `bob.keytab`),
   mount `/acceptance/bob`, and browse both Roots at the same time. Optionally
   mount `/acceptance/bob` with the alice Connection.
   - Fixture: `audit` shows alice only under `/acceptance/alice` and bob only
     under `/acceptance/bob`; `kdc` shows a separate AS/TGS per principal;
     alice on bob's Root is `denied`.
10. **Legacy path (B-HD17).** Relaunch without `PRISENA_STORAGE_BROWSER`.
    - App: the HDFS Connection is saved but unavailable; no Check or browse.
    - Fixture: the whole session window has no `external` entry anywhere.
11. **Presentation (B-HD18).** Connections form, Check proof, Root Check
    results and the Explorer in system, light and dark appearance, at the
    400×270 minimum window, keyboard only (visible focus, labels) and with
    VoiceOver names.
12. **KDC budget (B-HD20).** Make 13 foreground gestures on one Binding within
    60 s; after the kvno rotation of step 8, try repeated explicit Checks.
    - App: the 13th gesture waits [HD-6].
    - Fixture: `kdc` shows at most 12 AS_REQ for that client in the minute,
      one explicit attempt per minute after the authentication failure, and
      no automatic attempt.
13. **Automatic calibration (B-HD10, after HD-7).** With a Root open and
    automatic refresh enabled: `ctl kdc stop` for two minutes then
    `ctl kdc start`; `ctl kvno-rotate alice` (restore afterwards); and
    `mutate chmod-000 /acceptance/alice/mixed` (then `chmod-restore`).
    - Fixture: only the KDC outage backs off and retries; after the rotation
      `kdc` shows no further automatic attempt; the chmod pauses only that
      scope, with its re-check no sooner than 900 s; KDC request counts stay
      within the D-H5 budget.

## Server-side negative cases T-N4 / B-HD2 (coordinator)

Run with the app's Check (or a Rust harness) against the `browse` profile;
restore after each. Every case must end in a typed refusal, one attempt per
explicit action, no fallback, and bounded KDC/NameNode counts in `diff`.

| Switch | Expected refusal | Fixture facts |
| --- | --- | --- |
| `ctl nn-protection integrity` (restore `privacy`) | protection: no auth-conf offered | `kdc` issues AS/TGS normally; the application must not complete an auth-conf handshake. Total `rpc.negotiatedQop` is not origin-qualified; service restarts may add internal handshakes |
| `ctl kdc-no-enctype20 alice` (restore `kdc-restore`) | protection/authentication for the recorded missing-hints response; explicit ETYPE_NOSUPP or unsupported offers separately exercise enctype-policy classification | The recorded KDC answers PREAUTH_REQUIRED with PA types `[136, 133]`, neither ETYPE-INFO nor ETYPE-INFO2, not ETYPE_NOSUPP; no request lists another enctype. Run `kdc-offer` outside the app window |
| Connection SPN `nn/wrong.test@PRISENA.TEST` (no switch) | wrong service principal | TGS_REQ logged `LOOKING_UP_SERVER` (S_PRINCIPAL_UNKNOWN); no second SPN is tried |
| `ctl kvno-rotate alice` (restore `kdc-restore`) | authentication; pauses automatic work | exactly one PREAUTH_FAILED per explicit attempt |
| `ctl kdc stop` (restore `kdc start`) | KDC unavailable; backoff | no `external` NameNode connection |
| `ctl ticket-lifetime alice 60` (optional; restore `kdc-restore`) | Generation expiry → Partial (B-HD12) | TGT and service ticket end after 60 s |

For the integrity case, mark while privacy still works, switch to integrity,
run the application Check, restore privacy, then collect the diff: the
observer's namespace walk itself requires privacy. Keep the subsequent
successful application Check in its own window, and separate internal
restart/observer traffic from external application traffic.

## HDFS Open WP-H3 / Stage F — owner smoke pending (profile `read`)

The 2026-11-06 coordinator run verified only the separate tooling: Java
compile/install and all five disposable mutation/restore/next-case transitions.
See [STAGE_F.md](STAGE_F.md) for reports and the log-rotation boundary. All 15
barrier cases and Reader/native qualification remain PENDING, nativeAccepted:false.

Use the existing owned `read` fixture when one is already running. Installing
the separate [Stage F tools](STAGE_F.md) requires no service restart, rekey or
native keytab re-import. For a new independently authorized session, select
`up --profile read` (add `--publish-stock-dn` for B-HD33 only). `verify` must
report `controlledDataNodeClassesEqualQualified` and `hostReachesGssPort`.
Do not restart a current fixture merely to publish the stock DN; record B-HD33
pending if its outside-Reader reachability prerequisite is absent.

1. **Reader isolation (B-HD33).** With `--publish-stock-dn`, run the Reader
   isolation probe (test feature): the NameNode and `127.0.0.1:19868` tuples
   are allowed; the KDC port, DNS, the canary file and the now reachable
   stock `127.0.0.1:19866` are refused by the Reader.
2. **Supply order and expiry (B-HD34).** Open `oracle.parquet`; `kdc` shows
   the TGS alice → `dn/fixture.test` only during the Open, after the Reader's
   Hello [HD-16: Reader-side evidence].
3. **Final receipt (B-HD35).** Kill the Reader in the middle of a range (the
   hook HD-16 provides): nothing is published; `dataNode` shows the GSS
   connection end; a retried Open is a new operation.
4. **Open the oracle (B-HD37).** Browse to `oracle.parquet` and Open: the
   Inspection Document matches the local oracle (6,000 rows, 12 Row Groups,
   same schema). Fixture: `dataNode` shows `external` `clienttrace-HDFS_READ`
   only on port 19868, never 19866; `rpc` shows `getLocatedFileInfo`
   (audited as `getfileinfo`, D-H12).
5. **Open As (B-HD38).** Open As Parquet on `oracle-copy` succeeds; on
   `not-parquet.txt` the Worker refuses by magic [HD-16].
6. **Drift at a barrier (B-HD39, native subset).** The separate `stage_f.py`
   executor supplies append, truncate+regrow, overwrite, recreate ABA and
   concat on its recorded disposable oracle only. Follow [STAGE_F.md](STAGE_F.md)
   to prepare, record paired observation windows, mutate once and restore.
   The three Runtime barriers remain unimplemented: all 15 cases stay pending
   until actual test-feature hooks, the complete source/artifact/cohort and
   original-account gates, and native no-publication outcomes are verified.
7. **Retained Session (B-HD40).** Focus the already-open Tab: the window has
   no `external` entry in `audit`, `rpc`, `kdc` or `dataNode`. Ordinary
   activation first compares a fresh witness (one `getLocatedFileInfo`).
8. **Cancel, Worker loss, Host death (B-HD41).** Cancel an Open, kill the
   Worker, and quit the Host during an Open: nothing is published, no Reader
   process remains on the Mac (`ps`), and `dataNode` shows the GSS
   connections ended.
9. **Footer and Page bounds (B-HD43).** Inspect the footer and a Page: every
   `clienttrace-HDFS_READ` is at most 8 MiB and the capture budget is
   unchanged [HD-16].

Record failures and fixture limitations separately. Native HDFS acceptance
remains pending until these workflows are actually executed by the owner.
