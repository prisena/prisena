use crate::{OpenBudgetPolicy, PhysicalDetailBudgetPolicy, RemoteReadBudgetPolicy};

/// Validates the relationships whose owners live in separate versioned policy
/// values. Callers freeze the three values together; no runtime adapter may
/// silently narrow one after the model accepted the composition.
pub fn validate_paimon_policy_composition(
    open: &OpenBudgetPolicy,
    detail: &PhysicalDetailBudgetPolicy,
    remote: &RemoteReadBudgetPolicy,
) -> Result<(), String> {
    open.validate()?;
    detail.validate()?;
    remote.validate()?;

    let closure = &open.paimon.remote_closure;
    let paimon_open = &remote.operations.paimon_open;
    if closure.closure_members > paimon_open.unique_objects {
        return Err(
            "Paimon closureMembers cannot exceed Remote Read paimonOpen uniqueObjects".to_owned(),
        );
    }
    let reserved_attempts = closure
        .closure_members
        .checked_mul(remote.attempts_per_request)
        .ok_or_else(|| "Paimon required-freeze attempt reserve overflowed".to_owned())?;
    let reserved_wire = reserved_attempts
        .checked_mul(remote.sanitized_error_body_bytes)
        .ok_or_else(|| "Paimon required-freeze wire reserve overflowed".to_owned())?;
    if closure.closure_members > paimon_open.logical_requests
        || reserved_attempts > paimon_open.http_attempts
        || reserved_wire > paimon_open.wire_body_bytes
        || open.paimon.history.final_validation_reserve_millis >= paimon_open.deadline_millis
    {
        return Err(
            "Remote paimonOpen cannot preserve the required closure freeze reserve".to_owned(),
        );
    }

    let selected = &detail.remote;
    let transport = &remote.operations.physical_detail;
    if selected.logical_requests != transport.logical_requests
        || selected.http_attempts != transport.http_attempts
        || selected.source_bytes != transport.source_bytes
        || selected.wire_body_bytes != transport.wire_body_bytes
        || selected.unique_objects != transport.unique_objects
        || selected.deadline_millis != transport.deadline_millis
    {
        return Err(
            "Physical Detail V1 remote limits must equal Remote Read V2 physicalDetail".to_owned(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepted_deep_paimon_policy_composition_is_valid() {
        validate_paimon_policy_composition(
            &OpenBudgetPolicy::default(),
            &PhysicalDetailBudgetPolicy::default(),
            &RemoteReadBudgetPolicy::default(),
        )
        .expect("accepted policy composition");
    }

    #[test]
    fn composition_rejects_closure_larger_than_remote_object_admission() {
        let mut open = OpenBudgetPolicy::default();
        open.paimon.remote_closure.closure_members = 2_049;
        open.paimon.remote_closure.positive_object_revisions = 2_049;
        assert!(
            validate_paimon_policy_composition(
                &open,
                &PhysicalDetailBudgetPolicy::default(),
                &RemoteReadBudgetPolicy::default(),
            )
            .is_err()
        );
    }

    #[test]
    fn composition_rejects_two_physical_detail_remote_truths() {
        let mut detail = PhysicalDetailBudgetPolicy::default();
        detail.remote.logical_requests -= 1;
        assert!(
            validate_paimon_policy_composition(
                &OpenBudgetPolicy::default(),
                &detail,
                &RemoteReadBudgetPolicy::default(),
            )
            .is_err()
        );
    }
}
