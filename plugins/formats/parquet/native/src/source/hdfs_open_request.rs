//! Closed StageF default-request parsing. This is a proposal awaiting the
//! coordinator's supported-profile choice, not application registration.
//! It performs no allocation, source access, JSON value construction or new
//! account/task/runtime creation. Local/S3 retain their existing serde request.
use prisena_format_worker_runtime::AdapterReadPolicy;
use prisena_parquet::ParquetOpenBudget;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RequestError {
    UnsupportedRequest,
    Policy,
}
pub(super) struct DefaultOpen {
    pub(super) budget: ParquetOpenBudget,
    pub(super) projection_limit: usize,
}
impl DefaultOpen {
    pub(super) fn parse(bytes: &[u8], policy: AdapterReadPolicy) -> Result<Self, RequestError> {
        let mut tokens = bytes
            .iter()
            .copied()
            .filter(|b| !matches!(b, b' ' | b'\n' | b'\r' | b'\t'));
        if tokens.next() != Some(b'{') || tokens.next() != Some(b'}') || tokens.next().is_some() {
            return Err(RequestError::UnsupportedRequest);
        }
        let mut budget = ParquetOpenBudget::default();
        let retained = policy
            .session_retained_mib
            .checked_mul(1024 * 1024)
            .ok_or(RequestError::Policy)?;
        if retained == 0
            || policy.process_retained_mib == 0
            || policy.process_sessions == 0
            || policy.open_deadline_seconds == 0
            || policy.evidence_window_rows == 0
        {
            return Err(RequestError::Policy);
        }
        budget.subject_retained_bytes = budget.subject_retained_bytes.min(retained);
        let projection_limit = usize::try_from(policy.evidence_window_rows)
            .map_err(|_| RequestError::Policy)?
            .clamp(1, super::super::MAX_PRIVATE_PAGE_LIMIT);
        Ok(Self {
            budget,
            projection_limit,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn policy() -> AdapterReadPolicy {
        AdapterReadPolicy {
            session_retained_mib: 16,
            process_retained_mib: 64,
            process_sessions: 8,
            open_deadline_seconds: 30,
            evidence_window_rows: 100,
        }
    }
    #[test]
    fn exact_empty_json_object_profile_accepts_only_json_whitespace_and_no_fields() {
        for bytes in [b"{}".as_slice(), b" \r\n{\t } \n".as_slice()] {
            let parsed = DefaultOpen::parse(bytes, policy()).unwrap();
            assert_eq!(parsed.budget.subject_retained_bytes, 16 * 1024 * 1024);
            assert_eq!(parsed.projection_limit, 100);
        }
        for bytes in [
            b"".as_slice(),
            b"null",
            b"[]",
            b"{]",
            b"{}{}",
            b"{\"tableMember\":\"x\"}",
            b"{\"openBudget\":null}",
            b"{\"remoteReadBudget\":null}",
            b"\x0b{}",
        ] {
            assert!(matches!(
                DefaultOpen::parse(bytes, policy()),
                Err(RequestError::UnsupportedRequest)
            ));
        }
    }
    #[test]
    fn original_worker_policy_is_checked_and_can_only_narrow_default_capture() {
        let mut invalid = policy();
        invalid.session_retained_mib = u64::MAX;
        assert!(matches!(
            DefaultOpen::parse(b"{}", invalid),
            Err(RequestError::Policy)
        ));
        invalid.session_retained_mib = 0;
        assert!(matches!(
            DefaultOpen::parse(b"{}", invalid),
            Err(RequestError::Policy)
        ));
        let mut high = policy();
        high.session_retained_mib = 1024;
        high.evidence_window_rows = 9999;
        let parsed = DefaultOpen::parse(b"{}", high).unwrap();
        assert_eq!(
            parsed.budget.subject_retained_bytes,
            ParquetOpenBudget::default().subject_retained_bytes
        );
        assert_eq!(
            parsed.projection_limit,
            super::super::super::MAX_PRIVATE_PAGE_LIMIT
        );
    }
}
