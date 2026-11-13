//! Complete compiled source selection for the SAME retained current's finite
//! future escrow. No account, callback/peer price, Source or native receipt.
use super::*;
use prisena_format_plugin_contract::{
    native_source_layouts as table,
    retained_current::{
        CURRENT_IPC_CEILING, NativeRetainedOperationKind as Kind, ORIGINAL_LIVE_CEILING,
    },
};
use prisena_format_plugin_host::NativeRetainedSourceBinding;

fn core_controls_match() -> bool {
    let mut valid = true;
    let mut count = 0;
    let result = source_requirements::visit_native_retained_core_source_layouts(|actual| {
        count += 1;
        valid &= table::ROWS
            .iter()
            .find(|row| row.family == actual.family && row.role == actual.role)
            .is_some_and(|expected| *expected == actual);
    });
    result.is_ok()
        && valid
        && count != 0
        && table::ROWS
            .iter()
            .filter(|row| row.family == "retained.core")
            .count()
            == count
}
// Exact source recipe schema, not a callback/FD/account/resource ceiling.
// Every destination and recursively actual fee shell is independently emitted
// by the actual App/Wry producer and exact-matched there before native entry.
const UI_FUTURE_ROLES: [&str; 34] = [
    "future-initial-runtime-arc",
    "future-initial-runtime-body",
    "future-bridge-arc",
    "future-bridge-arc-runtime-fee",
    "future-bridge-body",
    "future-bridge-body-runtime-fee",
    "future-inputs",
    "future-inputs-runtime-fee",
    "future-inputs-bridge-fee",
    "future-inputs-bridge-fee-runtime-fee",
    "future-inputs-body-arc",
    "future-inputs-body-arc-runtime-fee",
    "future-inputs-body-arc-bridge-fee",
    "future-inputs-body-arc-bridge-fee-runtime-fee",
    "future-inputs-body-box",
    "future-inputs-body-box-runtime-fee",
    "future-inputs-body-box-bridge-fee",
    "future-inputs-body-box-bridge-fee-runtime-fee",
    "future-cf-byte-info",
    "future-cf-byte-info-runtime-fee",
    "future-cf-byte-info-bridge-fee",
    "future-cf-byte-info-bridge-fee-runtime-fee",
    "future-cf-byte-info-ui-fee",
    "future-cf-byte-info-ui-fee-runtime-fee",
    "future-cf-byte-info-ui-fee-bridge-fee",
    "future-cf-byte-info-ui-fee-bridge-fee-runtime-fee",
    "future-immediate-registry",
    "future-immediate-registry-runtime-fee",
    "future-immediate-registry-bridge-fee",
    "future-immediate-registry-bridge-fee-runtime-fee",
    "future-immediate-native-span",
    "future-immediate-native-span-runtime-fee",
    "future-immediate-native-span-bridge-fee",
    "future-immediate-native-span-bridge-fee-runtime-fee",
];
const UI_SOURCE_ROLES: [&str; 57] = [
    "future-initial-runtime-arc",
    "future-initial-runtime-body",
    "future-bridge-arc",
    "future-bridge-arc-runtime-fee",
    "future-bridge-body",
    "future-bridge-body-runtime-fee",
    "future-inputs",
    "future-inputs-runtime-fee",
    "future-inputs-bridge-fee",
    "future-inputs-bridge-fee-runtime-fee",
    "future-inputs-body-arc",
    "future-inputs-body-arc-runtime-fee",
    "future-inputs-body-arc-bridge-fee",
    "future-inputs-body-arc-bridge-fee-runtime-fee",
    "future-inputs-body-box",
    "future-inputs-body-box-runtime-fee",
    "future-inputs-body-box-bridge-fee",
    "future-inputs-body-box-bridge-fee-runtime-fee",
    "future-cf-byte-info",
    "future-cf-byte-info-runtime-fee",
    "future-cf-byte-info-bridge-fee",
    "future-cf-byte-info-bridge-fee-runtime-fee",
    "future-cf-byte-info-ui-fee",
    "future-cf-byte-info-ui-fee-runtime-fee",
    "future-cf-byte-info-ui-fee-bridge-fee",
    "future-cf-byte-info-ui-fee-bridge-fee-runtime-fee",
    "future-immediate-registry",
    "future-immediate-registry-runtime-fee",
    "future-immediate-registry-bridge-fee",
    "future-immediate-registry-bridge-fee-runtime-fee",
    "future-immediate-native-span",
    "future-immediate-native-span-runtime-fee",
    "future-immediate-native-span-bridge-fee",
    "future-immediate-native-span-bridge-fee-runtime-fee",
    "construction-controller",
    "construction-http-prepared",
    "construction-http-prepared-runtime-fee",
    "construction-http-response-span",
    "construction-http-response-span-runtime-fee",
    "construction-http-response-callback",
    "construction-http-response-callback-runtime-fee",
    "construction-http-registry",
    "construction-http-registry-runtime-fee",
    "construction-http-registry-wry-fee",
    "construction-http-registry-wry-fee-runtime-fee",
    "construction-http-native-span",
    "construction-http-native-span-runtime-fee",
    "construction-http-native-span-wry-fee",
    "construction-http-native-span-wry-fee-runtime-fee",
    "construction-http-native-callback",
    "construction-http-native-callback-runtime-fee",
    "construction-http-native-callback-wry-fee",
    "construction-http-native-callback-wry-fee-runtime-fee",
    "type-app-owner",
    "type-app-payer",
    "type-app-response-loan",
    "type-app-http-loan",
];
fn ui_future_from_rows<'a>(
    rows: impl Iterator<Item = &'a table::SourceLayoutRow>,
) -> Option<(usize, usize, usize)> {
    let mut bytes = 0usize;
    let mut ipc = 0usize;
    let mut alignment = 1usize;
    let mut matched = 0u64;
    let mut source_matched = 0u64;
    let mut previous = None;
    for row in rows {
        if previous.is_some_and(|old: &str| old >= row.role) {
            return None;
        }
        previous = Some(row.role);
        let source_index = UI_SOURCE_ROLES.iter().position(|role| *role == row.role)?;
        let source_bit = 1u64 << source_index;
        if source_matched & source_bit != 0 || row.max_simultaneous != 1 {
            return None;
        }
        source_matched |= source_bit;
        let (size, align) = row.requested?;
        Layout::from_size_align(size, align).ok()?;
        if size == 0 || row.max_simultaneous == 0 || row.ipc_bytes > size {
            return None;
        }
        if row.role.starts_with("future-") {
            let index = UI_FUTURE_ROLES.iter().position(|role| *role == row.role)?;
            let bit = 1u64 << index;
            if matched & bit != 0 || row.max_simultaneous != 1 {
                return None;
            }
            matched |= bit;
            bytes = bytes.checked_add(size.checked_mul(row.max_simultaneous)?)?;
            ipc = ipc.checked_add(row.ipc_bytes.checked_mul(row.max_simultaneous)?)?;
            alignment = alignment.max(align);
        } else if !row.role.starts_with("type-") && !row.role.starts_with("construction-") {
            return None;
        }
    }
    (source_matched.count_ones() as usize == UI_SOURCE_ROLES.len()
        && matched.count_ones() as usize == UI_FUTURE_ROLES.len()
        && bytes != 0
        && ipc <= bytes)
        .then_some((bytes, ipc, alignment))
}
fn ui_future() -> Option<(usize, usize, usize)> {
    ui_future_from_rows(table::ROWS.iter().filter(|row| row.family == "retained.ui"))
}
fn from_binding(
    binding: &NativeRetainedSourceBinding,
    kind: Kind,
    operation: &str,
) -> Option<crate::hdfs_account::RetainedFuturePlan> {
    table::check_target().ok()?;
    if table::SOURCE_DATA_SHA256 == [0; 32]
        || !table::MISSING_SOURCE_FAMILIES.is_empty()
        || !core_controls_match()
    {
        return None;
    }
    table::OPERATIONS
        .iter()
        .find(|row| row.kind == kind && row.operation == operation)?;
    let (host, host_ipc, charge_count) =
        binding.host_future_source_capacity(kind, operation).ok()?;
    let charge = table::requested_layout("retained.core", "charge-owner-type").ok()??;
    let (ui, ui_ipc, ui_align) = ui_future()?;
    // Actual caller output is already a distinct independently verified
    // Host future row, separate from its old direct Host result Vec.
    let bytes = host
        .size()
        .checked_add(charge.size().checked_mul(charge_count)?)?
        .checked_add(ui)?;
    let ipc = host_ipc.checked_add(ui_ipc)?;
    if bytes > ORIGINAL_LIVE_CEILING as usize || ipc > CURRENT_IPC_CEILING as usize || ipc > bytes {
        return None;
    }
    let alignment = host.align().max(charge.align()).max(ui_align);
    // A finite escrow envelope, never claimed as a physical aggregate object.
    // Scope Arc/Keeper construction remains separately paid once by construct.
    Some(crate::hdfs_account::RetainedFuturePlan {
        capacity: Layout::from_size_align(bytes, alignment).ok()?,
        ipc_bytes: ipc,
    })
}
pub(super) fn select(
    kind: Kind,
    operation: &str,
) -> Option<crate::hdfs_account::RetainedFuturePlan> {
    let qualification = crate::hdfs_reader_startup::inspect_selected()
        .require_complete()
        .ok()?;
    from_binding(qualification.retained_source_binding(), kind, operation)
}
/// Actual complete Core qualifier traverses every admitted operation/kind.
/// This is a source mechanism check, not fourteen native business scenarios.
pub(crate) fn verify_source_parts(
    binding: &NativeRetainedSourceBinding,
) -> Result<(), &'static str> {
    if table::OPERATIONS.is_empty() {
        return Err("retainedFuture:missingOperations");
    }
    for selected in table::OPERATIONS {
        from_binding(binding, selected.kind, selected.operation)
            .ok_or("retainedFuture:sourceIncomplete")?;
    }
    for kind in [Kind::Projection, Kind::FetchResult] {
        if from_binding(binding, kind, "unknown-retained-operation").is_some() {
            return Err("retainedFuture:foreignOperation");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compiled_ui_recipe_requires_every_source_field_and_one_independent_future_destination() {
        // Data coherence only. This fixture never creates qualification,
        // source, original, current, Scope, native owner or physical receipt.
        let rows: Vec<_> = table::ROWS
            .iter()
            .filter(|row| row.family == "retained.ui")
            .copied()
            .collect();
        assert!(ui_future_from_rows(rows.iter()).is_some());
        for removed in 0..rows.len() {
            let changed: Vec<_> = rows
                .iter()
                .enumerate()
                .filter_map(|(index, row)| (index != removed).then_some(*row))
                .collect();
            assert!(ui_future_from_rows(changed.iter()).is_none());
        }
        let mut changed = rows.clone();
        changed.insert(0, changed[0]);
        assert!(ui_future_from_rows(changed.iter()).is_none());
        let mut changed = rows.clone();
        changed[0].max_simultaneous = 2;
        assert!(ui_future_from_rows(changed.iter()).is_none());
        let mut changed = rows.clone();
        changed[0].ipc_bytes = changed[0].requested.unwrap().0 + 1;
        assert!(ui_future_from_rows(changed.iter()).is_none());
        let mut changed = rows;
        changed[0].role = "future-foreign-source-field";
        assert!(ui_future_from_rows(changed.iter()).is_none());
    }
}
