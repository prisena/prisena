//! One finite positive directory interoperability process; never a vault client.
use normal::account::HdfsAggregate;
use normal::owned::{NumericKdc, OriginalControl, read_keytab};
use normal::{Failure, Result};
use prisena_hdfs_contract::{
    DataNodeMappingInput, EndpointInput, HdfsConnectionConfigV1, HdfsMountedRootV1,
    ServiceBindingInput,
};
use prisena_hdfs_nn::{DiscoveryScope, ScopeId};
use prisena_hdfs_nn_normal_adapter_draft as normal;
use rand::RngCore;
use std::ffi::OsStr;
use std::path::Path;
use std::time::{Duration, Instant};

const MIB: usize = 1024 * 1024;
const RUNTIME_QUOTE: usize = 2 * MIB;
const FUTURE_QUOTE: usize = 256 * 1024;

fn configuration() -> Result<HdfsConnectionConfigV1> {
    HdfsConnectionConfigV1::new(
        "PRISENA.DUAL.NORMAL",
        "coexist@PRISENA.DUAL.NORMAL",
        &[EndpointInput {
            host: "127.0.0.1",
            port: 61189,
        }],
        ServiceBindingInput {
            endpoint: EndpointInput {
                host: "127.0.0.1",
                port: 19100,
            },
            principal: "nn/localhost@PRISENA.DUAL.NORMAL",
        },
        &[DataNodeMappingInput {
            advertised: EndpointInput {
                host: "127.0.0.1",
                port: 19966,
            },
            connect: EndpointInput {
                host: "127.0.0.1",
                port: 19968,
            },
            principal: "dn/localhost@PRISENA.DUAL.NORMAL",
        }],
    )
    .map_err(|_| Failure::Scope)
}

