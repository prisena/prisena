//! One finite positive native HDFS interoperability run against an owned fixture.
//! This binary combines the test Host and reader, not a production authority boundary.
mod auth;
mod dn;
mod error;
mod file;
mod host_io;
mod nn;
mod wire;

use error::{Error, Result};
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

const ORACLE_SHA: &str = "78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588";
const FILE_BYTES: usize = 346300;
const RANGES: [(u64, u64); 5] = [(0, 4), (17, 1025), (65520, 32), (131056, 64), (346292, 8)];

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn oracle(path: &Path) -> Result<Vec<u8>> {
    if path != Path::new("/input/oracle.parquet") {
        return Err(Error("oracle-path"));
    }
    let before = fs::symlink_metadata(path).map_err(|_| Error("oracle-stat"))?;
    if !before.file_type().is_file() || before.len() != FILE_BYTES as u64 {
        return Err(Error("oracle-shape"));
    }
    let bytes = fs::read(path).map_err(|_| Error("oracle-read"))?;
    let after = fs::symlink_metadata(path).map_err(|_| Error("oracle-stat"))?;
    if bytes.len() != FILE_BYTES
        || before.dev() != after.dev()
        || before.ino() != after.ino()
        || before.len() != after.len()
        || before.mode() != after.mode()
        || before.mtime() != after.mtime()
        || before.mtime_nsec() != after.mtime_nsec()
        || sha256(&bytes) != ORACLE_SHA
    {
        return Err(Error("oracle-identity"));
    }
    Ok(bytes)
}

fn verified(e: &auth::CredentialEvidence) -> bool {
    e.ticket_enctype == 20
        && e.session_key_enctype == 20
        && e.session_key_bytes == 32
        && e.ticket_bytes > 0
        && e.ticket_bytes <= 16384
        && e.client_identity_bound
        && e.reported_server_identity_bound
        && e.ticket_server_identity_bound
        && e.valid_at_acquisition
}

