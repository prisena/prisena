//! Fixed source-free classifications; the first producer failure needs no heap.
use super::ranges::ReadError;
use prisena_parquet_admission::{FooterError, physical::PhysicalError};
#[derive(Clone, Copy)]
#[repr(u8)]
pub(super) enum NativeFailure {
    UnsupportedType = 1,
    UnsupportedCodec,
    UnsupportedEncoding,
    UnsupportedPhysical,
    MalformedFooter,
    MalformedPhysical,
    BudgetFooter,
    BudgetPages,
    BudgetValues,
    BudgetWork,
    BudgetStorage,
    BudgetAlias,
    UnsupportedAlias,
    MalformedAlias,
    Schema,
    Incomplete,
    Binding,
    Closed,
    Allocation,
}
impl NativeFailure {
    pub(super) fn decode(code: u8) -> Option<Self> {
        Some(match code {
            1 => Self::UnsupportedType,
            2 => Self::UnsupportedCodec,
            3 => Self::UnsupportedEncoding,
            4 => Self::UnsupportedPhysical,
            5 => Self::MalformedFooter,
            6 => Self::MalformedPhysical,
            7 => Self::BudgetFooter,
            8 => Self::BudgetPages,
            9 => Self::BudgetValues,
            10 => Self::BudgetWork,
            11 => Self::BudgetStorage,
            12 => Self::BudgetAlias,
            13 => Self::UnsupportedAlias,
            14 => Self::MalformedAlias,
            15 => Self::Schema,
            16 => Self::Incomplete,
            17 => Self::Binding,
            18 => Self::Closed,
            19 => Self::Allocation,
            _ => return None,
        })
    }
    pub(super) fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::UnsupportedType => ("hudiUnsupportedPhysical", "schema-types"),
            Self::UnsupportedCodec => ("hudiUnsupportedPhysical", "compression"),
            Self::UnsupportedEncoding => ("hudiUnsupportedPhysical", "page-encoding"),
            Self::UnsupportedPhysical => ("hudiUnsupportedPhysical", "physical-profile"),
            Self::MalformedFooter => ("hudiMalformedPhysical", "footer"),
            Self::MalformedPhysical => ("hudiMalformedPhysical", "physical-values"),
            Self::BudgetFooter => ("hudiQueryBudgetExceeded", "footer"),
            Self::BudgetPages => ("hudiQueryBudgetExceeded", "pages"),
            Self::BudgetValues => ("hudiQueryBudgetExceeded", "values"),
            Self::BudgetWork => ("hudiQueryBudgetExceeded", "work"),
            Self::BudgetStorage => ("hudiQueryBudgetExceeded", "storage"),
            Self::BudgetAlias => ("hudiQueryBudgetExceeded", "arrow-alias"),
            Self::UnsupportedAlias => ("hudiUnsupportedPhysical", "arrow-alias"),
            Self::MalformedAlias => ("hudiMalformedPhysical", "arrow-alias"),
            Self::Schema => ("hudiSchemaMismatch", "selected-physical"),
            Self::Incomplete => ("hudiMalformedPhysical", "incomplete-eof"),
            Self::Binding => ("hudiSourceBindingMismatch", "query-source"),
            Self::Closed => ("hudiSourceClosed", "query-source"),
            Self::Allocation => ("hudiQueryAllocationFailed", "storage"),
        }
    }
}
pub(super) fn physical(error: &PhysicalError<ReadError>) -> NativeFailure {
    match error {
        PhysicalError::Unsupported("compression") => NativeFailure::UnsupportedCodec,
        PhysicalError::Unsupported(reason) if reason.contains("encoding") => {
            NativeFailure::UnsupportedEncoding
        }
        PhysicalError::Unsupported(reason)
            if [
                "scalar",
                "type",
                "schema",
                "list",
                "map",
                "collection",
                "repeated",
                "group",
                "projection",
            ]
            .iter()
            .any(|p| reason.contains(p)) =>
        {
            NativeFailure::UnsupportedType
        }
        PhysicalError::Unsupported(_) => NativeFailure::UnsupportedPhysical,
        PhysicalError::Invalid(_) => NativeFailure::MalformedPhysical,
        PhysicalError::Limit(reason) if reason.contains("work") => NativeFailure::BudgetWork,
        PhysicalError::Limit(reason) if reason.contains("page") || reason.contains("header") => {
            NativeFailure::BudgetPages
        }
        PhysicalError::Limit(reason)
            if reason.contains("value")
                || reason.contains("dictionary")
                || reason.contains("binary") =>
        {
            NativeFailure::BudgetValues
        }
        PhysicalError::Limit(_) => NativeFailure::BudgetStorage,
        PhysicalError::Allocation => NativeFailure::Allocation,
        PhysicalError::Footer(FooterError::Syntax { .. }) => NativeFailure::MalformedFooter,
        PhysicalError::Footer(_) => NativeFailure::BudgetFooter,
        PhysicalError::Interrupted(ReadError::Funding(_)) => NativeFailure::BudgetStorage,
        PhysicalError::Interrupted(_) => NativeFailure::Binding,
    }
}
