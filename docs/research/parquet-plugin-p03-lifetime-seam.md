# P03 scoped frontend lifetime seam, first slice

The owner Workbench holds one `WorkbenchPluginLifetimes` Module. Its Interface
is small: mint an exact Parquet Session or Tab lease, reconcile after an
accepted Workspace transition, and dispose one owner. A lease offers only an
AbortSignal, `current()` and `release()` plus its frozen identity. The Module's
Implementation reads the owner Workspace privately and checks Session liveness,
the complete producer binding, Worker epoch and Tab membership. A Tab move
does not revoke its lease; closing that Tab, losing its Worker epoch or
disposing the owner does. Another Tab of the same Session and another owner
keep their own leases.

The first caller is standalone Parquet Preview. It mints a Tab lease after
route/Function admission and before `preview/started`; the owner reducer
reconciles accepted transitions. A delayed native result is ignored if its
lease was revoked by a close or Worker loss, before `preview/loaded` can be
dispatched. Releasing the frontend lease does **not** cancel or claim native
Job drain: the existing Worker protocol and complete publication stay
authoritative. Table-owned Parquet children and the seven development formats
still follow their existing paths.

The native development-profile build and staged-package verification passed
with receipt `23c3095fd75139cc0f5e7547569d5553b7bb70be44219b5b41c2f93656093aea`.
In WKWebView, the 96,000-row × 128-column Parquet fixture opened, Data
Preview paged through rows 250–299, and `SELECT COUNT(*) AS row_count FROM
data` produced a Run containing 96,000; normal Quit reaped the app process.
The frontend suite passed 1,983 tests with zero failures, as did typecheck and
the production frontend build. This focused smoke does not replace P09's
multi-owner, Editor and release-profile acceptance.

Focused tests cover cross-Session/Tab refusal, two Tabs sharing one Session,
move without revocation, close of one Tab, Worker loss, a fresh epoch, a
distinct owner and a delayed Preview completion. This is an implemented
admission/lifetime seam, **not** the complete P03 migration. Most Parquet
metadata and detail operations still receive `getWorkspace`/`dispatch` through
the temporary `FormatSessionIORuntime`; detached Editor Window ingress and
the remaining scoped runtime migration still need later slices before #444 closes.

The second slice wires the Workbench owner's React effect cleanup to the
lifetime registry. Cleanup aborts held frontend leases and refuses new ones;
StrictMode's subsequent setup reactivates the same owner without reviving old
leases. A permanent `dispose()` remains sealed. This applies to the owner
Workbench, while detached Editor realms still use that owner and need their
validated ingress gate in a later P03 slice.

This second candidate passed 1,985 frontend tests, typecheck, the production
frontend build, the default native development build and staged-package
verification (application receipt
`43afc191b220e2ee27648482bb730b3787891419d10b7550f504c6ca16f06593`).
Its WKWebView opened the same wide Parquet fixture after StrictMode setup and
showed native Preview rows 0–49; normal Quit returned exit code 0. The first
unprivileged full-test/build attempt could not access macOS `time`/`sysctl` and
CoreSimulatorService; rerunning with the required OS service access passed.

The third slice changes the complete Parquet data Preview contribution to a
single-use Host-bound read. Its plugin input has no Session handle or source
reference; the Host captures the exact Session, scope, offset and attempt,
checks the lease again when the read is invoked, and remains responsible for
native transport and publication. The default Parquet frontend no longer
imports the raw `inspectorApi` module, and P01's allowance for that import is
removed. Development formats and table-owned child reads retain their legacy
adapters. Structural metadata, page detail and Quick Look still need scoped
contexts before P03 closes.

This third candidate passed 1,986 frontend tests, typecheck, the production
frontend build, plugin import/source-manifest checks, the default native
development build and staged-package verification. Changing the checked
Parquet frontend module changed its native/frontend contract digest, so both
complete Parquet source declarations and generated catalogs were regenerated
against the new digest. Application receipt:
`b9480a7a629f7390b6d09166a854f122fec34a1aa7ea85a7c0a8f25b22f9f522`.
WKWebView opened the 96,000-row fixture and read two actual Preview windows,
rows 0–49 and 50–99, through the Worker; normal Quit returned exit code 0.
