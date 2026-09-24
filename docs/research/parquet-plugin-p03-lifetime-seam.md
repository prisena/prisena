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
the temporary `FormatSessionIORuntime`; owner unmount and detached Editor
Window lifetime cleanup still need their next slices before #444 closes.
