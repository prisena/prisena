//! ADR-0276 financial-only, exact named structural constructors. This is
//! independent of full Source/Ready and never removes a qualification gate.
use super::PayloadMemoryError;
use bytes::native_funding::RequestedLayout;
use prisena_format_plugin_contract::connection_control_base::{
    StructuralChargeStorage, StructuralRecordStorage, StructuralScopeStorage,
};
use sha2::{Digest, Sha256};
use std::alloc::Layout;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct KnownStructuralSubset {
    pub(crate) digest: [u8; 32],
    pub(crate) parts: [usize; 3],
}
/// These exact source capacities enumerate startup adoption and its ONE
/// selected 4->8 growth. Both complete invoices/backings overlap. Anything
/// larger or any different constructor family remains closed.
pub(super) fn matches_store_family(actual: &[RequestedLayout]) -> bool {
    use tonic::transport::server::NativeConnectionOrigin;
    NativeConnectionOrigin::matches_stream_store_layouts(actual)
        && [4, 8].into_iter().any(|capacity| {
            NativeConnectionOrigin::stream_store_requested_layouts(capacity).is_ok_and(|expected| {
                actual.len() == expected.len()
                    && actual
                        .iter()
                        .zip(expected)
                        .all(|(a, b)| a.role == b.role && a.layout == b.layout)
            })
        })
}
/// ONLY the actual receive-side pointer array+invoice families4/8. Current
/// Event Cells and child Bytes/Headers remain outside structural base money.
pub(super) fn matches_receive_frame_family(actual: &[RequestedLayout]) -> bool {
    use tonic::transport::server::NativeConnectionOrigin;
    [4, 8].into_iter().any(|capacity| {
        NativeConnectionOrigin::frame_buffer_requested_layouts(capacity).is_ok_and(|expected| {
            actual.len() == expected.len()
                && actual
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| a.role == b.role && a.layout == b.layout)
        })
    })
}
pub(super) fn matches_inner_family(actual: &[RequestedLayout]) -> bool {
    tonic::transport::server::NativeConnectionOrigin::inner_control_requested_layouts().is_ok_and(
        |expected| {
            actual.len() == expected.len()
                && actual
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| a.role == b.role && a.layout == b.layout)
        },
    )
}
/// Actual selected binding controller Box (not the mixed global SharedState)
/// and its SAME selected stdMutex native backend. No generic F/T chooses base.
pub(crate) fn shared_root_requested_layouts() -> Result<[Layout; 2], PayloadMemoryError> {
    let controller = Layout::new::<
        std::sync::Mutex<
            prisena_format_plugin_contract::connection_control_base::RuntimeBindingStorage,
        >,
    >();
    let native =
        crate::source_range::hdfs_native_mutex_layout().map_err(|_| PayloadMemoryError::Foreign)?;
    // Preserve the source's actual 64/8 System request. The previous 71/1
    // flattened upper bound included seven unconstructed alignment bytes.
    // The fresh compiled digest below includes this actual size AND alignment.
    Ok([controller, native])
}
impl KnownStructuralSubset {
    pub(crate) fn compiled() -> Result<Self, PayloadMemoryError> {
        let scope = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<StructuralScopeStorage>())
            .map_err(|_| PayloadMemoryError::Capacity)?
            .0
            .pad_to_align();
        let record = Layout::new::<StructuralRecordStorage>();
        let charge = Layout::new::<StructuralChargeStorage>();
        let mut lane = scope.size();
        let mut digest = Sha256::new();
        digest
            .update(b"prisena/known-structural-subset/h2-inner-store-receive-send-pointer-4-8-metadata-epilogue/v5");
        digest.update(prisena_format_plugin_contract::BUILD_ID.as_bytes());
        digest.update(std::env::consts::OS.as_bytes());
        digest.update(std::env::consts::ARCH.as_bytes());
        for layout in [scope, record, charge] {
            digest.update((layout.size() as u64).to_be_bytes());
            digest.update((layout.align() as u64).to_be_bytes());
        }
        let inner =
            tonic::transport::server::NativeConnectionOrigin::inner_control_requested_layouts()
                .map_err(|_| PayloadMemoryError::Foreign)?;
        lane = lane
            .checked_add(charge.size())
            .ok_or(PayloadMemoryError::Capacity)?;
        for part in inner {
            lane = lane
                .checked_add(part.layout.size())
                .ok_or(PayloadMemoryError::Capacity)?;
            digest.update((part.layout.size() as u64).to_be_bytes());
            digest.update((part.layout.align() as u64).to_be_bytes());
        }
        for capacity in [4, 8] {
            let store =
                tonic::transport::server::NativeConnectionOrigin::stream_store_requested_layouts(
                    capacity,
                )
                .map_err(|_| PayloadMemoryError::Foreign)?;
            let receive =
                tonic::transport::server::NativeConnectionOrigin::frame_buffer_requested_layouts(
                    capacity,
                )
                .map_err(|_| PayloadMemoryError::Foreign)?;
            // SECOND actual array/Invoice/lifetime, despite the same concrete
            // nongeneric Slot type. Never spend RECEIVE's budget for SEND.
            let send =
                tonic::transport::server::NativeConnectionOrigin::frame_buffer_requested_layouts(
                    capacity,
                )
                .map_err(|_| PayloadMemoryError::Foreign)?;
            for family in [store, receive, send] {
                // Independent complete Array+Invoice and one real Scope
                // ChargeOwner per family. Both old4/new8 overlap, per lane.
                lane = lane
                    .checked_add(charge.size())
                    .ok_or(PayloadMemoryError::Capacity)?;
                for part in family {
                    lane = lane
                        .checked_add(part.layout.size())
                        .ok_or(PayloadMemoryError::Capacity)?;
                    digest.update((part.layout.size() as u64).to_be_bytes());
                    digest.update((part.layout.align() as u64).to_be_bytes());
                }
            }
        }
        let mut shared = record
            .size()
            .checked_add(scope.size())
            .ok_or(PayloadMemoryError::Capacity)?;
        for layout in shared_root_requested_layouts()? {
            shared = shared
                .checked_add(layout.size())
                .ok_or(PayloadMemoryError::Capacity)?;
            digest.update((layout.size() as u64).to_be_bytes());
            digest.update((layout.align() as u64).to_be_bytes());
        }
        for layout in prisena_format_plugin_contract::connection_control_base::metadata_epilogue_requested_layouts(){
            shared=shared.checked_add(layout.size()).ok_or(PayloadMemoryError::Capacity)?;
            digest.update((layout.size()as u64).to_be_bytes());digest.update((layout.align()as u64).to_be_bytes());
        }
        digest.update((prisena_format_plugin_contract::connection_control_base::metadata_epilogue_ipc_overlap_bytes() as u64).to_be_bytes());
        let parts = [lane, lane, shared];
        for part in parts {
            digest.update((part as u64).to_be_bytes());
        }
        Ok(Self {
            digest: digest.finalize().into(),
            parts,
        })
    }
    pub(crate) fn matches_frame(
        &self,
        frame: &prisena_format_plugin_contract::connection_control_base::Frame<'_>,
    ) -> bool {
        frame.profile_digest == self.digest
            && [
                frame.worker_control_bytes,
                frame.worker_bulk_bytes,
                frame.worker_shared_bytes,
            ] == self.parts.map(|part| part as u64)
            && self
                .parts
                .iter()
                .try_fold(0u64, |n, part| n.checked_add(*part as u64))
                == Some(frame.worker_predebited_bytes)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_named_store_families_only_and_complete_old_new_overlap() {
        let profile = KnownStructuralSubset::compiled().unwrap();
        assert_eq!(
            shared_root_requested_layouts().unwrap()[1],
            Layout::from_size_align(64, 8).unwrap()
        );
        assert_ne!(profile.digest, [0; 32]);
        assert_eq!(profile.parts[0], profile.parts[1]);
        let scope = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<StructuralScopeStorage>())
            .unwrap()
            .0
            .pad_to_align()
            .size();
        let mut lane = scope;
        let inner =
            tonic::transport::server::NativeConnectionOrigin::inner_control_requested_layouts()
                .unwrap();
        assert!(matches_inner_family(&inner));
        lane += inner.iter().map(|part| part.layout.size()).sum::<usize>()
            + size_of::<StructuralChargeStorage>();
        for capacity in [4, 8] {
            let actual =
                tonic::transport::server::NativeConnectionOrigin::stream_store_requested_layouts(
                    capacity,
                )
                .unwrap();
            assert!(matches_store_family(&actual));
            lane += actual.iter().map(|part| part.layout.size()).sum::<usize>()
                + size_of::<StructuralChargeStorage>();
            let receive =
                tonic::transport::server::NativeConnectionOrigin::frame_buffer_requested_layouts(
                    capacity,
                )
                .unwrap();
            assert!(matches_receive_frame_family(&receive));
            lane += receive.iter().map(|part| part.layout.size()).sum::<usize>()
                + size_of::<StructuralChargeStorage>();
            let actual_second_send =
                tonic::transport::server::NativeConnectionOrigin::frame_buffer_requested_layouts(
                    capacity,
                )
                .unwrap();
            lane += actual_second_send
                .iter()
                .map(|part| part.layout.size())
                .sum::<usize>()
                + size_of::<StructuralChargeStorage>();
        }
        assert_eq!(
            profile.parts,
            [
                lane,
                lane,
                size_of::<StructuralRecordStorage>()
                    + scope
                    + shared_root_requested_layouts()
                        .unwrap()
                        .iter()
                        .map(|layout| layout.size())
                        .sum::<usize>()
                    + prisena_format_plugin_contract::connection_control_base::metadata_epilogue_requested_layouts().iter().map(|layout|layout.size()).sum::<usize>()
            ]
        );
        for capacity in [16, 32, 64] {
            assert!(!matches_store_family(
                &tonic::transport::server::NativeConnectionOrigin::stream_store_requested_layouts(
                    capacity
                )
                .unwrap()
            ));
        }
        let mut unknown =
            tonic::transport::server::NativeConnectionOrigin::stream_store_requested_layouts(4)
                .unwrap();
        unknown[0].role = bytes::native_funding::Role::Backing;
        assert!(!matches_store_family(&unknown));
        assert!(!matches_store_family(&[]));
        for capacity in [16, 32, 64] {
            if let Ok(family) =
                tonic::transport::server::NativeConnectionOrigin::frame_buffer_requested_layouts(
                    capacity,
                )
            {
                assert!(!matches_receive_frame_family(&family));
            }
        }
        assert!(!matches_receive_frame_family(&[]));
        let current =
            tonic::transport::server::NativeConnectionOrigin::recv_event_current_requested_layouts(
            );
        assert!(!matches_receive_frame_family(&current));
        assert!(!matches_store_family(&current));
        let mut wrong =
            tonic::transport::server::NativeConnectionOrigin::frame_buffer_requested_layouts(4)
                .unwrap();
        wrong[0].role = bytes::native_funding::Role::Backing;
        assert!(!matches_receive_frame_family(&wrong));
    }
}