fn execute(keytab: &Path, oracle_path: &Path, path: &str) -> Result<String> {
    if !cfg!(all(
        target_arch = "aarch64",
        target_os = "linux",
        target_env = "gnu"
    )) {
        return Err(Error("client-target"));
    }
    if path != "/fixture/pure-rust.parquet" {
        return Err(Error("file-path"));
    }
    let expected = oracle(oracle_path)?;
    let config = auth::configuration()?;
    let credentials = auth::acquire(keytab, &config)?;
    let funding = credentials.funding_observer();
    let auth = &credentials.evidence;
    if !verified(&auth.tgt)
        || !verified(&auth.nn)
        || !verified(&auth.dn)
        || !(2..=46080).contains(&auth.keytab_file_bytes)
        || auth.keytab_entry_count != 1
        || auth.keytab_selected_ordinal != 0
        || auth.selected_binding_count != 2
        || auth.unique_service_count != 2
        || auth.keytab_kvno != 1
        || auth.keytab_key_enctype != 20
        || auth.keytab_key_bytes != 32
        || !auth.keytab_identity_bound
        || !auth.keytab_file_identity_stable
    {
        return Err(Error("auth-evidence"));
    }
    let mut nn = nn::NnClient::connect(credentials.nn()?, credentials.connection_payment()?)?;
    let file_funding = file::FileFunding::new(funding.clone());
    let mounted_root = prisena_hdfs_contract::HdfsMountedRootV1::new("/fixture")
        .map_err(|_| Error("file-mounted-root"))?;
    let file_path = prisena_hdfs_contract::HdfsAbsolutePath::new(path)
        .map_err(|_| Error("file-literal-path"))?;
    let before = nn.locate(&file_path, &mounted_root, &config, &file_funding)?;
    if before.content().length() != FILE_BYTES as u64
        || before.content().block_count() != 6
        || before.private_access().block_count() != 6
    {
        return Err(Error("file-cohort"));
    }
    let mut stats = dn::Stats::new();
    let mut full = Vec::with_capacity(FILE_BYTES);
    for ordinal in 0..before.content().block_count() {
        let block = before
            .content()
            .block(ordinal)
            .ok_or(Error("file-content-block"))?;
        let expected_block_length = if ordinal < 5 { 65536 } else { 18620 };
        if block.offset != (ordinal as u64) * 65536 || block.length != expected_block_length {
            return Err(Error("file-block-cohort"));
        }
        full.extend_from_slice(&file::read_block(
            &before,
            ordinal,
            0,
            block.length,
            &credentials,
            &mut stats,
        )?);
    }
    let full_hash = sha256(&full);
    if full != expected || full_hash != ORACLE_SHA {
        return Err(Error("full-file-comparison"));
    }
    let mut range_bytes = 0usize;
    for (offset, length) in RANGES {
        let end = offset.checked_add(length).ok_or(Error("range-bound"))?;
        let mut actual = Vec::with_capacity(length as usize);
        for ordinal in 0..before.content().block_count() {
            let block = before
                .content()
                .block(ordinal)
                .ok_or(Error("file-content-block"))?;
            let start = offset.max(block.offset);
            let stop = end.min(block.offset + block.length);
            if start < stop {
                actual.extend_from_slice(&file::read_block(
                    &before,
                    ordinal,
                    start - block.offset,
                    stop - start,
                    &credentials,
                    &mut stats,
                )?);
            }
        }
        let expected_range = expected
            .get(offset as usize..end as usize)
            .ok_or(Error("range-oracle-bound"))?;
        if actual != expected_range {
            return Err(Error("range-comparison"));
        }
        range_bytes += actual.len();
    }
    let after = nn.locate(&file_path, &mounted_root, &config, &file_funding)?;
    if !before.content().same_content(after.content()) {
        return Err(Error("metadata-changed"));
    }
    let (observations, observed_bytes, inspected_blocks, copied_blocks) = file_funding.counts();
    if observations != 2
        || observed_bytes == 0
        || inspected_blocks != 12
        || copied_blocks != 12
        || prisena_hdfs_mapped_storage::release_failed()
    {
        return Err(Error("file-observation-evidence"));
    }
    let context = nn.observation()?;
    let nn_records = nn.privacy_records();
    let located_rpc_calls = nn.located_rpc_calls();
    if context.message_key_enctype != 20
        || context.expected_encryption_key_bytes != 32
        || context.requested_flags != 62
        || stats.message_key_enctype != 20
        || stats.expected_key_bytes != 32
        || stats.requested_flags != 62
        || stats.ops != 13
        || stats.eof != 13
        || range_bytes != 1133
        || located_rpc_calls != 2
        || nn.metadata_wire_bytes() == 0
        || nn_records == 0
        || nn_records > 4096
        || stats.privacy_records == 0
        || stats.privacy_records > 4096
        || stats.packets == 0
        || stats.packets > 4096
        || stats.data_bytes < FILE_BYTES + range_bytes
        || stats.data_bytes > 2097152
        || stats.crc_chunks == 0
        || stats.crc_chunks > 4096
    {
        return Err(Error("read-evidence-cohort"));
    }
    nn.close()?;
    let summary = format!(
        concat!(
            "{{\"schema\":\"prisena-app-auth-file-normal-hdfs-read-v1\",\"passed\":true,",
            "\"clientImplementation\":\"prisena-hdfs-auth-0.1.0-checked-host\",\"clientTarget\":\"aarch64-unknown-linux-gnu\",",
            "\"tgtTicketEnctype\":{},\"tgtSessionEnctype\":{},\"nnTicketEnctype\":{},\"nnSessionEnctype\":{},",
            "\"dnTicketEnctype\":{},\"dnSessionEnctype\":{},\"nnMessageKeyEnctype\":{},\"dnMessageKeyEnctype\":{},",
            "\"expectedEncryptionKeyBytes\":{},\"nnRequestedFlags\":{},\"dnRequestedFlags\":{},",
            "\"fileBytes\":{},\"fileBlocks\":{},\"rangeCases\":{},\"rangeBytes\":{},",
            "\"dnReadOps\":{},\"eofConnections\":{},\"fullFileSha256\":\"{}\",",
            "\"ticketIdentitiesVerified\":true,\"fullFileEqual\":true,",
            "\"nativeHdfs\":true,\"stockFallbackUsed\":false,\"dnPacketCount\":{},\"dnDataBytes\":{},",
            "\"crc32cChunksVerified\":{},\"nnPrivacyRecords\":{},\"dnPrivacyRecords\":{},",
            "\"checkedProviderUsed\":true,\"externalHostIoUsed\":true,\"applicationAuthLeafUsed\":true,\"nativeKeytabAdmissionUsed\":true,",
            "\"applicationFileObservationLeafUsed\":true,\"applicationMappedStorageUsed\":true,",
            "\"singleLocatedFileInfoPerObservation\":true,\"needBlockToken\":true,\"completeContentWitnessStable\":true,",
            "\"locatedFileInfoRpcCalls\":{},\"fileObservations\":{},\"fileObservationLogicalBytes\":{},\"fileContentBlocksInspected\":{},\"fileContentBlocksCopied\":{},",
            "\"selectedBindings\":{},\"uniqueServices\":{},\"selectedKeyOrdinal\":{},\"actualHostIoExchanges\":{},\"actualHostIoBytes\":{}}}"
        ),
        auth.tgt.ticket_enctype,
        auth.tgt.session_key_enctype,
        auth.nn.ticket_enctype,
        auth.nn.session_key_enctype,
        auth.dn.ticket_enctype,
        auth.dn.session_key_enctype,
        context.message_key_enctype,
        stats.message_key_enctype,
        context.expected_encryption_key_bytes,
        context.requested_flags,
        stats.requested_flags,
        full.len(),
        before.content().block_count(),
        RANGES.len(),
        range_bytes,
        stats.ops,
        stats.eof,
        full_hash,
        stats.packets,
        stats.data_bytes,
        stats.crc_chunks,
        nn_records,
        stats.privacy_records,
        located_rpc_calls,
        observations,
        observed_bytes,
        inspected_blocks,
        copied_blocks,
        auth.selected_binding_count,
        auth.unique_service_count,
        auth.keytab_selected_ordinal,
        auth.host_io_exchanges,
        auth.host_io_bytes
    );
    // NN close consumes its paid owner; all DN owners have returned. Retire the
    // service set before checking the same original local reservation ledger.
    drop(after);
    drop(before);
    if prisena_hdfs_mapped_storage::release_failed() {
        return Err(Error("file-mapping-retirement"));
    }
    drop(credentials);
    let (live, peak) = funding.snapshot();
    if live != 0 || peak == 0 || peak > host_io::MAX_RESERVED_BYTES {
        return Err(Error("auth-owner-payment-retirement"));
    }
    let body = summary
        .strip_suffix('}')
        .ok_or(Error("public-summary-shape"))?;
    Ok(format!(
        "{body},\"selectedReservationLimitBytes\":{},\"selectedReservationPeakBytes\":{},\"selectedReservationLiveAfterOwnerDropBytes\":{}}}",
        host_io::MAX_RESERVED_BYTES,
        peak,
        live
    ))
}

fn run() -> Result<String> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() == 2 && args[1] == "--build-info" {
        return Ok("{\"schema\":\"prisena-pure-rust-client-build-v1\",\"target\":\"aarch64-unknown-linux-gnu\"}".into());
    }
    if args.len() != 7 || args[1] != "--keytab" || args[3] != "--oracle" || args[5] != "--file" {
        return Err(Error("fixed-arguments"));
    }
    execute(
        Path::new(&args[2]),
        Path::new(&args[4]),
        args[6].to_str().ok_or(Error("file-path-utf8"))?,
    )
}

fn main() {
    match run() {
        Ok(summary) => println!("{summary}"),
        Err(Error(code)) => {
            println!(
                "{{\"schema\":\"prisena-app-auth-file-normal-hdfs-read-v1\",\"passed\":false,\"errorCode\":\"{code}\"}}"
            );
            std::process::exit(1);
        }
    }
}
