//! Same persistent connection base's BEFORE-SPAWN original delegation.
//! A wire description never creates money or Source8. The independently
//! compiled caller retains the actual Host aggregate debit through real reap.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const PROCESS_SOURCE_VERSION: u32 = 1;
const EXISTING_WORKER_BYTES: usize = 64 * 1024 * 1024;

/// Readonly source-selected requirements. Core/Host/Worker independently derive
/// these from the same selected exact source/artifact/target/feature cohort.
/// BUILD_ID is checked separately; including it here would create a hash cycle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeWorkerProcessSourceRequirements {
    pub digest: [u8; 32],
    /// SAME Control/Bulk/Shared partitions. No fourth account or allowance.
    pub parts: [usize; 3],
    /// Independently derived IPC subset of the SAME Shared partition, never
    /// additional bytes or a fourth allowance. Host remote stages are separate.
    pub shared_ipc_bytes: usize,
}
impl NativeWorkerProcessSourceRequirements {
    pub fn validate(self) -> Result<(), ProcessSourceError> {
        let total = self
            .parts
            .into_iter()
            .try_fold(0usize, usize::checked_add)
            .ok_or(ProcessSourceError::Capacity)?;
        if self.digest == [0; 32]
            || self.parts.contains(&0)
            || total > EXISTING_WORKER_BYTES
            || self.shared_ipc_bytes == 0
            || self.shared_ipc_bytes > self.parts[2]
        {
            return Err(ProcessSourceError::Capacity);
        }
        Ok(())
    }
}
/// Bounded data on the existing inherited startup lane. Actual source selection
/// and the Host's same affine original debit precede child spawn and this DTO.
/// No h2 Origin/generation is fabricated before the real connection exists.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeWorkerProcessSourceGrant {
    pub version: u32,
    pub process_epoch: String,
    pub connection_epoch: u64,
    pub launch_nonce: String,
    pub original_nonce: [u8; 32],
    pub source_profile_digest: [u8; 32],
    pub partition_bytes: [u64; 3],
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessSourceError {
    Version,
    Identity,
    Profile,
    Capacity,
}
impl NativeWorkerProcessSourceGrant {
    /// Allocation-free exact comparison against independently compiled source
    /// requirements and this actual inherited launch/epoch, never peer prices.
    pub fn validate_for(
        &self,
        expected: NativeWorkerProcessSourceRequirements,
        process_epoch: &str,
        connection_epoch: u64,
        launch_nonce: &str,
    ) -> Result<(), ProcessSourceError> {
        expected.validate()?;
        if self.version != PROCESS_SOURCE_VERSION {
            return Err(ProcessSourceError::Version);
        }
        if !crate::grpc::valid_wire_id(process_epoch, crate::MAX_ID_BYTES)
            || connection_epoch == 0
            || !crate::grpc::valid_sha256_hex(launch_nonce)
            || self.process_epoch != process_epoch
            || self.connection_epoch != connection_epoch
            || self.launch_nonce != launch_nonce
            || self.original_nonce == [0; 32]
        {
            return Err(ProcessSourceError::Identity);
        }
        if self.source_profile_digest != expected.digest
            || self
                .partition_bytes
                .into_iter()
                .zip(expected.parts)
                .any(|(actual, source)| usize::try_from(actual).ok() != Some(source))
        {
            return Err(ProcessSourceError::Profile);
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inherited_process_original_rejects_changed_epoch_nonce_profile_and_parts() {
        let source = NativeWorkerProcessSourceRequirements {
            digest: [7; 32],
            parts: [1, 2, 3],
            shared_ipc_bytes: 1,
        };
        let grant = NativeWorkerProcessSourceGrant {
            version: 1,
            process_epoch: "worker-1".into(),
            connection_epoch: 3,
            launch_nonce: "a".repeat(64),
            original_nonce: [9; 32],
            source_profile_digest: source.digest,
            partition_bytes: [1, 2, 3],
        };
        let check = |g: &NativeWorkerProcessSourceGrant| {
            g.validate_for(source, "worker-1", 3, &"a".repeat(64))
        };
        assert_eq!(check(&grant), Ok(()));
        let mut invalid_ipc = source;
        invalid_ipc.shared_ipc_bytes = source.parts[2] + 1;
        assert_eq!(invalid_ipc.validate(), Err(ProcessSourceError::Capacity));
        invalid_ipc.shared_ipc_bytes = 0;
        assert_eq!(invalid_ipc.validate(), Err(ProcessSourceError::Capacity));
        let mut changed = grant.clone();
        changed.connection_epoch += 1;
        assert_eq!(check(&changed), Err(ProcessSourceError::Identity));
        let mut changed = grant.clone();
        changed.original_nonce = [0; 32];
        assert_eq!(check(&changed), Err(ProcessSourceError::Identity));
        let mut changed = grant.clone();
        changed.partition_bytes.swap(0, 1);
        assert_eq!(check(&changed), Err(ProcessSourceError::Profile));
        let mut changed = grant;
        changed.source_profile_digest = [8; 32];
        assert_eq!(check(&changed), Err(ProcessSourceError::Profile));
    }
}
