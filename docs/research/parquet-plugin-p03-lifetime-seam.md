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

The fourth slice fences standalone Parquet Row Group, Column Chunk and Page
windows with a producer-bound Session lease held through the native read. The
explicit Page Detail request instead holds an exact File-Tab lease. A late
completion after Worker loss or Tab close cannot publish, and the lease is
released whether the read succeeds or fails. Table-owned Parquet child reads
retain their existing table authority. This is still a temporary bridge over
the global `FormatSessionIORuntime`; replacing that interface with bound
Session/Tab operations remains necessary for P03.

A same-fixture native control on `main@53bfa6c` (application receipt
`8f520f1fb9c7da8e9d2f38f0656c56a420723585876feaca0c2b4242b6c98a30`)
also showed an empty Row Groups page when navigation overtook Open's pending
Quick Look. That is a pre-existing route admission race, not a lease
regression. The Row Groups route now requests its own first bounded window
when a nonempty file has no retained Row Group page. A test holds Open's Quick
Look, navigates away, then checks that the route fetches the missing page.

The final fourth candidate passed 1,990 frontend tests, typecheck, plugin
import/source-manifest checks, the default native development build and
staged-package verification. Application receipt:
`dc683d7d45ac12733bbd8d9af18ba03fd80a2772ff40d1290e20c6791bda4801`.
In WKWebView the same wide fixture showed Row Groups 0–49/96, Row Group #0
Column Chunks 0–49/128, eight physical Pages in Column Chunk #23, and 100/128
bounded physical entries after an explicit Page #0 Introspect. Normal Quit
returned exit code 0. This is focused native evidence, not the final P03
multi-owner or P09 release gate.

The fifth slice replaces the Parquet structural reader's 16 global Workspace
Session lookups and one global Tab lookup with bounded Host projections. Every
read checks that the Session is live and still bound to the callback's exact
Worker group, entry and epoch; the Tab read additionally checks File kind and
Session membership. P01's direct `workspaceState` import allowance for
`parquetSessionIO.ts` is removed. Global action dispatch and raw native reads
remain temporary in that module, so this is not yet the complete P03
interface. Development table child routes still use their own provider binding.

The fifth candidate passed 1,991 frontend tests, typecheck, plugin import and
source-manifest checks, default native development build and staged-package
verification. Application receipt:
`2f6740f447b489f3afb13424e5c991cd79b785cf9158a3be7d84ae103afc90ab`.
The real WKWebView followed the wide fixture through Row Groups 0–49/96,
Column Chunks 0–49/128, eight physical Pages in c023, and explicit Page #0
Introspect yielding 100/128 bounded physical entries; normal Quit exited 0.

The sixth slice gives the complete Parquet contribution a dedicated scoped
Session I/O port with no `getWorkspace` or global `dispatch` property. The
Workbench keeps separate callbacks for two Sessions on one producer, and a
Host-owned publisher accepts only Parquet structural/Detail actions for the
exact live Session, File Tab and Worker epoch. The old `createSessionIO` entry
is refused for complete plugins; development table-owned Parquet children
continue through their legacy owner adapter. The reader still imports raw
native `inspectorApi`, which is the next P03 removal gate; this slice does not
claim that native source authority has moved into the frontend.
The Browser Mock's unqualified table-child callback now selects that legacy
adapter explicitly; it cannot borrow the complete standalone Parquet port.

The sixth candidate passed 1,995 frontend tests, typecheck, plugin import and
source-manifest checks, default native development build and staged-package
verification. Application receipt:
`54e4213367929e84a7adb749a6515ad35861297eb3f5d721f7132251c740ee4e`.
In WKWebView, the wide fixture showed Row Groups 0–49/96, Column Chunks
0–49/128, eight Pages in c023, and 100/128 bounded physical entries after
explicit Page #0 Introspect. A read-only `SELECT COUNT(*) AS row_count FROM
data` produced an immutable Run with 96,000; normal Quit exited 0. This is
focused development-build evidence, not the detached Editor or release gate.

The seventh slice moves all four Parquet structural native reads from the
complete frontend adapter to a Host-bound read port. The port checks live
Session/producer identity, refuses a standalone File Reference, and requires
the exact File Tab for Page Detail. Table-owned child reads still pass through
their own Session and file-reference admission before native Host authority.
The plugin module no longer imports `inspectorApi`, and P01's last raw
`src/api/index.ts` allowance for it is removed. The remaining direct
`dispatchFormatOperation` field on the complete module and detached Editor
ingress still need their P03 review.

The eighth candidate passed 1,995 frontend tests, typecheck, plugin import
and source-manifest checks, default native development build and staged-package
verification. Application receipt:
`81f94e7c71a59ffc8878a005b505a5bf3aed5da1ed53c2d0d012b2752b87bd8e`.
WKWebView registered the complete plugin, opened the same 96,000-row fixture,
showed Row Groups 0–49/96 with its Worker ready, and exited normally.

After the focused detached-Editor gate, the Parquet frontend module's Section
navigation now uses its public presentation Interface instead of importing
`InspectionSessionState` directly from Workbench. A File and immutable Run Tab
sharing one Session keep independent routes and Tab-local interaction state;
closing File leaves Run, and a stale File navigation changes nothing. P01's
complete Parquet module Workspace-import allowance is removed. Its remaining
allowances live only in the public legacy frontend types and are assigned to
P04's private File/Session state migration.

This Tab Interface candidate passed 1,996 frontend tests, typecheck, plugin
import/source-manifest checks, default native development build and staged
package verification. Application receipt:
`d4fd96bedc1fedd7360f8f759e9cc5dcb5ede79dd7a73d2740fbc4eea4002922`.
Native WKWebView registered the plugin, opened the wide fixture, showed Row
Groups 0–49/96 with its Worker ready, and quit normally. The earlier
[Editor gate](parquet-plugin-p03-editor-acceptance-20260924.md) remains the
native File/Tool/Run owner-ingress evidence for this type-only change.

The seventh candidate passed 1,995 frontend tests, typecheck, plugin import
and source-manifest checks, the default native development build and
staged-package verification. Application receipt:
`159398172c7904e7703de82db0e3f04517a8eeb33be1859ebae4a23cf49c718d`.
Native WKWebView opened the same wide fixture, loaded Row Groups 0–49/96,
Column Chunks 0–49/128 and eight Pages in c023, then displayed 100/128
bounded physical entries after explicit Page #0 Introspect. Normal Quit
exited 0. Host-port tests also refused a different Session and File Tab before
the raw native API was called.

The eighth slice removes the unused `dispatchFormatOperation` field from
complete Parquet modules. The registry rejects that field for complete
plugins while preserving it on the seven development modules, and P01's last
complete-module raw native import exception is removed. Standalone Parquet
Open/Preview/Query/Generate still use their existing Host/Worker operations;
the removed field was not a production caller. Detached Editor ingress and
the public legacy `FormatSessionIORuntime` contract remain P03 follow-ups.
