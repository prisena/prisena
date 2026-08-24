use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EvidenceProvenance {
    SourceArtifact,
    DecoderNative,
    AccountDerived,
    ProviderDerived,
    ObservedRead,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StageApplicability {
    Applied,
    NotApplicable,
    NotReached,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProducerReporting {
    Reported,
    NotReported,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ResourceUnit {
    Bytes,
    Items,
    Milliseconds,
    Objects,
    Operations,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapacityLimit<Phase, Axis> {
    pub policy_version: String,
    pub phase: Phase,
    pub axis: Axis,
    pub attempted: u64,
    pub limit: u64,
    pub unit: ResourceUnit,
}

impl<Phase, Axis> CapacityLimit<Phase, Axis> {
    pub fn validate(&self) -> Result<(), String> {
        if self.policy_version.trim().is_empty() {
            return Err("capacity policyVersion must not be empty".to_string());
        }
        if self.attempted <= self.limit {
            return Err("capacity attempted value must exceed its limit".to_string());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CollectionCoverageStatus {
    Complete,
    Truncated,
    Unavailable,
    NotRetained,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionCoverage {
    pub status: CollectionCoverageStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub examined: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retained: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub omitted: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

impl CollectionCoverage {
    pub fn complete() -> Self {
        Self {
            status: CollectionCoverageStatus::Complete,
            examined: None,
            retained: None,
            omitted: None,
            limit: None,
        }
    }

    pub fn complete_reported(total: u64) -> Self {
        Self {
            status: CollectionCoverageStatus::Complete,
            examined: Some(total),
            retained: Some(total),
            omitted: Some(0),
            limit: None,
        }
    }

    pub fn truncated(examined: u64, retained: u64, omitted: u64, limit: u64) -> Self {
        Self {
            status: CollectionCoverageStatus::Truncated,
            examined: Some(examined),
            retained: Some(retained),
            omitted: Some(omitted),
            limit: Some(limit),
        }
    }

    pub fn unavailable() -> Self {
        Self::terminal(CollectionCoverageStatus::Unavailable)
    }

    pub fn not_retained() -> Self {
        Self::terminal(CollectionCoverageStatus::NotRetained)
    }

    fn terminal(status: CollectionCoverageStatus) -> Self {
        Self {
            status,
            examined: None,
            retained: None,
            omitted: None,
            limit: None,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        match self.status {
            CollectionCoverageStatus::Complete => {
                match (self.examined, self.retained, self.omitted, self.limit) {
                    (None, None, None, None) => Ok(()),
                    (Some(examined), Some(retained), Some(0), None) if examined == retained => {
                        Ok(())
                    }
                    _ => Err("complete coverage has inconsistent population fields".to_string()),
                }
            }
            CollectionCoverageStatus::Truncated => {
                let (Some(examined), Some(retained), Some(omitted), Some(limit)) =
                    (self.examined, self.retained, self.omitted, self.limit)
                else {
                    return Err(
                        "truncated coverage requires examined, retained, omitted, and limit"
                            .to_string(),
                    );
                };
                let accounted = retained
                    .checked_add(omitted)
                    .ok_or_else(|| "coverage population overflowed".to_string())?;
                if omitted == 0 || accounted != examined || retained > limit {
                    return Err("truncated coverage populations are inconsistent".to_string());
                }
                Ok(())
            }
            CollectionCoverageStatus::Unavailable | CollectionCoverageStatus::NotRetained => {
                if self.examined.is_some()
                    || self.retained.is_some()
                    || self.omitted.is_some()
                    || self.limit.is_some()
                {
                    Err("terminal coverage cannot claim producer populations".to_string())
                } else {
                    Ok(())
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CapabilitySupport {
    Implemented,
    NotImplemented,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CapabilityBasis {
    PinnedDependency,
    PrisenaOwnedPinnedFormat,
    DependencyFeatureDisabled,
    NewerUpstreamVocabulary,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CapabilityReason {
    SurfaceNotApplicable,
    WholeTableQueryOnly,
    ProductCut,
    DecoderAndFixtureMissing,
    FamilyAdmissionGateNotPassed,
    DependencyFeatureDisabled,
    NewerUpstreamVocabulary,
    UnclassifiedExtraFile,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityDisposition {
    pub support: CapabilitySupport,
    pub basis: CapabilityBasis,
    pub reason: Option<CapabilityReason>,
}

impl CapabilityDisposition {
    pub fn validate(&self) -> Result<(), String> {
        match (self.support, self.reason) {
            (CapabilitySupport::Implemented, None)
                if matches!(
                    self.basis,
                    CapabilityBasis::PinnedDependency | CapabilityBasis::PrisenaOwnedPinnedFormat
                ) =>
            {
                Ok(())
            }
            (CapabilitySupport::Implemented, _) => {
                Err("implemented capability must have no terminal reason".to_string())
            }
            (CapabilitySupport::NotImplemented, None) => {
                Err("notImplemented capability requires one typed reason".to_string())
            }
            (CapabilitySupport::NotImplemented, Some(reason)) => {
                let compatible = match reason {
                    CapabilityReason::DependencyFeatureDisabled => {
                        self.basis == CapabilityBasis::DependencyFeatureDisabled
                    }
                    CapabilityReason::NewerUpstreamVocabulary => {
                        self.basis == CapabilityBasis::NewerUpstreamVocabulary
                    }
                    CapabilityReason::DecoderAndFixtureMissing => matches!(
                        self.basis,
                        CapabilityBasis::PinnedDependency
                            | CapabilityBasis::PrisenaOwnedPinnedFormat
                    ),
                    CapabilityReason::FamilyAdmissionGateNotPassed => {
                        self.basis == CapabilityBasis::PrisenaOwnedPinnedFormat
                    }
                    CapabilityReason::UnclassifiedExtraFile => {
                        self.basis == CapabilityBasis::PinnedDependency
                    }
                    CapabilityReason::WholeTableQueryOnly => {
                        self.basis == CapabilityBasis::PinnedDependency
                    }
                    CapabilityReason::SurfaceNotApplicable | CapabilityReason::ProductCut => {
                        matches!(
                            self.basis,
                            CapabilityBasis::PinnedDependency
                                | CapabilityBasis::PrisenaOwnedPinnedFormat
                        )
                    }
                };
                if compatible {
                    Ok(())
                } else {
                    Err("capability basis and reason are incompatible".to_string())
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn evidence_contract_rejects_impossible_capability_and_coverage_states() {
        let impossible = CapabilityDisposition {
            support: CapabilitySupport::Implemented,
            basis: CapabilityBasis::PinnedDependency,
            reason: Some(CapabilityReason::ProductCut),
        };
        assert!(impossible.validate().is_err());

        let impossible = CollectionCoverage::truncated(10, 8, 1, 8);
        assert!(impossible.validate().is_err());

        let impossible = CollectionCoverage {
            status: CollectionCoverageStatus::Unavailable,
            examined: Some(1),
            retained: None,
            omitted: None,
            limit: None,
        };
        assert!(impossible.validate().is_err());
    }

    #[test]
    fn evidence_contract_serialization_is_closed_and_omits_unreported_populations() {
        assert_eq!(
            serde_json::to_value(CollectionCoverage::complete()).expect("serialize coverage"),
            json!({ "status": "complete" })
        );
        assert!(
            serde_json::from_value::<CapabilityReason>(json!("futureReason")).is_err(),
            "unknown capability reasons must fail closed"
        );
        assert_eq!(
            serde_json::to_value(CapabilityDisposition {
                support: CapabilitySupport::NotImplemented,
                basis: CapabilityBasis::PrisenaOwnedPinnedFormat,
                reason: Some(CapabilityReason::FamilyAdmissionGateNotPassed),
            })
            .expect("serialize capability"),
            json!({
                "support": "notImplemented",
                "basis": "prisenaOwnedPinnedFormat",
                "reason": "familyAdmissionGateNotPassed"
            })
        );
    }

    #[test]
    fn generic_capability_validation_accepts_the_pinned_terminal_bases_used_by_paimon() {
        for reason in [
            CapabilityReason::DecoderAndFixtureMissing,
            CapabilityReason::UnclassifiedExtraFile,
        ] {
            CapabilityDisposition {
                support: CapabilitySupport::NotImplemented,
                basis: CapabilityBasis::PinnedDependency,
                reason: Some(reason),
            }
            .validate()
            .expect("the format-specific matrix may use a pinned terminal basis");
        }

        assert!(
            CapabilityDisposition {
                support: CapabilitySupport::NotImplemented,
                basis: CapabilityBasis::PrisenaOwnedPinnedFormat,
                reason: Some(CapabilityReason::UnclassifiedExtraFile),
            }
            .validate()
            .is_err(),
            "an unclassified dependency artifact is not a Prisena-owned format"
        );
    }
}
