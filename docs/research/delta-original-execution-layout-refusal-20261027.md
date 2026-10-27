# Delta original-execution DV stream-prefix refusal and source repair

Status: source repair UNCOMPILED_UNRUN. Frozen failing execution is df6e728,
selected-five Worker libtest SHA08ed0b9a2265314ebe74a19c063af28da78114b4cedc907c78a7b199e6384b41.

The actual v19 suite reported Layout(Profile) for DV derived alias, submitted
DV cancellation and multi-file DV alias. A fresh exact first-case child again
failed101 under LLDB. An error-conversion breakpoint bound Scope::before_execution
1252/1276; an exact vendor exec.rs355 breakpoint then stopped in
DeltaScanExec::native_execution_parts, called by Scope::before_execution before
child work. The old getter explicitly prices sealed NoDV and rejects every DV.
Full logs and exact frozen EXE/production hashes remain at
/tmp/prisena-delta-layout-profile-df6-diagnosis. Early sandbox launch failure and
all intermediate LLDB attempts are preserved; only the final narrow stop was
explicitly killed after its backtrace, not reported as a passed test.

The repair preserves that getter and its complete guard. A separate pure getter
routes an actual NotPresent scan to that exact old quote/guard, because a held
table may contain DVs in other active Adds that this scan did not select. It
otherwise accepts only core's already selected OriginalExecution deferred-mask state:
existing read context, nonempty marker set contained in the entry map, every
entry mask/row_count still None; pruners, public file-ID projection and retained
row-index fields remain refused. It invokes no context trait and creates no
owner/source/Task. The native caller chooses it only for its held original DV
input, after actual Task and physical-input validation. Its prior original-P
request is still reserved before the real child/stream constructor.

## Actual source request families

- DeltaScanExec::execute constructs ONE DeltaScanStream Box. Existing
  core_controls.exec_stream_box reflects the complete actual concrete type,
  including its entries/execution_dv_files Option<Arc>, read context and actual
  Task options, empty row_index_by_file HashMap and pending VecDeque. Those
  empty collections allocate no backing. The new state adds no separate stream.
- entries, physical identity maps and the deferred file marker set already exist
  under original metadata planning. Their Arc clones into the stream request no
  new allocation. execution_dv_planning_components pays descriptor strings,
  deferred sets, physical DV state and virtual schema in the actual pre-scan P
  path. The getter neither rebuilds nor charges them as unused prefix credit.
- The actual synthetic input-file-ID String clone pays its actual length.
  User-visible file ID remains forbidden; no unpriced user String/array family
  enters. The new getter reuses the identical original metric/stream calculation.
- BaselineMetrics constructs the same six Metric owners, four Count/Time and two
  Timestamp controls. Existing native_execution_metric_parts prices their real
  owner Layouts plus full shared registry growth for the actual serialized
  ordinal. Its prior isolated harness proof is retained; this patch does not
  infer any fee by subtracting opaque executor totals.
- SchemaAdapter::new creates the same default factory Arc then replaces it by
  the same Delta-specific factory Arc. The concrete source prefix and those two
  Layout requests are shared verbatim. No DV-specific schema constructor is
  added by this routing fix.
- Physical RowNumber virtual schema/storage belongs to the existing original
  metadata/FileSource path and per-batch source W. The new getter does not
  activate retained merge ordinals: retained_row_index_field remains rejected,
  so append_row_index does not allocate its HashMap/String/u64 array/schema.
- Real mask allocation, positions, Boolean selection/filter output and fresh
  transformed Arrow buffers remain in the existing actual original W/projection
  receipt. Scope::before_batch_projection validates a matching original input
  token; flat_dv_or_no_dv_transform_components and range projection payment
  prepay new format controls/copies, and receipt completion retains derived
  aliases/errors through last Drop. This increment changes none of those fees,
  source fences, join/account-zero or funding policies. New runtime/alias gates
  remain required to establish the combined behavior beyond this refusal.

The independent checks harness adds a trusted original-mode metadata plan and
pure quote checks, exact NoDV delegation, stock Physical/public-file-ID refusals, zero and
overflow ordinal checks. This is a quote/route regression, not an admitted
physical decoder or source authority. The existing actual Row Worker cases are
the functional regression gates. None of the candidate code/tests was compiled
or executed here; both locked harness modes/strict, source/cohort and affected
native checks remain required.
