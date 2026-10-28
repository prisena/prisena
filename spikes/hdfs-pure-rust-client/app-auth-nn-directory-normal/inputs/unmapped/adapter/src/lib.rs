//! Production-only finite normal directory adapter. No executable or IO default.
//!
//! The caller must supply real, original-operation Control and HostIo owners,
//! original paid raw keytab input, runtime/task/controller payments and exact
//! source/Root authorization. Generic seams deliberately have no always-live,
//! synthetic funding, credential or clock implementation here.
#![forbid(unsafe_code)]

pub mod account;
pub mod owned;

use account::OperationAccount;
use krb5::host::{CredentialFacts, HostIo};
use prisena_hdfs_auth::{AcquisitionLimits, confirm_keytab, prepare};
use prisena_hdfs_contract::{HdfsAbsolutePath, HdfsConnectionConfigV1};
use prisena_hdfs_nn::{
    CheckProof, CloseReport, ConnectionAllowance, Control, DiscoveryScope, EntryKind, Limits,
    NameNodeBinding, NnClient, Progress, TraversalEntryCeilings,
};
use std::net::SocketAddr;
use std::time::Duration;

const MIB: usize = 1024 * 1024;
const KERBEROS_LIMIT: usize = 16 * MIB;
const FILE_BYTES: u64 = 346_300;
const ORIGINAL_ENTRY_CEILINGS: TraversalEntryCeilings = TraversalEntryCeilings {
    max_inspected_entries: 16,
    max_directory_entries: 16,
};
const EXACT_CONNECTION_ALLOWANCE: ConnectionAllowance = ConnectionAllowance {
    max_calls: 2,
    max_stream_bytes: 4 * MIB as u64,
    max_admitted_logical_bytes: MIB as u64,
};

/// Fixed categories only; no peer text, principals, original paths or secrets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Scope,
    Account,
    Authentication,
    NameNode,
    Oracle,
    Spending,
    Retirement,
}
pub type Result<T> = std::result::Result<T, Failure>;

/// Actual dimensions and native directory observations only. No credential,
/// directory owner, cursor or owned source string escapes in this value.
pub struct Evidence {
    pub selected_services: usize,
    pub actual_kdc_exchanges: usize,
    pub kdc_logical_request_bytes: u64,
    pub kdc_logical_reply_bytes: u64,
    pub check: CheckProof,
    pub check_application_calls: u32,
    pub completed: Progress,
    pub close: CloseReport,
    pub directory_file_id: Option<u64>,
    pub directory_modified_millis: u64,
    pub entry_file_id: Option<u64>,
    pub entry_modified_millis: u64,
    pub entry_permission: u16,
    pub entry_count: usize,
    pub original_entry_ceilings: TraversalEntryCeilings,
    pub original_connection_allowance: ConnectionAllowance,
    pub kerberos_limit_bytes: usize,
    pub operation_kerberos_peak_bytes: usize,
    pub operation_live_after_owned_work: account::Live,
    pub external_spending_delta: account::SpendingSnapshot,
}

fn credential20(facts: CredentialFacts) -> bool {
    facts.ticket_enctype == 20
        && (1..=16_384).contains(&facts.ticket_bytes)
        && facts.session_key_enctype == 20
        && facts.session_key_bytes == 32
}

