//! Actual App/Wry source quantities, isolated from the engine-free Core graph.
//! This comparator is additional data coherence, never Source/Ready/payment or
//! native acceptance. Source-only inspection precedes every App initialization.
use super::native_reader_metadata_producer as producer;
#[cfg(feature = "hdfs-reader-test-barriers")]
use super::native_reader_metadata_sink as sink;
use prisena_format_plugin_host::contract::native_source_layouts::{self as table, SourceLayoutRow};
use std::{alloc::Layout, sync::OnceLock};

const FAMILY: &str = "reader.ui.metadata";
const RETAINED_FAMILY: &str = "retained.ui";
static SOURCE_QUANTITIES: OnceLock<bool> = OnceLock::new();
#[cfg(feature = "hdfs-reader-test-barriers")]
const EVIDENCE_REQUEST_ROLES: [&str; 12] = [
    "evidence-parent-request-00",
    "evidence-parent-request-01",
    "evidence-parent-request-02",
    "evidence-parent-request-03",
    "evidence-parent-request-04",
    "evidence-parent-request-05",
    "evidence-parent-request-06",
    "evidence-parent-request-07",
    "evidence-parent-request-08",
    "evidence-parent-request-09",
    "evidence-parent-request-10",
    "evidence-parent-request-11",
];

/// Invoke only for source-only inspection or policy installation, before an
/// HDFS-owned request. The pure recipe is bounded data; it initializes no App,
/// window, native owner, credential, Task, original or Source.
pub fn visit_native_reader_ui_source_layouts(
    mut emit: impl FnMut(SourceLayoutRow),
) -> Result<(), &'static str> {
    visit_metadata_source_layouts(&mut emit)?;
    crate::native_retained_response::visit_source_layouts::<super::native_retained_ui::NativeHttpLoan>(
        super::native_retained_ui::controller_source_layout(),
        |role, layout, ipc_bytes, max_simultaneous| {
            emit(SourceLayoutRow {
                family: RETAINED_FAMILY,
                role,
                requested: Some((layout.size(), layout.align())),
                ipc_bytes,
                max_simultaneous,
            });
        },
    )
}

fn visit_metadata_source_layouts(
    mut emit: impl FnMut(SourceLayoutRow),
) -> Result<(), &'static str> {
    let mut part = |role, layout: Layout, ipc_bytes, max_simultaneous| {
        emit(SourceLayoutRow {
            family: FAMILY,
            role,
            requested: Some((layout.size(), layout.align())),
            ipc_bytes,
            max_simultaneous,
        });
    };
    part(
        "source-only-cache-inline",
        Layout::new::<OnceLock<bool>>(),
        0,
        1,
    );
    #[cfg(feature = "hdfs-reader-test-barriers")]
    {
        const CLEANUP_ROLES: [&str; 20] = [
            "cleanup-parent-request-00",
            "cleanup-parent-request-01",
            "cleanup-parent-request-02",
            "cleanup-parent-request-03",
            "cleanup-parent-request-04",
            "cleanup-parent-request-05",
            "cleanup-parent-request-06",
            "cleanup-parent-request-07",
            "cleanup-parent-request-08",
            "cleanup-parent-request-09",
            "cleanup-parent-request-10",
            "cleanup-parent-request-11",
            "cleanup-parent-request-12",
            "cleanup-parent-request-13",
            "cleanup-parent-request-14",
            "cleanup-parent-request-15",
            "cleanup-parent-request-16",
            "cleanup-parent-request-17",
            "cleanup-parent-request-18",
            "cleanup-parent-request-19",
        ];
        for (role, (layout, ipc)) in CLEANUP_ROLES.into_iter().zip(
            sink::cleanup_native_source_requests().map_err(|_| "nativeUiCleanupSourceLayout")?,
        ) {
            part(role, layout, ipc, 1);
        }
        part(
            "evidence-recipe-working",
            sink::evidence_recipe_working_layout(),
            0,
            1,
        );
        for (role, (layout, ipc)) in EVIDENCE_REQUEST_ROLES.into_iter().zip(
            sink::evidence_native_source_requests().map_err(|_| "nativeUiEvidenceSourceLayout")?,
        ) {
            part(role, layout, ipc, 1);
        }
    }
    producer::visit_projection_source_layouts(part).map_err(|_| "nativeUiProjectionSourceLayout")
}

