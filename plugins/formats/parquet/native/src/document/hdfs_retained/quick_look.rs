//! Named CURRENT-funded Quick Look entry and exact fixed output encoding.
//! The sealed leaf owns every model/assembly loan; no Source or old Open is lent.
use super::*;
use prisena_plugin_parquet_wire::quick_look::{
    QuickLookRequest,
    funded::{QuickLookProjectionFailure, QuickLookProjectionFunding},
};
struct Current<'a>(&'a RetainedProjectionContext);
impl QuickLookProjectionFunding for Current<'_> {
    type Loan = RetainedProjectionPermit;
    type Error = PayloadMemoryError;
    fn check_live(&self) -> std::result::Result<(), Self::Error> {
        self.0.checkpoint()
    }
    fn reserve(&self, layout: Layout) -> std::result::Result<Self::Loan, Self::Error> {
        self.0.reserve(layout.size() as u64)
    }
}
fn failure(error: QuickLookProjectionFailure<PayloadMemoryError>) -> Failure {
    match error {
        QuickLookProjectionFailure::Owner(error) => Failure::Memory(error),
        QuickLookProjectionFailure::Arithmetic => Failure::Arithmetic,
        QuickLookProjectionFailure::Allocation => Failure::Allocation,
        QuickLookProjectionFailure::InvalidProjection => Failure::MissingEvidence,
    }
}
pub(crate) fn project<L>(
    capture: &FundedParquetSubject<L>,
    request: &QuickLookRequest,
    current: &RetainedProjectionContext,
    payload_limit: u64,
) -> Result<EncodedProjection> {
    let mut invoice = projection_invoice(current)?;
    let value = capture
        .funded_quick_look(request, &Current(current))
        .map_err(failure)?;
    let mut count = Count { bytes: 0 };
    serde_json::to_writer(&mut count, value.account()).map_err(|error| {
        drop(error);
        Failure::Encoding
    })?;
    if u64::try_from(count.bytes).map_err(|_| Failure::Arithmetic)? > payload_limit {
        return Err(Failure::Capacity);
    }
    invoice.pay_encoded(array::<u8>(count.bytes)?)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(count.bytes)
        .map_err(|_| Failure::Allocation)?;
    let mut writer = Fixed {
        bytes,
        capacity: count.bytes,
    };
    serde_json::to_writer(&mut writer, value.account()).map_err(|error| {
        drop(error);
        Failure::Encoding
    })?;
    if writer.bytes.len() != count.bytes {
        return Err(Failure::Encoding);
    }
    current.checkpoint().map_err(Failure::Memory)?;
    // Physically destroy every model/layout backing BEFORE either leaf/wire
    // journal releases its current loans. Only the independently paid JSON Vec
    // and its actual current journal proceed to the canonical payload mint.
    drop(value);
    let Invoice {
        memory: _,
        leases,
        backing,
    } = invoice;
    Ok(EncodedProjection {
        bytes: writer.bytes,
        _loans: Loans {
            _leases: leases,
            _backing: backing,
        },
    })
}
