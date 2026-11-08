//! Actual two independent initial receivers. No Format observer, bootstrap,
//! account, caller amounts, constructor or Source/qualification is created.
use super::*;
use std::alloc::Layout;
#[derive(Clone, Copy, Debug)]
pub struct NativeInitialRetirementSourceRequirements {
    pub family: &'static str,
    pub node: Layout,
    pub keeper: Layout,
    pub epoch_proof: Layout,
    pub loan: Layout,
    pub early_ipc_bytes: usize,
}
impl NativeInitialRetirementSourceRequirements {
    /// Existing node/keeper/waiter live quote. The early bytes already occupy
    /// node storage, and MUST NOT be added a second time to this live total.
    pub fn allocation_bytes(self) -> std::result::Result<usize, WorkerConnectionError> {
        self.node
            .size()
            .checked_add(self.keeper.size())
            .and_then(|n| n.checked_add(self.epoch_proof.size()))
            .ok_or(WorkerConnectionError::CapacityExceeded)
    }
}
pub fn native_initial_retirement_source_requirements()
-> std::result::Result<[NativeInitialRetirementSourceRequirements; 2], WorkerConnectionError> {
    let source = NativeInitialRetirementSourceRequirements {
        family: "host-source-root-retirement",
        node: RetirementNode::<SourceRetirementSink>::requested_layout(),
        keeper: RetirementNode::<SourceRetirementSink>::keeper_layout(),
        epoch_proof: RetirementNode::<SourceRetirementSink>::epoch_proof_layout(),
        loan: Layout::new::<RootReservation>(),
        early_ipc_bytes: RetirementNode::<SourceRetirementSink>::early_ipc_capacity_bytes(),
    };
    let import = NativeInitialRetirementSourceRequirements {
        family: "host-open-import-retirement",
        node: RetirementNode::<ImportRetirementSink>::requested_layout(),
        keeper: RetirementNode::<ImportRetirementSink>::keeper_layout(),
        epoch_proof: RetirementNode::<ImportRetirementSink>::epoch_proof_layout(),
        loan: Layout::new::<Permit>(),
        early_ipc_bytes: RetirementNode::<ImportRetirementSink>::early_ipc_capacity_bytes(),
    };
    for role in [source, import] {
        if role.early_ipc_bytes == 0 || role.early_ipc_bytes > role.node.size() {
            return Err(WorkerConnectionError::CapacityExceeded);
        }
        role.allocation_bytes()?;
    }
    Ok([source, import])
}
pub fn visit_native_initial_retirement_source_rows(
    mut emit: impl FnMut(prisena_format_plugin_contract::native_source_layouts::SourceLayoutRow),
) -> std::result::Result<(), WorkerConnectionError> {
    for source in native_initial_retirement_source_requirements()? {
        for (role, layout, ipc_bytes) in [
            ("node", source.node, source.early_ipc_bytes),
            ("keeper", source.keeper, 0),
            ("epoch-proof", source.epoch_proof, 0),
            ("loan", source.loan, 0),
        ] {
            emit(
                prisena_format_plugin_contract::native_source_layouts::SourceLayoutRow {
                    family: source.family,
                    role,
                    requested: Some((layout.size(), layout.align())),
                    ipc_bytes,
                    max_simultaneous: 1,
                },
            );
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_initial_roles_keep_distinct_ipc_subshares_without_repricing_live_nodes() {
        let source = native_initial_retirement_source_requirements().unwrap();
        assert_ne!(source[0].family, source[1].family);
        for role in source {
            assert_eq!(
                role.early_ipc_bytes,
                3 * prisena_format_plugin_contract::reader_retirement::RETIREMENT_FRAME_BYTES
            );
            assert_eq!(
                role.allocation_bytes().unwrap(),
                role.node.size() + role.keeper.size() + role.epoch_proof.size()
            );
        }
        let mut ipc = 0;
        let mut rows = 0;
        visit_native_initial_retirement_source_rows(|row| {
            ipc += row.ipc_bytes;
            rows += 1;
        })
        .unwrap();
        assert_eq!(rows, 8);
        assert_eq!(
            ipc,
            2 * 3 * prisena_format_plugin_contract::reader_retirement::RETIREMENT_FRAME_BYTES
        );
    }
}