fn matches_rows<'a, I>(expected: I) -> bool
where
    I: Iterator<Item = &'a SourceLayoutRow> + Clone,
{
    // Fixed source-inspection bookkeeping, never a callback/output/resource
    // ceiling. Both independently compiled families must match every actual
    // role once, including each real nested fee shell and direct construction.
    let expected_count = expected.clone().count();
    if expected_count == 0 || expected_count > 128 {
        return false;
    }
    let mut mask = 0_u128;
    let mut actual_count = 0_usize;
    let mut valid = true;
    let result = visit_native_reader_ui_source_layouts(|actual| {
        actual_count += 1;
        let found = expected
            .clone()
            .enumerate()
            .find(|(_, row)| row.family == actual.family && row.role == actual.role);
        match found {
            Some((index, row)) if index < 128 && *row == actual => {
                let bit = 1_u128 << index;
                if mask & bit != 0 {
                    valid = false;
                }
                mask |= bit;
            }
            _ => valid = false,
        }
    });
    result.is_ok()
        && valid
        && actual_count == expected_count
        && mask.count_ones() as usize == expected_count
}

/// Data-only exact comparison against the independently compiled row group.
/// Full Core source selection and the actual before-owned admission still run
/// separately; matching this group creates no positive Source/Some profile.
pub fn native_reader_ui_source_quantities_match() -> bool {
    table::check_target().is_ok()
        && matches_rows(
            table::ROWS
                .iter()
                .filter(|row| row.family == FAMILY || row.family == RETAINED_FAMILY),
        )
}

pub(super) fn initialize_source_quantities() {
    // Happens while building the policy, before HDFS request ownership. The
    // per-request entrance reads this scalar only; it never constructs an
    // unpaid recipe array or silently recomputes after Source/currency issue.
    let _ = SOURCE_QUANTITIES.get_or_init(native_reader_ui_source_quantities_match);
}
pub(super) fn source_quantities_initialized() -> bool {
    SOURCE_QUANTITIES.get() == Some(&true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_only_comparison_refuses_missing_duplicate_layout_and_ipc_data() {
        // This fixture tests a descriptive comparator only. It never supplies
        // a production price table, enters a policy or constructs a Source.
        let mut rows = Vec::new();
        visit_native_reader_ui_source_layouts(|row| rows.push(row)).unwrap();
        assert!(matches_rows(rows.iter()));
        assert!(!matches_rows(rows[..rows.len() - 1].iter()));
        let without_retained: Vec<_> = rows
            .iter()
            .copied()
            .filter(|row| row.family != RETAINED_FAMILY)
            .collect();
        assert!(!matches_rows(without_retained.iter()));
        // Every one of the fixed retained source destinations is required;
        // exercise the upper mask bits too in the actual barrier App cohort.
        for index in rows.iter().enumerate().filter_map(|(index, row)| {
            (row.family == RETAINED_FAMILY
                || (row.family == FAMILY && row.role.starts_with("cleanup-")))
            .then_some(index)
        }) {
            let mut missing = rows.clone();
            missing.remove(index);
            assert!(!matches_rows(missing.iter()));
            let mut wrong_layout = rows.clone();
            wrong_layout[index].requested.as_mut().unwrap().0 += 1;
            assert!(!matches_rows(wrong_layout.iter()));
            let mut wrong_ipc = rows.clone();
            wrong_ipc[index].ipc_bytes += 1;
            assert!(!matches_rows(wrong_ipc.iter()));
        }
        let mut changed = rows.clone();
        changed[0].requested.as_mut().unwrap().0 += 1;
        assert!(!matches_rows(changed.iter()));
        let mut changed = rows.clone();
        changed[1].ipc_bytes += 1;
        assert!(!matches_rows(changed.iter()));
        let mut changed = rows.clone();
        changed[1] = changed[0];
        assert!(!matches_rows(changed.iter()));
        assert!(!matches_rows([].iter()));
    }
}
