//! Closed child-source measurements. No Grant, partition, Runtime, IO, secret
//! or Source is constructed while measuring these actual private types.
use super::*;
use prisena_format_plugin_contract::native_source_layouts::SourceLayoutRow;
use std::alloc::Layout;

#[derive(Clone, Copy, Debug)]
pub struct NativeReaderChildSourceRequirements {
    pub profile: prisena_format_plugin_contract::hdfs_reader_source::ReaderLayoutProfile,
    /// Already imported Grant control; never added to Host pre-Grant startup.
    pub partition_control_bytes: usize,
    pub runtime_control_bytes: usize,
    pub runtime_control_ipc_bytes: usize,
    pub serve_future_ipc_bytes: usize,
    pub serve_future: Layout,
    pub final_write_future: Layout,
    pub initial_observations: u32,
    pub observations_per_successful_range: u32,
    pub final_observations: u32,
    pub nn_attempts_per_observation: u32,
    pub dn_attempts_per_segment: u32,
    /// Source admission ceilings, not success minima or source prices.
    pub nn_logical_bytes_per_attempt: u64,
    pub nn_stream_bytes_per_attempt_ceiling: u64,
}

pub(super) fn serve_future_layout() -> Layout {
    fn quote<F>(
        _: fn(
            &'static Native<'static>,
            &'static Source<'static>,
            Grant,
            &'static Bootstrap,
            &'static Partition,
            &'static Control<'static>,
            &'static mut tokio::net::UnixStream,
        ) -> F,
    ) -> Layout {
        Layout::new::<F>()
    }
    quote(serve::<Native<'static>, tokio::net::UnixStream>)
}
pub(super) fn final_write_future_layout() -> Layout {
    fn quote<F>(
        _: fn(
            &'static mut tokio::net::UnixStream,
            &'static [u8],
            &'static Control<'static>,
            u64,
        ) -> F,
    ) -> Layout {
        Layout::new::<F>()
    }
    quote(io_write::<tokio::net::UnixStream>)
}
fn visit_runtime_parts(
    barrier_armed: bool,
    mut emit: impl FnMut(&'static str, Layout, usize, usize),
) {
    emit("runtime", Layout::new::<tokio::runtime::Runtime>(), 0, 1);
    emit(
        "runtime-builder",
        Layout::new::<tokio::runtime::Builder>(),
        0,
        1,
    );
    #[cfg(feature = "hdfs-reader-test-barriers")]
    let control_ipc = if barrier_armed {
        prisena_format_plugin_contract::reader_test_barrier::FRAME_BYTES
    } else {
        0
    };
    #[cfg(not(feature = "hdfs-reader-test-barriers"))]
    let control_ipc = {
        let _ = barrier_armed;
        0
    };
    // The encoded barrier frame lives inside this actual Control slot. Its
    // IPC share is disjoint from the decoded temporary Frame values below.
    emit("control", Layout::new::<Control<'static>>(), control_ipc, 1);
    emit("native-backend", Layout::new::<Native<'static>>(), 0, 1);
    for (role, layout, ipc) in dial::working_layouts() {
        emit(role, layout, ipc, 1);
    }
    emit("source", Layout::new::<Source<'static>>(), 0, 1);
    emit(
        "range-control-frame",
        Layout::new::<[u8; HEADER_BYTES]>(),
        HEADER_BYTES,
        1,
    );
    emit("grant-working", Layout::new::<Grant>(), 0, 1);
    emit(
        "report-frame",
        Layout::new::<[u8; READER_REPORT_BYTES]>(),
        READER_REPORT_BYTES,
        1,
    );
    emit("report-working", Layout::new::<ReaderReport>(), 0, 1);
    emit("terminal-working", Layout::new::<Terminal>(), 0, 1);
    emit(
        "spent-snapshot-working",
        Layout::new::<funding::Spent>(),
        0,
        1,
    );
    emit("live-snapshot-working", Layout::new::<Live>(), 0, 1);
    #[cfg(feature = "hdfs-reader-test-barriers")]
    if barrier_armed {
        for (role, layout, copies) in test_barrier::temporary_source_layouts() {
            emit(role, layout, 0, copies);
        }
        #[cfg(target_os = "macos")]
        {
            for (role, layout, copies) in test_probe::temporary_source_layouts() {
                emit(role, layout, 0, copies);
            }
            emit(
                "probe-optional-observation-working",
                Layout::new::<
                    Option<prisena_format_plugin_contract::reader_test_observation::Observation>,
                >(),
                0,
                1,
            );
            emit(
                "probe-original-arm-working",
                Layout::new::<Option<prisena_format_plugin_contract::reader_test_barrier::Frame>>(),
                0,
                1,
            );
            for (role, layout) in
                prisena_format_plugin_contract::reader_test_observation::binding_working_layouts()
            {
                emit(role, layout, 0, 1);
            }
        }
    }
}
pub(super) fn runtime_control_bytes(barrier_armed: bool) -> Result<usize> {
    let mut total = Some(0usize);
    visit_runtime_parts(barrier_armed, |_, layout, _, copies| {
        total = total.and_then(|sum| {
            layout
                .size()
                .checked_mul(copies)
                .and_then(|n| sum.checked_add(n))
        });
    });
    total.ok_or(Failure::Limit)
}
pub(super) fn runtime_control_ipc_bytes(barrier_armed: bool) -> Result<usize> {
    let mut total = Some(0usize);
    visit_runtime_parts(barrier_armed, |_, _, ipc, copies| {
        total = total.and_then(|sum| ipc.checked_mul(copies).and_then(|n| sum.checked_add(n)));
    });
    total.ok_or(Failure::Limit)
}
/// Pure source data, with final headroom calculated by the SAME NN quote used
/// before the actual partition Arc. This never accepts peer Layouts or amounts.
pub fn native_reader_child_source_requirements()
-> std::result::Result<NativeReaderChildSourceRequirements, crate::HdfsExecutionError> {
    if !cfg!(all(
        target_os = "macos",
        target_arch = "aarch64",
        target_pointer_width = "64"
    )) {
        return Err(crate::HdfsExecutionError::Authority);
    }
    #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
    if !test_probe::reuses_prepaid_file_owner() {
        return Err(crate::HdfsExecutionError::Authority);
    }
    Ok(NativeReaderChildSourceRequirements {
        profile: funding::selected_layout_profile()
            .map_err(|_| crate::HdfsExecutionError::Capacity)?,
        partition_control_bytes: funding::partition_control_bytes(),
        runtime_control_bytes: runtime_control_bytes(cfg!(feature = "hdfs-reader-test-barriers"))
            .map_err(|_| crate::HdfsExecutionError::Capacity)?,
        runtime_control_ipc_bytes: runtime_control_ipc_bytes(cfg!(
            feature = "hdfs-reader-test-barriers"
        ))
        .map_err(|_| crate::HdfsExecutionError::Capacity)?,
        serve_future_ipc_bytes: HEADER_BYTES,
        serve_future: serve_future_layout(),
        final_write_future: final_write_future_layout(),
        initial_observations: 1,
        observations_per_successful_range: 1,
        final_observations: 1,
        nn_attempts_per_observation: NN_ATTEMPTS_PER_OBSERVATION as u32,
        dn_attempts_per_segment: DN_ATTEMPTS_PER_SEGMENT as u32,
        nn_logical_bytes_per_attempt: funding::NN_LOGICAL_BYTES_PER_ATTEMPT,
        nn_stream_bytes_per_attempt_ceiling: funding::NN_STREAM_BYTES_PER_ATTEMPT_CEILING,
    })
}
/// Actual post-Grant controls, separately paid by the imported SAME Grant.
/// These rows are not a Host startup price or permission to import a Grant.
pub fn visit_native_reader_child_source_rows(
    family: &'static str,
    mut emit: impl FnMut(SourceLayoutRow),
) {
    visit_runtime_parts(
        cfg!(feature = "hdfs-reader-test-barriers"),
        |role, layout, ipc, copies| {
            emit(SourceLayoutRow {
                family,
                role,
                requested: Some((layout.size(), layout.align())),
                ipc_bytes: ipc,
                max_simultaneous: copies,
            })
        },
    );
    for (role, layout) in [
        ("serve-future", serve_future_layout()),
        ("final-write-future", final_write_future_layout()),
    ] {
        emit(SourceLayoutRow {
            family,
            role,
            requested: Some((layout.size(), layout.align())),
            ipc_bytes: if role == "serve-future" {
                HEADER_BYTES
            } else {
                0
            },
            max_simultaneous: 1,
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_child_constructor_shapes_precede_serve_and_preserve_final_floor() {
        let source = native_reader_child_source_requirements().unwrap();
        assert!(source.serve_future.size() > 0 && source.final_write_future.size() > 0);
        assert_eq!(source.nn_attempts_per_observation, 3);
        assert_eq!(
            source.initial_observations
                + source.observations_per_successful_range
                + source.final_observations,
            3
        );
        assert!(source.profile.final_reservation.bytes > 0);
        assert!(
            source.profile.final_reservation.kerberos_bytes
                <= source.profile.final_reservation.bytes
        );
        let mut sum = 0usize;
        visit_runtime_parts(
            cfg!(feature = "hdfs-reader-test-barriers"),
            |role, layout, ipc, copies| {
                assert_ne!(role, "grant-frame");
                assert!(ipc <= layout.size());
                sum += layout.size() * copies;
            },
        );
        #[cfg(not(feature = "hdfs-reader-test-barriers"))]
        assert_eq!(sum, source.runtime_control_bytes);
        assert!(source.partition_control_bytes >= source.profile.layouts.partition.bytes as usize);
    }
}
