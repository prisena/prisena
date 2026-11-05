//! Read-only native description, before original metadata/source prepayment.
//! No response or numeric quote becomes Source, funds, readiness or qualification.
use super::*;
use prisena_format_plugin_contract::grpc_wire::{
    DescribeHdfsOpenReply, DescribeHdfsOpenRequest, ReaderFormatRequirements,
};
use prisena_format_plugin_contract::reader_open_requirements::{self, ImportQuote};
use std::sync::Weak;

/// Bound to the actual connection that supplied this descriptive reply. The
/// concrete Core source factory still needs its independently selected complete
/// source/artifact/profile qualification and the actual original accounts.
pub struct HdfsOpenDescription {
    connection: Weak<ConnectionInner>,
    reply: DescribeHdfsOpenReply,
}
impl HdfsOpenDescription {
    pub fn belongs_to_connection(&self, connection: &WorkerConnection) -> bool {
        Weak::ptr_eq(&self.connection, &Arc::downgrade(&connection.inner)) && connection.is_live()
    }
    pub fn operation_key(&self) -> &str {
        self.reply
            .operation_key
            .as_deref()
            .expect("validated native operation")
    }
    pub fn metadata_profile_digest(&self) -> &[u8] {
        &self.reply.metadata_profile_digest
    }
    pub fn requirements(&self) -> &ReaderFormatRequirements {
        self.reply
            .requirements
            .as_ref()
            .expect("validated descriptive requirements")
    }
    /// Source-selected arithmetic only. Callers must not admit a successful
    /// qualification or mint a payment from this descriptive subtotal.
    pub fn import_quote(
        &self,
        metadata_bytes: usize,
    ) -> Result<ImportQuote, WorkerConnectionError> {
        let inner = self
            .connection
            .upgrade()
            .ok_or(WorkerConnectionError::WorkerLost)?;
        if !inner.live.load(Ordering::Acquire) {
            return Err(WorkerConnectionError::WorkerLost);
        }
        reader_open_requirements::import_quote(
            self.reply
                .import_layouts
                .as_ref()
                .expect("validated native layouts"),
            metadata_bytes,
        )
        .map_err(|_| WorkerConnectionError::InvalidRequest)
    }
    pub fn native_reply(&self) -> &DescribeHdfsOpenReply {
        &self.reply
    }
}

impl WorkerConnection {
    /// Query a selected native Open only. It creates no Job/account/Source/FD;
    /// unavailable profiles remain ordinary failed preconditions, not defaults.
    pub fn describe_hdfs_open(
        &self,
        operation_key: &str,
    ) -> Result<HdfsOpenDescription, WorkerConnectionError> {
        let declaration = self
            .inner
            .declarations
            .get(operation_key)
            .ok_or(WorkerConnectionError::InvalidRequest)?;
        if declaration.class != OperationClassV1::Open {
            return Err(WorkerConnectionError::InvalidRequest);
        }
        let reply = self.control_rpc(self.control_timeout()?, |mut client, timeout| {
            let mut request = tonic::Request::new(DescribeHdfsOpenRequest {
                context: Some(self.inner.call_context.clone()),
                operation_key: Some(operation_key.into()),
            });
            request.set_timeout(timeout);
            async move { client.describe_hdfs_open(request).await }
        })?;
        if !valid_description(
            &reply,
            operation_key,
            &self.inner.call_context,
            &self.inner.description_contract,
            &self.inner.description_catalog_sha256,
        ) {
            self.fail_protocol();
            return Err(WorkerConnectionError::ProtocolFailure);
        }
        Ok(HdfsOpenDescription {
            connection: Arc::downgrade(&self.inner),
            reply,
        })
    }
}

