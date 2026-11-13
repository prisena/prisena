//! T-N2/T-N3: transport-policy test doubles, no sockets and no external peer.
use super::super::{
    ControlArc,
    tests::{Gate, assert_retired, poll},
};
use super::*;
use crate::connection_registry::RevocationGate;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

fn control(account: &ledger::OperationAccount) -> ControlArc<AuthorityControl> {
    ControlArc::new(AuthorityControl {
        mount_scope: std::sync::OnceLock::new(),
        gate: Arc::new(RevocationGate {
            credential_binding_id: "fictitious.binding".into(),
            revoked: AtomicBool::new(false),
            changed: tokio::sync::Notify::new(),
            active_leases: AtomicUsize::new(0),
        }),
        canceled: AtomicBool::new(false),
        stopping: AtomicBool::new(false),
        changed: tokio::sync::Notify::new(),
        deadline: account.deadline(),
        nn_deadline: Mutex::new(account.deadline()),
        last_wall: AtomicU64::new(0),
        now: Arc::new(SystemTime::now),
        account: account.clone(),
        _payment: account.reserve_kerberos_owned(4096).unwrap(),
    })
}
#[derive(Clone, Copy)]
enum Step {
    Connect,
    ConnectTimeout,
    EmptyEof,
    Reply,
    PartialPrefix,
    WriteFailure,
    ReadTimeout,
    Wait,
}
struct TestTransport {
    steps: Vec<Step>,
    calls: AtomicUsize,
    ports: Mutex<Vec<u16>>,
    gate: Gate,
}
impl TestTransport {
    fn new(steps: Vec<Step>) -> Self {
        Self {
            steps,
            calls: AtomicUsize::new(0),
            ports: Mutex::new(Vec::new()),
            gate: Gate::default(),
        }
    }
}
impl Transport for TestTransport {
    type Reply = Vec<u8>;
    async fn exchange(
        &self,
        attempt: Attempt<'_>,
        address: SocketAddr,
        _: &[u8],
        _: ExchangeAllowance,
        spending: &ledger::KdcAllowance,
    ) -> std::result::Result<Vec<u8>, AttemptFailure> {
        let index = self.calls.fetch_add(1, Ordering::SeqCst);
        self.ports.lock().unwrap().push(address.port());
        match self
            .steps
            .get(index)
            .or_else(|| self.steps.last())
            .copied()
            .unwrap()
        {
            Step::Connect => Err(AttemptFailure::Connect),
            Step::ConnectTimeout => Err(AttemptFailure::ConnectTimeout),
            Step::EmptyEof => Err(AttemptFailure::EmptyEof),
            Step::PartialPrefix => {
                attempt.answered.store(true, Ordering::Release);
                spending.record_received(1);
                Err(AttemptFailure::Terminal(HostFailure::Transport))
            }
            Step::WriteFailure => Err(AttemptFailure::Terminal(HostFailure::Transport)),
            Step::ReadTimeout => Err(AttemptFailure::Terminal(HostFailure::Deadline)),
            Step::Reply => {
                attempt.answered.store(true, Ordering::Release);
                spending.record_received(5);
                spending.record_logical_reply(1);
                Ok(vec![0x7e]) // reply contents cannot authorize switching
            }
            Step::Wait => {
                let _task = attempt.account.reserve_kerberos_task(1024).unwrap();
                self.gate.wait().await;
                Err(AttemptFailure::EmptyEof)
            }
        }
    }
}
fn addresses() -> [Option<SocketAddr>; 8] {
    let mut addresses = [None; 8];
    addresses[0] = Some("127.0.0.1:18088".parse().unwrap());
    addresses[1] = Some("127.0.0.1:18089".parse().unwrap());
    addresses
}
fn allowance(account: &ledger::OperationAccount, ordinal: usize) -> ExchangeAllowance {
    ExchangeAllowance {
        ordinal,
        max_reply_bytes: 64 * 1024,
        deadline: account.deadline(),
    }
}
#[tokio::test]
async fn refuses_kdc_switching_after_any_reply_and_burns_each_permitted_attempt() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK
        .lock()
        .await;
    for first in [Step::Connect, Step::ConnectTimeout, Step::EmptyEof] {
        let account = ledger::HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(10))
            .unwrap();
        let control = control(&account);
        let io = KdcIo::with_transport(
            addresses(),
            &control,
            &account,
            TestTransport::new(vec![first, Step::Reply, Step::Connect]),
        );
        assert_eq!(
            io.exchange(&[1], allowance(&account, 1)).await.unwrap(),
            [0x7e]
        );
        assert_eq!(*io.transport.ports.lock().unwrap(), [18088, 18089]);
        assert_eq!(io.answered_endpoint_ordinal(), Some(2));
        assert_eq!(account.snapshot().assigned.kdc_exchanges, 2);
        assert_eq!(
            io.exchange(&[1], allowance(&account, 2)).await.unwrap_err(),
            HostFailure::Transport
        );
        assert_eq!(io.transport.calls.load(Ordering::SeqCst), 3);
        assert_eq!(account.snapshot().assigned.kdc_exchanges, 3);
        drop(io);
        drop(control);
        assert_retired(&account);
    }
    for first in [Step::PartialPrefix, Step::WriteFailure, Step::ReadTimeout] {
        let account = ledger::HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(10))
            .unwrap();
        let control = control(&account);
        let io = KdcIo::with_transport(
            addresses(),
            &control,
            &account,
            TestTransport::new(vec![first, Step::Reply]),
        );
        assert!(io.exchange(&[1], allowance(&account, 1)).await.is_err());
        assert_eq!(io.transport.calls.load(Ordering::SeqCst), 1);
        assert_eq!(account.snapshot().assigned.kdc_exchanges, 1);
        drop(io);
        drop(control);
        assert_retired(&account);
    }
}
#[tokio::test]
async fn refuses_exchange_reuse_after_cancellation_without_refunding_assignments() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK
        .lock()
        .await;
    let account = ledger::HdfsAggregate::global()
        .begin_host_operation(Instant::now() + Duration::from_secs(10))
        .unwrap();
    let control = control(&account);
    let io = KdcIo::with_transport(
        addresses(),
        &control,
        &account,
        TestTransport::new(vec![Step::Wait]),
    );
    let baseline = account.snapshot().live;
    let mut exchange = Box::pin(io.exchange(&[1], allowance(&account, 1)));
    assert!(poll(exchange.as_mut()).is_pending());
    assert_eq!(account.snapshot().live.tasks, baseline.tasks + 1);
    control.canceled.store(true, Ordering::Release);
    control.changed.notify_waiters();
    drop(exchange);
    assert_eq!(account.snapshot().live, baseline);
    assert_eq!(
        io.exchange(&[1], allowance(&account, 2)).await.unwrap_err(),
        HostFailure::Canceled
    );
    assert_eq!(account.snapshot().assigned.kdc_exchanges, 1);
    assert_eq!(io.transport.calls.load(Ordering::SeqCst), 1);
    drop(io);
    drop(control);
    assert_retired(&account);
}
#[test]
fn refuses_zero_or_oversized_kdc_frames_before_allocation() {
    for length in [0u32, 65537, u32::MAX] {
        assert_eq!(
            reply_length(length.to_be_bytes(), 65536),
            Err(HostFailure::Budget)
        );
    }
    assert_eq!(reply_length(65536u32.to_be_bytes(), 65536), Ok(65536));
    assert_eq!(reply_length(1u32.to_be_bytes(), 65536), Ok(1));
}

