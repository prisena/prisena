//! Six private, capacity-checked endpoints under the caller's SAME original
//! process payment. This is neither complete startup pricing nor qualification.
//! The earlier outer guard still owns the Permit and outlives path/frame locals.
use super::{ReaderProcess, ReaderStartupAuthority, ReaderStartupError, Result, UnspawnedReader};
use std::{ffi::CStr, os::unix::net::UnixStream};

mod platform;

/// Preserve the two existing callers' exact nonblocking choices. No protocol
/// bytes or descriptors escape the private owner before all checks complete.
#[derive(Clone, Copy)]
pub(super) enum LaneUse {
    StartupProbe,
    Read,
}

pub(super) struct ConfiguredStartupLanes<'guard, 'authority, A: ReaderStartupAuthority> {
    parent: [UnixStream; 3],
    child: [UnixStream; 3],
    original: &'guard mut UnspawnedReader<'authority, A>,
    deadline: u64,
}

impl<'guard, 'authority, A: ReaderStartupAuthority> ConfiguredStartupLanes<'guard, 'authority, A> {
    pub(super) fn create(
        original: &'guard mut UnspawnedReader<'authority, A>,
        deadline: u64,
        usage: LaneUse,
    ) -> Result<Self> {
        Self::create_with(original, deadline, usage, &mut Darwin)
    }

    // A private test seam only; production always selects the concrete Darwin
    // implementation above. No external Adapter or amount enters admission.
    fn create_with<P: Platform>(
        original: &'guard mut UnspawnedReader<'authority, A>,
        deadline: u64,
        usage: LaneUse,
        platform: &mut P,
    ) -> Result<Self> {
        check_original(original, deadline)?;
        platform.cohort()?;
        check_original(original, deadline)?;
        let mut pairs: [Option<[UnixStream; 2]>; 3] = [None, None, None];
        for slot in &mut pairs {
            check_original(original, deadline)?;
            platform.defaults()?;
            check_original(original, deadline)?;
            let (parent, child) = platform.pair()?;
            *slot = Some([parent, child]);
            // Every successful endpoint is owned before any subsequent error.
            for stream in slot.as_ref().expect("pair just installed") {
                for option in [libc::SO_SNDBUF, libc::SO_RCVBUF] {
                    check_original(original, deadline)?;
                    if platform.capacity(stream, option)? != platform::INITIAL_CAPACITY {
                        return Err(ReaderStartupError::UnsupportedPlatform);
                    }
                    check_original(original, deadline)?;
                }
            }
            platform.defaults()?;
            check_original(original, deadline)?;
        }
        for pair in pairs.iter().flatten() {
            for stream in pair {
                for option in [libc::SO_SNDBUF, libc::SO_RCVBUF] {
                    check_original(original, deadline)?;
                    platform.configure(stream, option)?;
                    check_original(original, deadline)?;
                }
            }
        }
        // Read all twelve final values AFTER all settings, including both ends
        // of every pair. No Linux doubling or per-peer ordering is assumed.
        for pair in pairs.iter().flatten() {
            for stream in pair {
                for option in [libc::SO_SNDBUF, libc::SO_RCVBUF] {
                    check_original(original, deadline)?;
                    if platform.capacity(stream, option)? != platform::CONFIGURED_CAPACITY {
                        return Err(ReaderStartupError::UnsupportedPlatform);
                    }
                    check_original(original, deadline)?;
                }
            }
        }
        platform.defaults()?;
        check_original(original, deadline)?;
        let [
            [control, child_control],
            [private, child_private],
            [range, child_range],
        ] = pairs.map(|pair| pair.expect("all three pairs verified before spawn"));
        platform.nonblocking(&control)?;
        if matches!(usage, LaneUse::Read) {
            platform.nonblocking(&private)?;
        }
        check_original(original, deadline)?;
        Ok(Self {
            parent: [control, private, range],
            child: [child_control, child_private, child_range],
            original,
            deadline,
        })
    }

    pub(super) fn spawn(self, executable: &CStr) -> Result<ReaderProcess<'authority, A>> {
        #[cfg(test)]
        {
            self.spawn_inner(executable, super::SpawnFault::None)
        }
        #[cfg(not(test))]
        {
            self.spawn_inner(executable)
        }
    }

    fn spawn_inner(
        self,
        executable: &CStr,
        #[cfg(test)] fault: super::SpawnFault,
    ) -> Result<ReaderProcess<'authority, A>> {
        let Self {
            parent,
            child,
            original,
            deadline,
        } = self;
        check_original(original, deadline)?;
        let mut attempt = SpawnAttempt {
            original,
            deadline,
            may_have_child: false,
        };
        #[cfg(test)]
        let pid = super::spawn_reader(
            executable,
            [&child[0], &child[1], &child[2]],
            &mut attempt,
            fault,
        )?;
        #[cfg(not(test))]
        let pid = super::spawn_reader(executable, [&child[0], &child[1], &child[2]], &mut attempt)?;
        // All unpacking/validation precedes spawn. Only infallible fixed-field
        // moves occur from the actual pid to its sole owning process guard.
        let process = ReaderProcess {
            correlation: attempt.original.correlation,
            pid: Some(pid),
            group: Some(pid),
            wait_ownership_lost: false,
            parent_ends: Some(parent),
            transferred_ends: None,
            permit: attempt.original.permit.take(),
            authority: attempt.original.authority,
        };
        attempt.may_have_child = false;
        drop(child);
        Ok(process)
    }
}

