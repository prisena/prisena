//! Closed actual fixed epoch stages. These source quantities are not a
//! descriptor grant, original account, Body payment, Source/Ready or receipt.
use super::{NativeConnectionControlIdentity, WorkerConnectionError as E};
use bytes::native_funding::{
    AllocationRequest, Charge, IpcCharge, IpcSubshare, RequestedLayout, Role,
};
use std::alloc::Layout;
/// Source-selected one-time physical obligation. Local/remote have separate
/// actual constructors and affine tokens even though their layouts match.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum NativeEpochStageFamily {
    DispatchHighwater = 0,
    PingStages = 1,
    LocalRawStage = 2,
    RemoteRawStage = 3,
}
/// Actual source layout prefix. Unused fixed array elements are not requests.
/// No heap manifest, token or money is constructed by this quantity report.
pub fn native_epoch_stage_requested_layouts(
    family: NativeEpochStageFamily,
) -> ([RequestedLayout; 3], usize) {
    let empty = RequestedLayout {
        role: Role::Backing,
        layout: Layout::new::<()>(),
    };
    match family{
        NativeEpochStageFamily::DispatchHighwater=>([RequestedLayout{role:Role::Backing,layout:Layout::new::<prisena_format_plugin_contract::reader_pregrant::DispatchHighWater>()},empty,empty],1),
        NativeEpochStageFamily::PingStages=>{
            let stage=RequestedLayout{role:Role::Backing,layout:tonic::transport::server::NativePingEpochStage::requested_layout()};
            ([stage,stage,RequestedLayout{role:Role::Backing,layout:Layout::new::<Option<prisena_format_plugin_contract::reader_preaccount::EndedPingStorage>>()}],3)
        },
        NativeEpochStageFamily::LocalRawStage|NativeEpochStageFamily::RemoteRawStage=>([RequestedLayout{role:Role::Backing,layout:tonic::transport::channel::NativeConnectionOrigin::raw_read_stage_requested_layout()},empty,empty],1),
    }
}
/// The source's actual serialized storage, independent from controller bytes.
pub fn native_epoch_stage_ipc_bytes(family: NativeEpochStageFamily) -> usize {
    match family {
        NativeEpochStageFamily::DispatchHighwater => 0,
        NativeEpochStageFamily::PingStages => 24,
        NativeEpochStageFamily::LocalRawStage | NativeEpochStageFamily::RemoteRawStage => {
            tonic::transport::channel::NativeConnectionOrigin::raw_read_stage_fixed_ipc_bytes()
        }
    }
}
/// Quantity/IPC validation only. This cannot choose a process, scope or payer.
pub fn matches_native_epoch_stage_request(
    family: NativeEpochStageFamily,
    request: AllocationRequest<'_>,
) -> bool {
    let (actual, len) = native_epoch_stage_requested_layouts(family);
    if request.actual.len() != len
        || !request
            .actual
            .iter()
            .zip(&actual[..len])
            .all(|(a, b)| a.role == b.role && a.layout == b.layout)
    {
        return false;
    }
    match family {
        NativeEpochStageFamily::DispatchHighwater => request.ipc == IpcCharge::Control,
        NativeEpochStageFamily::PingStages => {
            request.ipc
                == IpcCharge::Subshares(&[
                    IpcSubshare {
                        layout_index: 0,
                        bytes: 8,
                    },
                    IpcSubshare {
                        layout_index: 1,
                        bytes: 8,
                    },
                    IpcSubshare {
                        layout_index: 2,
                        bytes: 8,
                    },
                ])
        }
        NativeEpochStageFamily::LocalRawStage | NativeEpochStageFamily::RemoteRawStage => {
            request.ipc
                == IpcCharge::Subshares(&[IpcSubshare {
                    layout_index: 0,
                    bytes: native_epoch_stage_ipc_bytes(family),
                }])
        }
    }
}
/// Borrowed source of the SAME pre-spawn Shared original's fixed affine stage
/// tokens. It is never a retained/current/Open account or a second allowance.
///
/// # Safety
/// The actual beforeSpawn process factory independently paid all four complete
/// source families and their actual token controllers under the unchanged
/// aggregate/epoch limits. Each successful take MOVES one token exactly once,
/// never reserves from a later Open/current. Epoch checks bind actual inherited
/// process and BOTH physical origins. No token/loan may own this source/lease,
/// Host Root/connection/Node/Job or a backedge to its keeper. Local raw's token
/// moves into the exact physical stage; the other tokens remain outside their
/// actual source roots through genuine controller destruction and epoch reap.
/// Unknown/panic retains the full original obligation; equal sizes are not proof.
pub unsafe trait NativeEpochStageOriginal: Send + Sync {
    /// Construct the independent SAME process original's raw structural scope
    /// before the first ordinary or native channel. It contains only data/loans,
    /// no Source/Node/Job/Root/Connection backedge. Its fixed source classifier
    /// is classify_native_raw_job_channel_source_request, never Body/DTO/oldOpen.
    /// Every concrete scope/keeper/finalizer ctor is independently prepaid;
    /// their complete actual physical retirement contract is unchanged.
    fn prepare_raw_channel_source(&self) -> Result<super::NativeJobEventScopePair, E> {
        Err(E::FailedPrecondition)
    }
    /// SAME actual Host runtime's existing independent persistent SeedSource.
    /// No Shared/current/firstOpen allowance may pay generator/seed storage.
    /// Actual owner/control envelope is separately prepaid before construction;
    /// late Handle invoices keep their original through actual lastfree.
    fn prepare_host_runtime_seed(
        &self,
        _handle: &tokio::runtime::Handle,
    ) -> Result<Box<dyn super::native_job_event::NativeHostRuntimeSeedOwner>, E> {
        Err(E::FailedPrecondition)
    }

    fn check_epoch(&self, identity: NativeConnectionControlIdentity) -> Result<(), E>;
    fn take_epoch_stage_charge(&self, family: NativeEpochStageFamily) -> Result<Charge, E>;
}