fn run() -> Result<String> {
    if !cfg!(all(
        target_arch = "aarch64",
        target_os = "linux",
        target_env = "gnu"
    )) {
        return Err(Failure::Scope);
    }
    // Fixed owned fixture arguments only. Process argv/bootstrap and final public
    // formatting are outside this component's selected-payment test scope.
    let mut args = std::env::args_os();
    let _ = args.next();
    if args.next().as_deref() != Some(OsStr::new("--keytab")) {
        return Err(Failure::Scope);
    }
    let keytab = args.next().ok_or(Failure::Scope)?;
    if Path::new(&keytab) != Path::new("/state/fixture/coexist.keytab")
        || args.next().as_deref() != Some(OsStr::new("--directory"))
        || args.next().as_deref() != Some(OsStr::new("/fixture"))
        || args.next().is_some()
    {
        return Err(Failure::Scope);
    }
    let aggregate = HdfsAggregate::global();
    let original = aggregate.snapshot();
    if original.accounting_fault {
        return Err(Failure::Account);
    }
    // The single original deadline precedes config/input, runtime and KDC work.
    let deadline = Instant::now() + Duration::from_secs(15);
    let root = aggregate.begin_root().map_err(|_| Failure::Account)?;
    let operation = aggregate
        .begin_discovery_operation(&root, deadline)
        .map_err(|_| Failure::Account)?;
    let original_operation_control = operation.snapshot().live;
    let config_payment = operation
        .reserve_kerberos_owned(16 * 1024)
        .map_err(|_| Failure::Account)?;
    let config = configuration()?;
    let mounted = HdfsMountedRootV1::new("/fixture").map_err(|_| Failure::Scope)?;
    let mut nonce = [0u8; 16];
    rand::rngs::OsRng
        .try_fill_bytes(&mut nonce)
        .map_err(|_| Failure::Scope)?;
    if nonce == [0; 16] {
        return Err(Failure::Scope);
    }
    let control = OriginalControl::new(&operation)?;
    let io = NumericKdc::new(&control, &config)?;
    let input = read_keytab(&operation, Path::new(&keytab))?;
    let keytab_bytes = input.len();
    // Generic selected executor infrastructure stays in the original Job domain.
    // This is not a complete hidden-native/runtime memory qualification.
    let runtime_payment = operation
        .reserve_owned(RUNTIME_QUOTE)
        .map_err(|_| Failure::Account)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(|_| Failure::Account)?;
    // Conservatively include the entire mixed auth+NN root future quote in the
    // Kerberos sublimit; never exempt nested crypto state by calling it a task.
    let task_payment = operation
        .reserve_kerberos_task(FUTURE_QUOTE)
        .map_err(|_| Failure::Account)?;
    let future = normal::authenticate_and_list(
        &config,
        input.bytes(),
        DiscoveryScope {
            id: ScopeId {
                root_generation: 1,
                authorization_nonce: nonce,
            },
            mounted_root: &mounted,
        },
        &operation,
        &control,
        &io,
    );
    let concrete_future_bytes = std::mem::size_of_val(&future);
    if concrete_future_bytes > FUTURE_QUOTE {
        return Err(Failure::Account);
    }
    // One directly owned root future; no spawn, background transport or process.
    let outcome = runtime.block_on(future);
    control.cancel();
    drop(task_payment);
    drop(runtime);
    drop(runtime_payment);
    drop(input);
    drop(io);
    drop(control);
    drop(config);
    drop(mounted);
    drop(config_payment);
    let evidence = outcome?;
    operation.checkpoint().map_err(|_| Failure::Account)?;
    let retired = operation.snapshot();
    if retired.accounting_fault
        || retired.live != original_operation_control
        || retired.peak.kerberos_bytes > 16 * MIB
        || prisena_hdfs_mapped_storage::release_failed()
    {
        return Err(Failure::Retirement);
    }
    let selected_peak = retired.peak.bytes;
    let kerberos_peak = retired.peak.kerberos_bytes;
    let task_peak = retired.peak.tasks;
    if task_peak != 1 {
        return Err(Failure::Retirement);
    }
    operation.close_admission();
    drop(operation);
    drop(root);
    let after = aggregate.snapshot();
    if after.accounting_fault
        || after.live != original.live
        || prisena_hdfs_mapped_storage::release_failed()
    {
        return Err(Failure::Retirement);
    }
    // Fixed bounded public scalars. No source tokens, keytab payload, peer text,
    // private stdout/stderr or credentials are serialized. This print is outside
    // the already retired component account; it is not native Job account-zero.
    Ok(format!(
        concat!(
            "{{\"schema\":\"prisena-app-auth-nn-directory-normal-v1\",\"passed\":true,",
            "\"clientTarget\":\"aarch64-unknown-linux-gnu\",\"applicationAuthLeafUsed\":true,",
            "\"callerClassificationRevision\":\"b\",\"selectedCallerKerberosOwnedCharged\":true,",
            "\"completeNativeKerberosClassificationAcceptance\":false,\"priorMacosCompleteWorkingProofInherited\":false,",
            "\"applicationNnLeafUsed\":true,\"realOriginalOperationAccountUsed\":true,",
            "\"originalDeadlineUsed\":true,\"selectedServices\":{},\"keytabFileBytes\":{},",
            "\"actualKdcExchanges\":{},\"actualKdcSentBytes\":{},\"actualKdcReceivedBytes\":{},",
            "\"kdcLogicalRequestBytes\":{},\"kdcLogicalReplyBytes\":{},",
            "\"allTicketAndSessionEnctypes20\":true,\"nnMessageKeyEnctype\":{},\"expectedEncryptionKeyBytes\":{},",
            "\"nnRequestedFlags\":{},\"acceptorSubkeyObserved\":{},\"authConfSelected\":{},",
            "\"checkApplicationRpcCalls\":{},\"directoryApplicationRpcCalls\":{},",
            "\"directoryLiteralPathVerified\":true,\"entryLiteralPathVerified\":true,\"entryCount\":{},",
            "\"entryFileBytes\":346300,\"directoryFileId\":{},\"directoryModifiedMillis\":{},",
            "\"entryFileId\":{},\"entryModifiedMillis\":{},\"entryPermission\":{},",
            "\"actualNnSentBytes\":{},\"actualNnReceivedBytes\":{},\"admittedLogicalBytes\":{},",
            "\"deliveredLogicalBytes\":{},\"inspectedEntries\":{},\"nnPrivacyRecords\":{},",
            "\"streamOwnerReleased\":{},\"shutdownRequestedSuccessfully\":{},",
            "\"kerberosLimitBytes\":{},\"operationKerberosPeakBytes\":{},\"operationSelectedPeakBytes\":{},",
            "\"runtimeSelectedQuoteBytes\":{},\"workFutureSelectedQuoteBytes\":{},\"concreteWorkFutureBytes\":{},",
            "\"actualOwnedRootFutureCount\":{},\"operationReturnedToControlBaseline\":true,",
            "\"aggregateReturnedToOriginalBaseline\":true,\"aggregateOriginalBaselineBytes\":{},",
            "\"physicalAllocatorOrRssAcceptance\":false,\"nativeApplicationAcceptance\":false}}"
        ),
        evidence.selected_services,
        keytab_bytes,
        evidence.actual_kdc_exchanges,
        evidence.external_spending_delta.kdc_sent,
        evidence.external_spending_delta.kdc_received,
        evidence.kdc_logical_request_bytes,
        evidence.kdc_logical_reply_bytes,
        evidence.check.message_key_enctype,
        evidence.check.expected_encryption_key_bytes,
        evidence.check.requested_flags,
        evidence.check.acceptor_subkey,
        evidence.check.auth_conf_selected,
        evidence.check_application_calls,
        evidence.completed.admitted_calls,
        evidence.entry_count,
        evidence.directory_file_id.ok_or(Failure::Oracle)?,
        evidence.directory_modified_millis,
        evidence.entry_file_id.ok_or(Failure::Oracle)?,
        evidence.entry_modified_millis,
        evidence.entry_permission,
        evidence.completed.sent_stream_bytes,
        evidence.completed.received_stream_bytes,
        evidence.completed.admitted_logical_response_bytes,
        evidence.completed.logical_response_bytes,
        evidence.completed.inspected_entries,
        evidence.completed.received_private_records,
        evidence.close.stream_owner_released,
        evidence.close.shutdown_requested_successfully,
        evidence.kerberos_limit_bytes,
        kerberos_peak,
        selected_peak,
        RUNTIME_QUOTE,
        FUTURE_QUOTE,
        concrete_future_bytes,
        task_peak,
        original.live.bytes,
    ))
}
fn main() {
    match run() {
        Ok(value) => println!("{value}"),
        Err(error) => {
            let code = match error {
                Failure::Scope => "scope",
                Failure::Account => "account",
                Failure::Authentication => "authentication",
                Failure::NameNode => "namenode",
                Failure::Oracle => "oracle",
                Failure::Spending => "spending",
                Failure::Retirement => "retirement",
            };
            println!(
                "{{\"schema\":\"prisena-app-auth-nn-directory-normal-v1\",\"passed\":false,\"errorCode\":\"{code}\"}}"
            );
            std::process::exit(1);
        }
    }
}
