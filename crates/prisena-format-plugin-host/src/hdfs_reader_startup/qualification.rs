//! Actual fixed parent/child startup sources and their existing payer domains.
//! Source measurements create no qualification, process, credential or credit.
//! ADR0252 keeps only the named allocator/Tokio/opaque system residuals; the
//! independent six-end capacity policy is composed separately by Core.
use super::{ReaderExecutionAuthority, ReaderStartupError, Result};
use prisena_format_plugin_contract::{
    hdfs_reader::{Bootstrap, MAX_BOOTSTRAP_FRAME_BYTES, STARTUP_STOP_FRAME_BYTES},
    hdfs_reader_source::{
        GRANT_BYTES, Grant, LAYOUT_PROFILE_BYTES, ReaderLayoutProfile, ReaderReport,
    },
    hdfs_reader_startup_shape::{
        HostStartupFrames, ReaderPreGrantFrames, ReaderProfileVerificationScratch,
    },
    native_source_layouts::SourceLayoutRow,
};
use std::alloc::Layout;

/// Actual lifetime, not a different account or an authority supplied by data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReaderStartupFundingDomain {
    Runner,
    Process,
}
#[derive(Clone, Copy, Debug)]
pub struct ReaderStartupSourcePart {
    role: &'static str,
    requested: Layout,
    ipc_bytes: usize,
    copies: usize,
    // Prepare/pairs/spawn/supervision/child preGrant fixed source phases.
    phases: u8,
    domain: ReaderStartupFundingDomain,
}
impl ReaderStartupSourcePart {
    pub fn role(&self) -> &'static str {
        self.role
    }
    pub fn requested(&self) -> Layout {
        self.requested
    }
    pub fn ipc_bytes(&self) -> usize {
        self.ipc_bytes
    }
    pub fn max_simultaneous(&self) -> usize {
        self.copies
    }
    pub fn funding_domain(&self) -> ReaderStartupFundingDomain {
        self.domain
    }
    pub fn row(&self, family: &'static str) -> SourceLayoutRow {
        SourceLayoutRow {
            family,
            role: self.role,
            requested: Some((self.requested.size(), self.requested.align())),
            ipc_bytes: self.ipc_bytes,
            max_simultaneous: self.copies,
        }
    }
}

