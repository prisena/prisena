//! Window-lifecycle identities and terminal Query Scan availability for the
//! staged Paimon diagnostic workflows.
//!
//! The Paimon format module owns format-native arena references. Core owns only
//! identities that compose two Sessions or retain one Run-owned account. Phase
//! 0 freezes these wire contracts without constructing either registry.

use serde::Serialize;

use prisena_model::CapacityLimit;

pub(crate) const PAIMON_DEPENDENCY_REVISION: &str = "403a2b2e9bfc4ea66cd7e633619f1460efd18bc8";

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct OrderedRevisionRelationshipReference(String);

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct PaimonRunEvidenceLeaseReference(String);

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum QueryScanAccountAvailability {
    NoPaimonScan,
    #[serde(rename_all = "camelCase")]
    NotImplemented {
        reason: QueryScanNotImplementedReason,
        dependency_revision: &'static str,
    },
    #[serde(rename_all = "camelCase")]
    Available {
        account_schema_version: u32,
        policy_version: String,
        paimon_run_evidence_lease_reference: PaimonRunEvidenceLeaseReference,
        claim_deadline_millis: u64,
    },
    #[serde(rename_all = "camelCase")]
    NotRetained {
        #[serde(flatten)]
        capacity: CapacityLimit<PaimonRunCapacityPhase, PaimonRunCapacityAxis>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonRunCapacityPhase {
    QueryScanAccount,
    ProcessAdmission,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PaimonRunCapacityAxis {
    RequiredCoreBytes,
    AccountBytes,
    ProcessAccountBytes,
    ProcessAccounts,
    ScanInstances,
    OptionalDecisionItems,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum QueryScanNotImplementedReason {
    SamePassObserverUnavailable,
}

impl QueryScanAccountAvailability {
    pub(crate) const fn no_paimon_scan() -> Self {
        Self::NoPaimonScan
    }

    pub(crate) const fn dependency_observer_unavailable() -> Self {
        Self::NotImplemented {
            reason: QueryScanNotImplementedReason::SamePassObserverUnavailable,
            dependency_revision: PAIMON_DEPENDENCY_REVISION,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_dependency_terminal_is_literal_and_owns_no_lease() {
        let value =
            serde_json::to_value(QueryScanAccountAvailability::dependency_observer_unavailable())
                .expect("serialize terminal Query Scan availability");
        assert_eq!(
            value,
            serde_json::json!({
                "status": "notImplemented",
                "reason": "samePassObserverUnavailable",
                "dependencyRevision": PAIMON_DEPENDENCY_REVISION,
            })
        );
        assert!(value.get("paimonRunEvidenceLeaseReference").is_none());
    }
}