fn digest(value: &[u8]) -> bool {
    value.len() == 32 && value.iter().any(|byte| *byte != 0)
}
fn valid_description(
    reply: &DescribeHdfsOpenReply,
    operation: &str,
    context: &CallContext,
    contract: &ContractIdentity,
    catalog: &str,
) -> bool {
    if reply.context.as_ref() != Some(context)
        || reply.operation_key.as_deref() != Some(operation)
        || reply.build_id.as_deref() != Some(prisena_format_plugin_contract::BUILD_ID)
        || reply.contract.as_ref() != Some(contract)
        || reply.catalog_sha256.as_deref() != Some(catalog)
        || reply.target_operating_system.as_deref() != Some(std::env::consts::OS)
        || reply.target_architecture.as_deref() != Some(std::env::consts::ARCH)
        || reply.target_pointer_width != usize::BITS
        || !digest(&reply.metadata_profile_digest)
    {
        return false;
    }
    let Some(requirements) = &reply.requirements else {
        return false;
    };
    if !digest(&requirements.execution_profile_digest)
        || requirements.planning_bytes == 0
        || requirements.working_bytes == 0
        || requirements.quarantine_bytes == 0
        || requirements.control_bytes == 0
        || requirements.control_ipc_bytes > requirements.control_bytes
        || requirements.output_ipc_bytes == 0
        || requirements
            .control_ipc_bytes
            .checked_add(requirements.quarantine_bytes)
            .and_then(|n| n.checked_add(requirements.output_ipc_bytes))
            .is_none_or(|n| n > 128 * 1024 * 1024)
        || requirements.control_ipc_bytes
            < prisena_format_plugin_contract::reader_range::HEADER_BYTES as u64
        || [
            requirements.planning_bytes,
            requirements.working_bytes,
            requirements.quarantine_bytes,
            requirements.control_bytes,
        ]
        .into_iter()
        .try_fold(0u64, u64::checked_add)
        .is_none_or(|sum| sum > 128 * 1024 * 1024)
    {
        return false;
    }
    reply
        .import_layouts
        .as_ref()
        .is_some_and(|layouts| reader_open_requirements::import_quote(layouts, 1).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_plugin_contract::grpc_wire::{ReaderImportLayouts, ReaderRequestedLayout};
    fn reply() -> DescribeHdfsOpenReply {
        let layout = Some(ReaderRequestedLayout {
            size_bytes: 128,
            alignment: 8,
        });
        DescribeHdfsOpenReply {
            context: Some(CallContext {
                worker_epoch: Some("actual-native-worker".into()),
                connection_epoch: 7,
            }),
            operation_key: Some("parquet.open".into()),
            build_id: Some(prisena_format_plugin_contract::BUILD_ID.into()),
            contract: Some(ContractIdentity::default()),
            catalog_sha256: Some("native-catalog".into()),
            target_operating_system: Some(std::env::consts::OS.into()),
            target_architecture: Some(std::env::consts::ARCH.into()),
            target_pointer_width: usize::BITS,
            metadata_profile_digest: vec![1; 32],
            requirements: Some(ReaderFormatRequirements {
                execution_profile_digest: vec![2; 32],
                planning_bytes: 1024,
                working_bytes: 1024,
                quarantine_bytes: 1024,
                control_bytes: 1024,
                control_ipc_bytes: 468,
                output_ipc_bytes: 256,
            }),
            import_layouts: Some(ReaderImportLayouts {
                account_fixed: layout,
                source_fixed: layout,
                import_gate: layout,
                readiness_fixed: layout,
                source_retirement: layout,
                import_retirement: layout,
                format_retirement: layout,
            }),
        }
    }
    #[test]
    fn description_is_bound_to_original_native_context_catalog_and_cohort() {
        let original = reply();
        let valid = |candidate: &DescribeHdfsOpenReply| {
            valid_description(
                candidate,
                "parquet.open",
                original.context.as_ref().unwrap(),
                original.contract.as_ref().unwrap(),
                "native-catalog",
            )
        };
        assert!(valid(&original));
        for case in 0..9 {
            let mut wrong = original.clone();
            match case {
                0 => wrong.context.as_mut().unwrap().connection_epoch += 1,
                1 => wrong.operation_key = Some("other.open".into()),
                2 => wrong.build_id = Some("wrong-build".into()),
                3 => wrong.catalog_sha256 = Some("wrong-catalog".into()),
                4 => wrong.target_pointer_width = 0,
                5 => wrong.metadata_profile_digest.clear(),
                6 => wrong.import_layouts.as_mut().unwrap().account_fixed = None,
                7 => wrong.requirements.as_mut().unwrap().control_ipc_bytes = 0,
                _ => wrong.contract.as_mut().unwrap().version = Some("wrong-contract".into()),
            };
            assert!(!valid(&wrong), "case {case}");
        }
    }
}