fn check_original<A: ReaderStartupAuthority>(
    original: &UnspawnedReader<'_, A>,
    deadline: u64,
) -> Result<()> {
    if original.permit.is_none() {
        return Err(ReaderStartupError::Authority);
    }
    original.authority.checkpoint(&original.correlation)?;
    super::checkpoint(deadline)
}

/// Only the native call marks a possible child. A proven pre-call error or the
/// selected SDK's nonzero/no-child return clears that state; ambiguity does not.
pub(super) struct SpawnAttempt<'guard, 'authority, A: ReaderStartupAuthority> {
    original: &'guard mut UnspawnedReader<'authority, A>,
    deadline: u64,
    may_have_child: bool,
}
impl<A: ReaderStartupAuthority> SpawnAttempt<'_, '_, A> {
    pub(super) fn checkpoint(&self) -> Result<()> {
        check_original(self.original, self.deadline)
    }
    pub(super) fn begin_native_call(&mut self) {
        self.may_have_child = true;
    }
    pub(super) fn returned_no_child(&mut self) {
        self.may_have_child = false;
    }
}
impl<A: ReaderStartupAuthority> Drop for SpawnAttempt<'_, '_, A> {
    fn drop(&mut self) {
        if self.may_have_child
            && let Some(permit) = self.original.permit.take()
        {
            // No observed pid can be signaled or reaped. Preserve the
            // original payment BEFORE even a fallible/panicking report.
            std::mem::forget(permit);
            self.original.authority.record_unknown_process_identity(
                super::ReaderProcessIdentityUnknown {
                    correlation: self.original.correlation,
                },
            );
        }
    }
}

trait Platform {
    fn cohort(&mut self) -> Result<()>;
    fn defaults(&mut self) -> Result<()>;
    fn pair(&mut self) -> Result<(UnixStream, UnixStream)>;
    fn capacity(&mut self, stream: &UnixStream, option: libc::c_int) -> Result<libc::c_int>;
    fn configure(&mut self, stream: &UnixStream, option: libc::c_int) -> Result<()>;
    fn nonblocking(&mut self, stream: &UnixStream) -> Result<()> {
        stream
            .set_nonblocking(true)
            .map_err(|_| ReaderStartupError::Transport)
    }
}
struct Darwin;
impl Platform for Darwin {
    fn cohort(&mut self) -> Result<()> {
        platform::require_cohort()
    }
    fn defaults(&mut self) -> Result<()> {
        platform::require_defaults()
    }
    fn pair(&mut self) -> Result<(UnixStream, UnixStream)> {
        UnixStream::pair().map_err(|_| ReaderStartupError::Transport)
    }
    fn capacity(&mut self, stream: &UnixStream, option: libc::c_int) -> Result<libc::c_int> {
        platform::read_capacity(stream, option)
    }
    fn configure(&mut self, stream: &UnixStream, option: libc::c_int) -> Result<()> {
        platform::configure_capacity(stream, option)
    }
}

#[cfg(test)]
mod tests;

/// Fixed independent capacity policy. Both phases are prepaid, never inferred
/// from the later socket probe or borrowed from the NameNode TCP quote.
pub(super) fn selected_platform_requirements() -> Result<super::ReaderStartupPlatformRequirements> {
    platform::require_cohort()?;
    platform::require_defaults()?;
    let initial =
        usize::try_from(platform::INITIAL_CAPACITY).map_err(|_| ReaderStartupError::Funding)?;
    let configured =
        usize::try_from(platform::CONFIGURED_CAPACITY).map_err(|_| ReaderStartupError::Funding)?;
    let capacity_allowance_bytes = initial
        .checked_add(configured)
        .and_then(|bytes| bytes.checked_mul(2))
        .and_then(|bytes| bytes.checked_mul(6))
        .ok_or(ReaderStartupError::Funding)?;
    Ok(super::ReaderStartupPlatformRequirements {
        capacity_allowance_bytes,
    })
}

pub(super) fn selected_platform_working_layouts() -> [std::alloc::Layout; 4] {
    platform::selected_working_layouts()
}
