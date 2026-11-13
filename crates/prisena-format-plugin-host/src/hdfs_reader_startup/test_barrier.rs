//! Default-off actual startup/report-lane demultiplexer. The existing Reader
//! owner alone supplies phase/funding/full-bound release. No new lane/task/FD.
use super::{ReaderExecutionAuthority, ReaderStartupError as E, Result};
use bytes::native_funding::Charge;
use prisena_format_plugin_contract::{
    hdfs_reader::{Bootstrap, Correlation},
    reader_test_barrier as wire,
};
use std::{
    alloc::Layout,
    mem::ManuallyDrop,
    os::{
        fd::{AsRawFd, RawFd},
        unix::net::UnixStream,
    },
};
/// Affine borrow of the real process owner's control writer. No public raw-FD
/// constructor, Clone, descriptor duplication or ReaderProcess back-edge.
/// It must live only in the original fixed runner controller until retirement.
pub struct ReaderTestControlWriter {
    fd: RawFd,
}
impl ReaderTestControlWriter {
    pub(super) fn from_process(control: &UnixStream) -> Self {
        Self {
            fd: control.as_raw_fd(),
        }
    }
    /// One nonblocking syscall, never a UI-thread retry or a receipt for an
    /// incomplete write. The stream was set nonblocking by the actual lanes.
    ///
    /// # Safety
    /// Hold the SAME controller gate as retire_test_barrier_writer, verify the
    /// full genuine Reached echo/deadline and actual Source/Job/Reader identity,
    /// and reject after writer invalidation. Any error must cancel the original
    /// Reader; partial/unknown writes must never be retried or count as release.
    pub unsafe fn try_send_exact(&mut self, frame: &[u8; wire::FRAME_BYTES]) -> Result<()> {
        // MSG_DONTWAIT independently prevents an accidental blocking mode.
        let sent = unsafe {
            libc::send(
                self.fd,
                frame.as_ptr().cast(),
                frame.len(),
                libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL,
            )
        };
        if sent == wire::FRAME_BYTES as isize {
            Ok(())
        } else {
            Err(E::Transport)
        }
    }
}
struct State {
    sequence: wire::Sequence,
    bytes: [u8; wire::FRAME_BYTES],
}
pub(super) struct HostBarrier {
    state: Option<State>,
    payment: ManuallyDrop<Option<Charge>>,
}
/// Exact named test-factory shapes, never caller supplied amounts or a payer.
/// The wire buffer's 160 bytes are the sole explicit IPC subshare; copied
/// Sequence/Frame/nonce/poll controller state remains original-owned control.
pub fn requested_layouts() -> [Layout; 3] {
    [
        Layout::new::<HostBarrier>(),
        Layout::new::<wire::Frame>(),
        Layout::new::<[u8; 32]>(),
    ]
}
pub const IPC_BYTES: usize = wire::FRAME_BYTES;
impl HostBarrier {
    pub(super) fn prepare<A: ReaderExecutionAuthority>(
        authority: &A,
        bootstrap: &Bootstrap,
        supply_nonce: [u8; 32],
        until: u64,
    ) -> Result<Option<Self>> {
        let Some(phase) = authority.test_barrier_phase() else {
            return Ok(None);
        };
        // The actual authority derives these exact private source shapes; the
        // selector/controller supplies no layouts, amount or new account.
        let payment = authority.reserve_test_barrier()?;
        let mut barrier_nonce = [0; 32];
        getrandom::fill(&mut barrier_nonce).map_err(|_| E::Spawn)?;
        let now = super::monotonic_ns()?;
        let arm = wire::Frame::arm(
            phase,
            bootstrap.digest(),
            supply_nonce,
            barrier_nonce,
            until,
            now,
        )
        .map_err(|_| E::Protocol)?;
        let sequence = wire::Sequence::new(arm, until, now).map_err(|_| E::Protocol)?;
        let mut owner = Self {
            state: Some(State {
                sequence,
                bytes: [0; wire::FRAME_BYTES],
            }),
            payment: ManuallyDrop::new(Some(payment)),
        };
        arm.encode(&mut owner.state.as_mut().expect("actual state").bytes)
            .map_err(|_| E::Protocol)?;
        Ok(Some(owner))
    }
    pub(super) fn arm(&self) -> Result<wire::Frame> {
        let state = self.state.as_ref().ok_or(E::Protocol)?;
        wire::Frame::decode(&state.bytes).map_err(|_| E::Protocol)
    }
    pub(super) fn send_arm<A: ReaderExecutionAuthority>(
        &self,
        control: &mut UnixStream,
        until: u64,
        authority: &A,
        correlation: &Correlation,
    ) -> Result<()> {
        let state = self.state.as_ref().ok_or(E::Protocol)?;
        super::write_all_until(control, &state.bytes, until, authority, correlation)
    }
    pub(super) fn reached<A: ReaderExecutionAuthority>(
        &mut self,
        raw: &[u8],
        authority: &A,
        correlation: &Correlation,
    ) -> Result<()> {
        let reached = wire::Frame::decode(raw).map_err(|_| E::Protocol)?;
        let state = self.state.as_mut().ok_or(E::Protocol)?;
        state
            .sequence
            .observe_reached(reached, super::monotonic_ns()?)
            .map_err(|_| E::Protocol)?;
        authority.checkpoint(correlation)?;
        // The callback records/wakes only. The same report reader immediately
        // resumes and remains the sole Reader EOF/deadline observer. External
        // release uses the previously registered writer under its retire gate.
        authority.test_barrier_reached(reached)
    }
}
impl Drop for HostBarrier {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        self.state = None;
        // State/wire use has ended before the original owning charge Box can
        // run its consuming physical-free finalizer. No stack slice escapes.
        drop(unsafe { ManuallyDrop::take(&mut self.payment) });
    }
}

#[cfg(test)]
mod writer_tests {
    use super::*;
    use std::io::Read;
    #[test]
    fn real_same_control_writer_sends_one_exact_frame_and_peer_eof_refuses() {
        let (control, mut reader) = UnixStream::pair().unwrap();
        control.set_nonblocking(true).unwrap();
        let mut writer = ReaderTestControlWriter::from_process(&control);
        let frame = [7; wire::FRAME_BYTES];
        // SAFETY: this test owns the sole control stream and holds it live for
        // the entire synchronous write; no closer/reuser exists concurrently.
        unsafe { writer.try_send_exact(&frame) }.unwrap();
        let mut actual = [0; wire::FRAME_BYTES];
        reader.read_exact(&mut actual).unwrap();
        assert_eq!(actual, frame);
        drop(reader);
        // SAFETY: same sole live owner; the peer alone closed its distinct end.
        assert!(unsafe { writer.try_send_exact(&frame) }.is_err());
        drop(control);
    }
    #[test]
    fn saturated_same_control_writer_refuses_without_retry() {
        let (control, _reader) = UnixStream::pair().unwrap();
        control.set_nonblocking(true).unwrap();
        let mut writer = ReaderTestControlWriter::from_process(&control);
        let frame = [1; wire::FRAME_BYTES];
        // A finite socket has finite available buffer. No drain/extra thread,
        // blocking wait, timeout refresh or retry after the first refusal.
        let mut refused = false;
        for _ in 0..100_000 {
            // SAFETY: this test is the sole close/reuse owner, held live here.
            if unsafe { writer.try_send_exact(&frame) }.is_err() {
                refused = true;
                break;
            }
        }
        assert!(refused);
    }
}
