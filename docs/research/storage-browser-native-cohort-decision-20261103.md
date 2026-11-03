# Storage Browser native fixture execution decision, 2026-11-03

This is a coordinator execution decision under the owner's standing request
to complete the browser/storage work. It does not change an accepted ADR,
application permissions, role activation requirements or an acceptance result.

## HDFS browser footprint on the read fixture

The HD-6 run-sheet defaults to HD-8's `browse` profile. For this owner session,
the coordinator also admits the existing pinned HD-8 **read** profile for the
browser-only footprint cases, subject to the conditions below. It remains a
read-profile cohort in every source/artifact record; it is never labelled an
exact browse-profile run. HD-8's own browse-fixture qualification, C1's other
requirements and all Reader isolation/reading gates remain separate.

The common KDC/NameNode image, helper, privacy configuration, principal rules,
namespace and observers are the same. The read profile additionally builds the
qualified controlled dual-listener DataNode and publishes its GSS endpoint.
`container/fixture.py::write_role_conf` applies the additional GSS properties
only to the DataNode role. No stock DN port is published in this owner session.
The NN listing limit is recorded per case; 1,000-status batches distinguish the
5,000-entry ceiling from the smaller-batch request ceiling.

The choice is based on observability, not on absence of a reachable service:
the controlled DN is reachable, so an unexpected attempt can be detected
rather than hidden behind an unpublished port. The Host graph still excludes
DN transport/mapped storage, and browsing still admits only location-free
`getFileInfo`/`getListing`. Retaining this fixture also retains the generated
Alice/Bob identities already entered through the owner's native sheets.
It supplies no new credential source or application authority.

Each accepted non-mutation browser window must identify the exact source,
App/Worker pair and fixture inputs, and independently report KDC acquisitions,
all external ClientProtocol methods, audit `open`, file atimes and DN activity.
Observers must have their existing positive calibration. Unknown/unattributed
DN activity cannot be reported as zero. Internal observer walks, heartbeats
and deliberate namespace mutations are separated explicitly; mutation windows
cannot inherit a no-write/no-atime claim. Mark completion must precede the UI
action, and actual drain/quit remains a separate check.

Existing scoped observations retain their original sources and limitations.
This decision alone passes no pending native case, full C1/WP-H2 checklist,
performance target or release/operator cohort. If a listed condition cannot be
shown, that case remains unqualified or runs on a separately prepared browse
fixture; there is no inference from a unit test or Browser Mock.

## Sources

- [ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md),
  D-H1 and D-H15: per-role activation and the owned finite fixture.
- [HD-6 and WP-H2 execution cards](storage-browser-execution-plan-20261029.md):
  native cases and their separate performance/Reader gates.
- [HD-8 fixture](../../spikes/hdfs-app-acceptance/README.md) and its
  [configuration writer](../../spikes/hdfs-app-acceptance/container/fixture.py).
- [Scoped native history](hdfs-browser-owner-native-verification-20261103.md):
  exact read-profile observations, including the original refresh failure.