pub struct SelectedReaderStartupCensus {
    host_rust_bytes: usize,
    host_ipc_bytes: usize,
    child_pregrant_bytes: usize,
    child_pregrant_ipc_bytes: usize,
    process_payment_layout: Layout,
    visit: fn(&mut dyn FnMut(ReaderStartupSourcePart)),
}
impl SelectedReaderStartupCensus {
    #[cfg(target_os = "macos")]
    pub fn for_authority<A: ReaderExecutionAuthority>() -> Result<Self> {
        if !cfg!(all(target_arch = "aarch64", target_pointer_width = "64")) {
            return Err(ReaderStartupError::UnsupportedPlatform);
        }
        let mut live = [Some(0usize); 5];
        let mut ipc = [Some(0usize); 5];
        Self::source_parts::<A>(&mut |part| {
            for phase in 0..5 {
                if part.phases & (1 << phase) != 0 {
                    live[phase] = live[phase].and_then(|sum| {
                        part.requested
                            .size()
                            .checked_mul(part.copies)
                            .and_then(|n| sum.checked_add(n))
                    });
                    ipc[phase] = ipc[phase].and_then(|sum| {
                        part.ipc_bytes
                            .checked_mul(part.copies)
                            .and_then(|n| sum.checked_add(n))
                    });
                }
            }
        });
        let collect = |parts: &[Option<usize>]| {
            parts
                .iter()
                .copied()
                .try_fold(0usize, |peak, value| value.map(|value| peak.max(value)))
                .ok_or(ReaderStartupError::Funding)
        };
        Ok(Self {
            host_rust_bytes: collect(&live[..4])?,
            host_ipc_bytes: collect(&ipc[..4])?,
            child_pregrant_bytes: live[4].ok_or(ReaderStartupError::Funding)?,
            child_pregrant_ipc_bytes: ipc[4].ok_or(ReaderStartupError::Funding)?,
            process_payment_layout: Layout::new::<A::Permit>(),
            visit: Self::source_parts::<A>,
        })
    }
    #[cfg(not(target_os = "macos"))]
    pub fn for_authority<A: ReaderExecutionAuthority>() -> Result<Self> {
        Err(ReaderStartupError::UnsupportedPlatform)
    }
    pub fn visit_source_parts(&self, mut emit: impl FnMut(ReaderStartupSourcePart)) {
        (self.visit)(&mut emit)
    }
    #[cfg(target_os = "macos")]
    fn source_parts<A: ReaderExecutionAuthority>(emit: &mut dyn FnMut(ReaderStartupSourcePart)) {
        const PREP: u8 = 1;
        const PAIRS: u8 = 2;
        const SPAWN: u8 = 4;
        const RUN: u8 = 8;
        const CHILD: u8 = 16;
        const HOST: u8 = 15;
        let mut part = |role, requested: Layout, ipc_bytes, copies, phases, domain| {
            emit(ReaderStartupSourcePart {
                role,
                requested,
                ipc_bytes,
                copies,
                phases,
                domain,
            });
        };
        use ReaderStartupFundingDomain::{Process, Runner};
        // Host Rust remains alive AFTER process.reaped. Its same original
        // Runner payment lasts to actual callback/Task/JoinHandle physical free.
        part(
            "host-frames",
            Layout::new::<HostStartupFrames>(),
            std::mem::size_of::<HostStartupFrames>(),
            1,
            HOST,
            Runner,
        );
        part(
            "host-unspawned-guard",
            Layout::new::<super::UnspawnedReader<'_, A>>(),
            0,
            1,
            HOST,
            Runner,
        );
        part(
            "host-bootstrap",
            Layout::new::<Bootstrap>(),
            0,
            1,
            HOST,
            Runner,
        );
        part(
            "host-executable-two-fixed-paths",
            Layout::new::<super::executable::ReaderExecutable>(),
            0,
            1,
            HOST,
            Runner,
        );
        part(
            "host-executable-stat",
            Layout::new::<libc::stat>(),
            0,
            1,
            PREP,
            Runner,
        );
        part(
            "host-lane-pairs-staging",
            Layout::new::<[Option<[std::os::unix::net::UnixStream; 2]>; 3]>(),
            0,
            1,
            PAIRS,
            Runner,
        );
        part(
            "host-configured-lanes",
            Layout::new::<super::lanes::ConfiguredStartupLanes<'_, '_, A>>(),
            0,
            1,
            PAIRS | SPAWN,
            Runner,
        );
        part(
            "host-spawn-attempt",
            Layout::new::<super::lanes::SpawnAttempt<'_, '_, A>>(),
            0,
            1,
            SPAWN,
            Runner,
        );
        part(
            "host-spawn-duplicate-staging",
            Layout::new::<[Option<std::os::fd::OwnedFd>; 3]>(),
            0,
            1,
            SPAWN,
            Runner,
        );
        part(
            "host-spawn-duplicates",
            Layout::new::<[std::os::fd::OwnedFd; 3]>(),
            0,
            1,
            SPAWN,
            Runner,
        );
        part(
            "host-spawn-actions-wrapper",
            Layout::new::<super::SpawnActions>(),
            0,
            1,
            SPAWN,
            Runner,
        );
        part(
            "host-spawn-attributes-wrapper",
            Layout::new::<super::SpawnAttributes>(),
            0,
            1,
            SPAWN,
            Runner,
        );
        part(
            "host-argv-three-static-borrows",
            Layout::new::<[*mut libc::c_char; 3]>(),
            0,
            1,
            SPAWN,
            Runner,
        );
        part(
            "host-envp-empty",
            Layout::new::<[*mut libc::c_char; 1]>(),
            0,
            1,
            SPAWN,
            Runner,
        );
        part(
            "host-process-guard",
            // The post-Grant guard includes the actual pre-dial process guard
            // and the inline fixed-frame driver, including their alignment.
            Layout::new::<super::dial::DialRun<'_, A>>(),
            prisena_format_plugin_contract::reader_dial::FRAME_BYTES,
            1,
            RUN,
            Runner,
        );
        part(
            "host-supply-nonce",
            Layout::new::<[u8; 32]>(),
            0,
            1,
            RUN,
            Runner,
        );
        part(
            "host-layout-profile",
            Layout::new::<ReaderLayoutProfile>(),
            0,
            1,
            RUN,
            Runner,
        );
        part(
            "host-confined-reader-view",
            Layout::new::<super::ConfinedReader<'_>>(),
            0,
            1,
            RUN,
            Runner,
        );
        part("host-grant-view", Layout::new::<Grant>(), 0, 1, RUN, Runner);
        part(
            "host-decoded-source-view",
            Layout::new::<prisena_format_plugin_contract::hdfs_reader_source::Source<'static>>(),
            0,
            1,
            RUN,
            Runner,
        );
        for (role, layout, ipc_bytes) in super::dial::working_layouts() {
            part(role, layout, ipc_bytes, 1, RUN, Runner);
        }
        part(
            "host-frozen-range-source",
            Layout::new::<prisena_format_plugin_contract::reader_range::FrozenSource>(),
            0,
            1,
            RUN,
            Runner,
        );
        #[cfg(feature = "hdfs-reader-test-barriers")]
        {
            for (role, layout) in
                prisena_format_plugin_contract::reader_test_observation::binding_working_layouts()
            {
                part(role, layout, 0, 1, RUN, Runner);
            }
            part(
                "host-test-original-attempt-plan-working",
                Layout::new::<super::ReaderTestAttemptPlan>(),
                0,
                2,
                RUN,
                Runner,
            );
            // Fixed observations reuse report bytes sequentially, but their
            // decoded return/slot and borrowed physical view overlap honestly.
            part(
                "host-test-observation-working",
                Layout::new::<prisena_format_plugin_contract::reader_test_observation::Observation>(
                ),
                0,
                2,
                RUN,
                Runner,
            );
            part(
                "host-test-observation-slot",
                Layout::new::<
                    Option<prisena_format_plugin_contract::reader_test_observation::Observation>,
                >(),
                0,
                1,
                RUN,
                Runner,
            );
            part(
                "host-test-reap-evidence-working",
                Layout::new::<super::ReaderTestReapEvidence<'static>>(),
                0,
                1,
                RUN,
                Runner,
            );
        }
        part(
            "host-report-view",
            Layout::new::<ReaderReport>(),
            0,
            1,
            RUN,
            Runner,
        );
        part(
            "host-reaped-result",
            Layout::new::<super::ReaderExecutionReap<A::Delivery>>(),
            0,
            1,
            RUN,
            Runner,
        );
        part(
            "host-poll-working",
            Layout::new::<libc::pollfd>(),
            0,
            1,
            HOST,
            Runner,
        );
        part(
            "host-clock-working",
            Layout::new::<libc::timespec>(),
            0,
            1,
            HOST,
            Runner,
        );
        part(
            "host-os-error-working",
            Layout::new::<std::io::Error>(),
            0,
            2,
            HOST,
            Runner,
        );
        part(
            "host-wall-time-working",
            Layout::new::<std::time::SystemTime>(),
            0,
            1,
            RUN,
            Runner,
        );
        part(
            "host-duration-working",
            Layout::new::<std::time::Duration>(),
            0,
            2,
            HOST,
            Runner,
        );
        part(
            "host-syscall-int-working",
            Layout::new::<libc::c_int>(),
            0,
            8,
            HOST,
            Runner,
        );
        part(
            "host-syscall-length-working",
            Layout::new::<usize>(),
            0,
            4,
            HOST,
            Runner,
        );
        // Same actual fixed source in platform::require_string/read_default;
        // this is not the independent AF_UNIX capacity policy itself.
        for (index, layout) in super::lanes::selected_platform_working_layouts()
            .into_iter()
            .enumerate()
        {
            part(
                [
                    "host-platform-cohort-string",
                    "host-platform-cohort-length",
                    "host-platform-default-value",
                    "host-platform-default-length",
                ][index],
                layout,
                0,
                1,
                PAIRS,
                Runner,
            );
        }
        // Child inherited preGrant fields survive through partition validation;
        // physical child exit/reap, not Profile/Grant/Done, retires this domain.
        let child_protocol = MAX_BOOTSTRAP_FRAME_BYTES
            + STARTUP_STOP_FRAME_BYTES
            + LAYOUT_PROFILE_BYTES
            + GRANT_BYTES;
        part(
            "child-pregrant-fixed-frames",
            Layout::new::<ReaderPreGrantFrames>(),
            child_protocol,
            1,
            CHILD,
            Process,
        );
        part(
            "child-bootstrap",
            Layout::new::<Bootstrap>(),
            0,
            1,
            CHILD,
            Process,
        );
        part(
            "child-layout-profile-working",
            Layout::new::<ReaderLayoutProfile>(),
            0,
            1,
            CHILD,
            Process,
        );
        part(
            "child-profile-verification-scratch",
            Layout::new::<ReaderProfileVerificationScratch>(),
            LAYOUT_PROFILE_BYTES,
            1,
            CHILD,
            Process,
        );
        part(
            "child-grant-working",
            Layout::new::<Grant>(),
            0,
            2,
            CHILD,
            Process,
        );
        part(
            "child-allowed-fd-array",
            Layout::new::<[libc::c_int; 3]>(),
            0,
            1,
            CHILD,
            Process,
        );
        part(
            "child-inherited-socket-owners",
            Layout::new::<[std::os::unix::net::UnixStream; 3]>(),
            0,
            1,
            CHILD,
            Process,
        );
        part(
            "child-null-check-owner",
            Layout::new::<std::fs::File>(),
            0,
            1,
            CHILD,
            Process,
        );
        part(
            "child-descriptor-stat-working",
            Layout::new::<libc::stat>(),
            0,
            2,
            CHILD,
            Process,
        );
        part(
            "child-socket-address-working",
            Layout::new::<libc::sockaddr_storage>(),
            0,
            1,
            CHILD,
            Process,
        );
        part(
            "child-poll-working",
            Layout::new::<libc::pollfd>(),
            0,
            1,
            CHILD,
            Process,
        );
        part(
            "child-clock-working",
            Layout::new::<libc::timespec>(),
            0,
            1,
            CHILD,
            Process,
        );
        part(
            "child-cwd-root-output",
            Layout::new::<[u8; 2]>(),
            0,
            1,
            CHILD,
            Process,
        );
        part(
            "child-start-nonce-copies",
            Layout::new::<[u8; 32]>(),
            0,
            2,
            CHILD,
            Process,
        );
        part(
            "child-os-error-working",
            Layout::new::<std::io::Error>(),
            0,
            2,
            CHILD,
            Process,
        );
        part(
            "child-wall-time-working",
            Layout::new::<std::time::SystemTime>(),
            0,
            1,
            CHILD,
            Process,
        );
        part(
            "child-duration-working",
            Layout::new::<std::time::Duration>(),
            0,
            2,
            CHILD,
            Process,
        );
        part(
            "child-syscall-int-working",
            Layout::new::<libc::c_int>(),
            0,
            8,
            CHILD,
            Process,
        );
        part(
            "child-syscall-length-working",
            Layout::new::<usize>(),
            0,
            4,
            CHILD,
            Process,
        );
        part(
            "child-sandbox-error-pointer",
            Layout::new::<*mut libc::c_char>(),
            0,
            1,
            CHILD,
            Process,
        );
        #[cfg(feature = "hdfs-reader-test-barriers")]
        for (index, layout) in super::reader_test_barrier_requested_layouts()
            .into_iter()
            .enumerate()
        {
            part(
                [
                    "host-barrier-controller",
                    "host-barrier-frame-working",
                    "host-barrier-nonce-working",
                ][index],
                layout,
                if index == 0 {
                    super::READER_TEST_BARRIER_IPC_BYTES
                } else {
                    0
                },
                1,
                RUN,
                Runner,
            );
        }
    }
    /// Actual ownership counts. Duplicate FDs do not add socket backing.
    pub const fn host_owned_startup_fd_slots(&self) -> usize {
        9
    }
    pub const fn child_inherited_fd_slots(&self) -> usize {
        3
    }
    pub const fn child_stdio_fd_slots(&self) -> usize {
        3
    }
    pub const fn child_temporary_check_fd_slots(&self) -> usize {
        1
    }
    pub const fn spawn_action_count(&self) -> usize {
        3 + 3 * 2 + 1
    }
    pub const fn argv_pointer_slots(&self) -> usize {
        3
    }
    pub const fn envp_pointer_slots(&self) -> usize {
        1
    }
    /// Existing separately paid run Authority/Supply/capsule/Format are absent.
    pub fn host_rust_bytes(&self) -> usize {
        self.host_rust_bytes
    }
    pub fn host_ipc_bytes(&self) -> usize {
        self.host_ipc_bytes
    }
    pub fn child_pregrant_bytes(&self) -> usize {
        self.child_pregrant_bytes
    }
    pub fn child_pregrant_ipc_bytes(&self) -> usize {
        self.child_pregrant_ipc_bytes
    }
    pub fn frame_bytes(&self) -> usize {
        self.host_ipc_bytes + self.child_pregrant_ipc_bytes
    }
    pub fn process_payment_layout(&self) -> Layout {
        self.process_payment_layout
    }
}
