//! Finite financial pair test seam. This feature is absent in ordinary builds.
//! The actual Host preparation actor must already have consumed its original
//! one-attempt gate; this function never creates Source/qualification/Ready.
use super::*;
use crate::hdfs_account::{OperationAccount, Permit};
use prisena_format_plugin_host::NativeConnectionControlWorkerLease;

impl HostConnectionControlPayer {
    /// Invoke only from the genuine NativeReaderMetadataOwner callback reached
    /// by Host's existing Preparation actor. Its actual Registry must already
    /// hold the paid Host body loan and have burned its one-attempt gate.
    /// No received layout, profile, amount or fabricated original is accepted.
    pub fn prepare_worker_partition_for_financial_test(
        &self,
        connection: &WorkerConnection,
        original: &OperationAccount,
        original_paid: &Permit,
    ) -> HostResult<Box<dyn NativeConnectionControlWorkerLease>> {
        if !original.belongs_to_financial_test_aggregate(self.aggregate)
            || !original_paid.belongs_to(original)
            || original_paid.claim().bytes == 0
            || connection.native_connection_control_identity()? != self.identity
        {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        original.checkpoint().map_err(host_error)?;
        // Source-owned witness inspects the SAME actually held Registry loan
        // and consumed attempt. It exports neither an Any borrow nor credit.
        if !connection.matches_paid_connection_host_loan_for_test(self)? {
            return Err(WorkerConnectionError::FailedPrecondition);
        }
        super::super::connection_control_worker::prepare(self.identity)
    }
}
