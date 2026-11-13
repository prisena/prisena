use super::*;

fn grant() -> FormatPartitionGrant {
    FormatPartitionGrant {
        source: FrozenSource {
            correlation: Correlation {
                launch_nonce: [1; 32],
                reader_epoch: [2; 32],
                format_worker_epoch: [3; 32],
                format_worker_readiness: [4; 32],
                job: [5; 32],
                connection: [6; 32],
                binding: [7; 32],
                source: [8; 32],
                source_readiness: [9; 32],
                witness_fingerprint: [10; 32],
                credential_generation: [11; 32],
                funding_partition: [12; 32],
                connection_revision: 1,
            },
            length: 4096,
            operation_deadline_ns: 100,
            generation_deadline_ns: 100,
            remaining_range_requests: 8,
            remaining_ipc_stream_bytes: 1024 * 1024,
        },
        partition_nonce: [13; 32],
        format_bytes: 16 * 1024 * 1024,
        quarantine_bytes: 8 * 1024 * 1024,
        ipc_live_bytes: 8 * 1024 * 1024,
        owned_tasks: 2,
        queued_operations: 1,
    }
}
fn receipt(grant: &FormatPartitionGrant) -> HostCompletionReceipt {
    HostCompletionReceipt {
        correlation: grant.source.correlation,
        partition_nonce: grant.partition_nonce,
        partition_digest: grant.digest().unwrap(),
        receipt_nonce: [14; 32],
        failure: None,
    }
}
fn release(grant: &FormatPartitionGrant) -> ReaderAliasesReleased {
    ReaderAliasesReleased {
        correlation: grant.source.correlation,
        partition_nonce: grant.partition_nonce,
        partition_digest: grant.digest().unwrap(),
        release_nonce: [15; 32],
    }
}

#[test]
fn separate_fixed_frames_bind_the_complete_original_partition() {
    let grant = grant();
    let mut partition = [0; PARTITION_GRANT_BYTES];
    grant.encode(&mut partition).unwrap();
    assert_eq!(FormatPartitionGrant::decode(&partition, 1).unwrap(), grant);
    let receipt = receipt(&grant);
    let mut completed = [0; COMPLETION_RECEIPT_BYTES];
    receipt.encode(&mut completed, &grant).unwrap();
    assert_eq!(
        HostCompletionReceipt::decode(&completed, &grant, 1).unwrap(),
        receipt
    );
    let released = release(&grant);
    let mut closed = [0; ALIAS_RELEASE_BYTES];
    released.encode(&mut closed, &grant).unwrap();
    assert_eq!(
        ReaderAliasesReleased::decode(&closed, &grant).unwrap(),
        released
    );
    // Same extent never means interchangeable messages or shared endpoints.
    assert!(HostCompletionReceipt::decode(&closed, &grant, 1).is_err());
    assert!(ReaderAliasesReleased::decode(&completed, &grant).is_err());
    assert!(FormatPartitionGrant::decode(&completed, 1).is_err());
    let mut other = grant;
    other.source.correlation.format_worker_readiness[0] ^= 1;
    assert!(HostCompletionReceipt::decode(&completed, &other, 1).is_err());
    other = grant;
    other.format_bytes += 1;
    assert!(ReaderAliasesReleased::decode(&closed, &other).is_err());
}

#[test]
fn success_is_deadline_bound_but_real_late_alias_release_remains_decodable() {
    let grant = grant();
    let mut completed = [0; COMPLETION_RECEIPT_BYTES];
    let mut result = receipt(&grant);
    result.encode(&mut completed, &grant).unwrap();
    assert!(HostCompletionReceipt::decode(&completed, &grant, 100).is_err());
    result.failure = Some(reader_range::Failure::Expired);
    result.encode(&mut completed, &grant).unwrap();
    assert_eq!(
        HostCompletionReceipt::decode(&completed, &grant, 101).unwrap(),
        result
    );
    let mut closed = [0; ALIAS_RELEASE_BYTES];
    release(&grant).encode(&mut closed, &grant).unwrap();
    assert!(ReaderAliasesReleased::decode(&closed, &grant).is_ok());
}

#[test]
fn fixed_extents_reserved_fields_and_checked_amounts_refuse_before_import() {
    let grant = grant();
    let mut bytes = [0; PARTITION_GRANT_BYTES];
    grant.encode(&mut bytes).unwrap();
    for length in 0..PARTITION_GRANT_BYTES {
        assert!(FormatPartitionGrant::decode(&bytes[..length], 1).is_err());
    }
    for position in [0, 4, 12, 14, 16, PARTITION_GRANT_BYTES - 1] {
        let mut changed = bytes;
        changed[position] ^= 1;
        assert!(FormatPartitionGrant::decode(&changed, 1).is_err());
    }
    for (format, quarantine, ipc) in [
        (0, 1, 1),
        (u64::MAX, 1, 1),
        (128 * 1024 * 1024, 1, 1),
        (1, 1, 3),
    ] {
        let mut changed = grant;
        changed.format_bytes = format;
        changed.quarantine_bytes = quarantine;
        changed.ipc_live_bytes = ipc;
        assert!(changed.encode(&mut bytes).is_err());
    }
    let mut changed = grant;
    changed.partition_nonce = [0; 32];
    assert!(changed.encode(&mut bytes).is_err());
    changed = grant;
    changed.owned_tasks = 17;
    assert!(changed.encode(&mut bytes).is_err());
    changed = grant;
    changed.queued_operations = 9;
    assert!(changed.encode(&mut bytes).is_err());
}

#[test]
fn work_retirement_binds_the_original_partition_without_settling_values() {
    let grant = grant();
    let retired = ReaderWorkRetired {
        correlation: grant.source.correlation,
        partition_nonce: grant.partition_nonce,
        partition_digest: grant.digest().unwrap(),
        work_nonce: [16; 32],
    };
    let mut bytes = [0; WORK_RETIRED_BYTES];
    retired.encode(&mut bytes, &grant).unwrap();
    assert_eq!(ReaderWorkRetired::decode(&bytes, &grant).unwrap(), retired);
    assert!(ReaderAliasesReleased::decode(&bytes, &grant).is_err());
    assert!(HostCompletionReceipt::decode(&bytes, &grant, 1).is_err());
    for length in 0..WORK_RETIRED_BYTES {
        assert!(ReaderWorkRetired::decode(&bytes[..length], &grant).is_err());
    }
    for position in [0, 4, 12, 14, 16, WORK_RETIRED_BYTES - 1] {
        let mut changed = bytes;
        changed[position] ^= 1;
        assert!(ReaderWorkRetired::decode(&changed, &grant).is_err());
    }
    let mut other = grant;
    other.source.correlation.format_worker_epoch[0] ^= 1;
    assert!(ReaderWorkRetired::decode(&bytes, &other).is_err());
    other = grant;
    other.quarantine_bytes += 1;
    assert!(ReaderWorkRetired::decode(&bytes, &other).is_err());
    let mut invalid = retired;
    invalid.work_nonce = [0; 32];
    assert!(invalid.encode(&mut bytes, &grant).is_err());
    invalid.work_nonce = grant.partition_nonce;
    assert!(invalid.encode(&mut bytes, &grant).is_err());
}