#[tokio::test]
async fn refuses_failover_when_the_original_exchange_allowance_is_exhausted() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK
        .lock()
        .await;
    let account = ledger::HdfsAggregate::global()
        .begin_host_operation(Instant::now() + Duration::from_secs(10))
        .unwrap();
    let control = control(&account);
    let io = KdcIo::with_transport(
        addresses(),
        &control,
        &account,
        TestTransport::new(vec![Step::Connect]),
    );
    let mut refused = false;
    for ordinal in 1..=usize::try_from(ledger::KDC_EXCHANGE_CEILING).unwrap() {
        if io.exchange(&[1], allowance(&account, ordinal)).await == Err(HostFailure::Budget) {
            refused = true;
            break;
        }
    }
    assert!(refused);
    assert_eq!(
        account.snapshot().assigned.kdc_exchanges,
        ledger::KDC_EXCHANGE_CEILING
    );
    assert_eq!(
        io.transport.calls.load(Ordering::SeqCst),
        usize::try_from(ledger::KDC_EXCHANGE_CEILING).unwrap()
    );
    drop(io);
    drop(control);
    assert_retired(&account);
}

/// The final body write can succeed just before cancellation becomes visible.
/// Its dispatch fact must survive the next control check, without opening TCP.
#[test]
fn refuses_to_erase_preauth_dispatch_when_cancellation_races_the_final_write() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let account = ledger::HdfsAggregate::global()
        .begin_host_operation(Instant::now() + Duration::from_secs(10))
        .unwrap();
    let control = control(&account);
    let answered = AtomicBool::new(false);
    let dispatch = DispatchState::default();
    let attempt = Attempt {
        control: &control,
        account: &account,
        answered: &answered,
        dispatch: &dispatch,
    };
    attempt.sent_body_progress(false, true); // a framing prefix is not preauth
    attempt.sent_body_progress(true, false); // an incomplete body is not sent
    assert!(!dispatch.uncertain());
    control.canceled.store(true, Ordering::Release);
    attempt.sent_body_progress(true, true);
    assert_eq!(attempt.check(), Err(HostFailure::Canceled));
    assert!(dispatch.uncertain());
    dispatch.result_known();
    assert!(!dispatch.uncertain());
    drop(control);
    assert_retired(&account);
}

#[tokio::test]
async fn hdfs_repair_kdc_slice_limits_refuse_before_transport_with_exact_axis() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK
        .lock()
        .await;
    for (bytes, attempts, expected) in [
        (1, 73, super::super::HdfsDiscoveryLimit::Bytes),
        (
            32 * 1024 * 1024,
            0,
            super::super::HdfsDiscoveryLimit::Requests,
        ),
    ] {
        let account = ledger::HdfsAggregate::global()
            .begin_host_operation(Instant::now() + Duration::from_secs(10))
            .unwrap();
        let control = control(&account);
        let mut io = KdcIo::with_transport(
            addresses(),
            &control,
            &account,
            TestTransport::new(vec![Step::Reply]),
        );
        io.limit_discovery(bytes, attempts);
        assert_eq!(
            io.exchange(&[1], allowance(&account, 1)).await.err(),
            Some(HostFailure::Budget)
        );
        assert_eq!(io.discovery_limit(), Some(expected));
        assert_eq!(io.transport.calls.load(Ordering::SeqCst), 0);
        drop(io);
        drop(control);
        assert_retired(&account);
    }
}
