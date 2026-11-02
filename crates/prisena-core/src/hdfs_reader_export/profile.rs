//! Host recomputation of source-bound Reader measurements. No Reader-runtime,
//! mapped-storage or DataNode dependency, and no allowance can be constructed.
use super::Failure;
use crate::hdfs_account::reading::ReadingOperationAccount;
use prisena_format_plugin_contract::hdfs_reader_source::{FinalReservation, ReaderLayouts};
use prisena_format_plugin_host::hdfs_reader_startup::ConfinedReader;

/// Source-verified measurements from the actual confined Reader control lane.
/// These are requirements, not payment, source authority or an imported grant.
pub struct VerifiedReaderProfile {
    digest: [u8; 32],
    layouts: ReaderLayouts,
    final_reservation: FinalReservation,
}
impl VerifiedReaderProfile {
    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }
    pub fn layouts(&self) -> ReaderLayouts {
        self.layouts
    }
    pub fn final_reservation(&self) -> FinalReservation {
        self.final_reservation
    }
}

/// Called before the single AS/TGS preparation. The original requested budget
/// must be exactly the frozen Bootstrap request, then the selected NN and
/// observation sources independently recompute the measured final reserve.
/// No peer value changes that request or adds to the original account balance.
pub fn verify_reader_profile(
    reader: &ConfinedReader<'_>,
    original: &ReadingOperationAccount,
) -> Result<VerifiedReaderProfile, Failure> {
    original
        .preparation_account()
        .checkpoint()
        .map_err(|_| Failure::Funding)?;
    let budget = original.frozen().requested_reader_budget();
    if budget != reader.bootstrap().budget() {
        return Err(Failure::Identity);
    }
    let profile = reader.layout_profile();
    let owner = profile
        .layouts
        .located_reply
        .layout()
        .map_err(|_| Failure::Funding)?;
    let nn = prisena_hdfs_nn::located_file_info_reservation_quote_for_owner(owner)
        .ok_or(Failure::Funding)?;
    let required = profile
        .layouts
        .final_reservation(
            nn.requested_bytes,
            nn.kerberos_bytes,
            nn.payment_count,
            prisena_hdfs_file_observation::MAX_DECODED_BYTES,
        )
        .map_err(|_| Failure::Funding)?;
    profile
        .verify_recomputed(required)
        .map_err(|_| Failure::Funding)?;
    if required.bytes > budget.live_bytes || required.kerberos_bytes > budget.kerberos_bytes {
        return Err(Failure::Funding);
    }
    Ok(VerifiedReaderProfile {
        digest: reader.layout_profile_digest(),
        layouts: profile.layouts,
        final_reservation: required,
    })
}