/// Real confirm→prepare→begin→run, followed by the actual paid NN V2 path.
///
/// `operation` is the original discovery OperationAccount created before input,
/// queueing and KDC work. The caller retains that account, paid raw bytes and its
/// real Control/HostIo owner outside this future through actual retirement. The
/// same operation is required for `io`'s actual KDC byte/socket/reply payments;
/// the HostIo trait cannot mechanically attest this association. Until a concrete
/// native caller is source-bound, this is an explicit integration obligation.
/// The unchanged 16 MiB Kerberos sublimit is enforced by the real account.
pub async fn authenticate_and_list<C: Control, I: HostIo>(
    config: &HdfsConnectionConfigV1,
    raw_keytab: &[u8],
    scope: DiscoveryScope<'_>,
    operation: &OperationAccount,
    control: &C,
    io: &I,
) -> Result<Evidence> {
    operation.checkpoint().map_err(|_| Failure::Account)?;
    control.checkpoint().map_err(|_| Failure::Scope)?;
    if scope.mounted_root.absolute_path().as_str() != "/fixture"
        || scope.id.root_generation == 0
        || scope.id.authorization_nonce == [0; 16]
    {
        return Err(Failure::Scope);
    }
    let before = operation.snapshot();
    if before.accounting_fault || before.assigned.nn_connections != 0 {
        return Err(Failure::Account);
    }
    let confirmed = confirm_keytab(config.client_principal(), raw_keytab)
        .map_err(|_| Failure::Authentication)?;
    let selected = [config.namenode()];
    let preparation_funding = operation.preparation_funding();
    let mut prepared = prepare(config, raw_keytab, &selected, &preparation_funding)
        .map_err(|_| Failure::Authentication)?;
    if prepared.key_confirmation() != confirmed
        || prepared.selected_count() != 1
        || prepared.unique_service_count() != 1
    {
        return Err(Failure::Authentication);
    }
    let mut acquisition = prepared
        .begin(
            io,
            operation,
            AcquisitionLimits {
                deadline: operation.deadline(),
                max_exchanges: 8,
                max_logical_bytes: MIB as u64,
                lifetime: Duration::from_secs(300),
            },
        )
        .map_err(|_| Failure::Authentication)?;
    let services = acquisition
        .run()
        .await
        .map_err(|_| Failure::Authentication)?;
    drop(acquisition);
    drop(prepared);
    drop(preparation_funding);
    if services.len() != 1
        || services.binding(0) != Some(config.namenode())
        || services.key_confirmation() != confirmed
        || !credential20(services.tgt_facts())
        || !credential20(services.facts(0).ok_or(Failure::Authentication)?)
    {
        return Err(Failure::Authentication);
    }
    let auth_progress = services.progress();
    let credential = services.credential(0).ok_or(Failure::Authentication)?;
    let numeric = SocketAddr::new(
        config
            .namenode()
            .endpoint()
            .ip_addr()
            .ok_or(Failure::Scope)?,
        config.namenode().endpoint().port(),
    );
    if numeric != SocketAddr::from(([127, 0, 0, 1], 19100)) {
        return Err(Failure::Scope);
    }
    let funding = operation
        .begin_nn(EXACT_CONNECTION_ALLOWANCE)
        .map_err(|_| Failure::Account)?;
    let mut client = NnClient::connect(
        NameNodeBinding { config, numeric },
        Some(scope),
        credential,
        control,
        &funding,
        Limits {
            deadline: operation.deadline(),
            connection: EXACT_CONNECTION_ALLOWANCE,
            traversal_entries: ORIGINAL_ENTRY_CEILINGS,
        },
    )
    .await
    .map_err(|_| Failure::NameNode)?;
    let check = client.check_proof().map_err(|_| Failure::NameNode)?;
    if check.progress.admitted_calls != 0
        || check.progress.logical_response_bytes != 0
        || check.progress.admitted_logical_response_bytes != 0
        || !check.auth_conf_selected
        || check.message_key_enctype != 20
        || check.expected_encryption_key_bytes != 32
        || check.requested_flags != 62
    {
        return Err(Failure::Oracle);
    }
    let path = HdfsAbsolutePath::new("/fixture").map_err(|_| Failure::Scope)?;
    let directory = client
        .open_directory(&path)
        .await
        .map_err(|_| Failure::NameNode)?;
    if directory.path() != &path
        || directory.scope() != scope.id
        || directory.observed_file_id().is_none_or(|n| n == 0)
        || directory.observed_modified_millis() == 0
    {
        return Err(Failure::Oracle);
    }
    let directory_file_id = directory.observed_file_id();
    let directory_modified_millis = directory.observed_modified_millis();
    let batch = client
        .list_first(directory)
        .await
        .map_err(|_| Failure::NameNode)?;
    if batch.entry_count() != 1 || batch.server_remaining_entries() != 0 {
        return Err(Failure::Oracle);
    }
    let pages = batch.into_pages(&funding).map_err(|_| Failure::NameNode)?;
    if pages.next_page.is_some()
        || pages.next_server.is_some()
        || pages.page.entries().len() != 1
        || pages.page.scope() != scope.id
        || pages.page.directory() != &path
        || pages.page.server_remaining_entries() != 0
    {
        return Err(Failure::Oracle);
    }
    let entry = &pages.page.entries()[0];
    if entry.name != "pure-rust.parquet"
        || entry.path.as_ref().map(HdfsAbsolutePath::as_str) != Some("/fixture/pure-rust.parquet")
        || entry.kind != EntryKind::RegularFileHint
        || entry.length != FILE_BYTES
        || entry.modified_millis == 0
        || entry.file_id.is_none_or(|n| n == 0)
        || entry.permission > 0o7777
    {
        return Err(Failure::Oracle);
    }
    let entry_file_id = entry.file_id;
    let entry_modified_millis = entry.modified_millis;
    let entry_permission = entry.permission;
    drop(pages);
    let completed = client.progress();
    if completed.admitted_calls != 2
        || completed.inspected_entries != 1
        || completed.logical_response_bytes == 0
        || completed.admitted_logical_response_bytes != completed.logical_response_bytes
    {
        return Err(Failure::Oracle);
    }
    let close = client.close();
    if !close.stream_owner_released || !close.shutdown_requested_successfully {
        return Err(Failure::Retirement);
    }
    drop(funding);
    drop(services);
    // Publication still needs the original account/global/Root gate after all
    // retirement callbacks; a local snapshot alone cannot clear an outer fault.
    operation.checkpoint().map_err(|_| Failure::Account)?;
    control.checkpoint().map_err(|_| Failure::Scope)?;
    let after = operation.snapshot();
    if after.accounting_fault || after.live != before.live {
        return Err(Failure::Retirement);
    }
    if after.peak.kerberos_bytes > KERBEROS_LIMIT {
        return Err(Failure::Account);
    }
    let delta = spending_delta(after.spent, before.spent)?;
    if delta.nn_calls != u64::from(completed.admitted_calls)
        || delta.nn_sent != completed.sent_stream_bytes
        || delta.nn_received != completed.received_stream_bytes
        || delta.nn_logical_admitted != completed.admitted_logical_response_bytes
        || delta.nn_logical_delivered != completed.logical_response_bytes
        || delta.inspected_entries != u64::from(completed.inspected_entries)
        || delta.kdc_logical_request != auth_progress.request_bytes
        || delta.kdc_logical_reply != auth_progress.reply_bytes
        || delta.kdc_sent == 0
        || delta.kdc_received == 0
    {
        return Err(Failure::Spending);
    }
    Ok(Evidence {
        selected_services: 1,
        actual_kdc_exchanges: auth_progress.exchanges,
        kdc_logical_request_bytes: auth_progress.request_bytes,
        kdc_logical_reply_bytes: auth_progress.reply_bytes,
        check,
        check_application_calls: check.progress.admitted_calls,
        completed,
        close,
        directory_file_id,
        directory_modified_millis,
        entry_file_id,
        entry_modified_millis,
        entry_permission,
        entry_count: 1,
        original_entry_ceilings: ORIGINAL_ENTRY_CEILINGS,
        original_connection_allowance: EXACT_CONNECTION_ALLOWANCE,
        kerberos_limit_bytes: KERBEROS_LIMIT,
        operation_kerberos_peak_bytes: after.peak.kerberos_bytes,
        operation_live_after_owned_work: after.live,
        external_spending_delta: delta,
    })
}

fn spending_delta(
    after: account::SpendingSnapshot,
    before: account::SpendingSnapshot,
) -> Result<account::SpendingSnapshot> {
    let subtract = |a: u64, b: u64| a.checked_sub(b).ok_or(Failure::Spending);
    Ok(account::SpendingSnapshot {
        kdc_sent: subtract(after.kdc_sent, before.kdc_sent)?,
        kdc_received: subtract(after.kdc_received, before.kdc_received)?,
        kdc_logical_request: subtract(after.kdc_logical_request, before.kdc_logical_request)?,
        kdc_logical_reply: subtract(after.kdc_logical_reply, before.kdc_logical_reply)?,
        nn_sent: subtract(after.nn_sent, before.nn_sent)?,
        nn_received: subtract(after.nn_received, before.nn_received)?,
        nn_calls: subtract(after.nn_calls, before.nn_calls)?,
        nn_logical_admitted: subtract(after.nn_logical_admitted, before.nn_logical_admitted)?,
        nn_logical_delivered: subtract(after.nn_logical_delivered, before.nn_logical_delivered)?,
        inspected_entries: subtract(after.inspected_entries, before.inspected_entries)?,
    })
}
