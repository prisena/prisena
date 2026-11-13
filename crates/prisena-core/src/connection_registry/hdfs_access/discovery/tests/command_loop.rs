//! Same production loop with fictitious protocol-owned values, no network.
use super::*;
struct Values;
impl DiscoveryProtocol for Values {
    type Directory = u8;
    type Cursor = u8;
    type Listing = u8;
}
struct MemorySession {
    closed: Arc<AtomicBool>,
    failure: bool,
}
impl Session<Values> for MemorySession {
    async fn open_directory(&mut self, _: &HdfsAbsolutePath) -> prisena_hdfs_nn::Result<u8> {
        if self.failure {
            Err(NnFailure::NotDirectory)
        } else {
            Ok(1)
        }
    }
    async fn list_first(&mut self, directory: u8) -> prisena_hdfs_nn::Result<u8> {
        assert_eq!(directory, 1);
        Ok(2)
    }
    async fn continue_listing(&mut self, cursor: u8) -> prisena_hdfs_nn::Result<u8> {
        assert_eq!(cursor, 2);
        Ok(3)
    }
    fn close(self) {
        self.closed.store(true, Ordering::Release);
    }
}
#[test]
fn hdfs_repair_production_loop_resets_deadlines_and_closes_all_listing_forms() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let mut fixture = Fixture::new();
        let mut operation = fixture.operation("alice");
        let original = operation.account();
        let exchange: Exchange<Values> = Exchange::default();
        let closed = Arc::new(AtomicBool::new(false));
        let control = operation.control.clone();
        let expires = control.deadline;
        let run = command_loop(
            MemorySession {
                closed: closed.clone(),
                failure: false,
            },
            &control,
            &exchange,
            expires,
        );
        let consumer = async {
            assert!(matches!(
                exchange.receive().await.unwrap(),
                Reply::Ready(Ok(_))
            ));
            let deadline = Instant::now() + Duration::from_millis(50);
            exchange
                .send(Command::Open {
                    path: HdfsAbsolutePath::new("/warehouse").unwrap(),
                    deadline,
                    _path_payment: original.reserve_owned(10).unwrap(),
                })
                .unwrap();
            assert!(matches!(
                exchange.receive().await.unwrap(),
                Reply::Opened(Ok(1))
            ));
            assert_eq!(control.nn_attempt_deadline(), control.deadline.min(expires));
            exchange
                .send(Command::List {
                    input: ListInput::First(1),
                    deadline,
                })
                .unwrap();
            assert!(matches!(
                exchange.receive().await.unwrap(),
                Reply::Listed(Ok(2))
            ));
            assert_eq!(control.nn_attempt_deadline(), control.deadline.min(expires));
            exchange
                .send(Command::List {
                    input: ListInput::Continue(2),
                    deadline,
                })
                .unwrap();
            assert!(matches!(
                exchange.receive().await.unwrap(),
                Reply::Listed(Ok(3))
            ));
            assert_eq!(control.nn_attempt_deadline(), control.deadline.min(expires));
            control.stop();
        };
        let (result, ()) = tokio::join!(run, consumer);
        assert_eq!(result, Err(HdfsAccessFailure::Canceled));
        assert!(closed.load(Ordering::Acquire));
        operation.drain_discovery().await.unwrap();
        assert!(original.snapshot().admission_closed);
        drop((control, operation));
        assert_retired(&original);
    })
    .unwrap();
}
#[test]
fn hdfs_repair_production_refusal_closes_transport_but_keeps_projection_until_stop() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let mut fixture = Fixture::new();
        let mut operation = fixture.operation("alice");
        let original = operation.account();
        let control = operation.control.clone();
        let exchange: Exchange<Values> = Exchange::default();
        let closed = Arc::new(AtomicBool::new(false));
        let run = command_loop(
            MemorySession {
                closed: closed.clone(),
                failure: true,
            },
            &control,
            &exchange,
            control.deadline,
        );
        let consumer = async {
            assert!(matches!(
                exchange.receive().await.unwrap(),
                Reply::Ready(Ok(_))
            ));
            exchange
                .send(Command::Open {
                    path: HdfsAbsolutePath::new("/warehouse").unwrap(),
                    deadline: control.deadline,
                    _path_payment: original.reserve_owned(10).unwrap(),
                })
                .unwrap();
            assert!(matches!(
                exchange.receive().await.unwrap(),
                Reply::Opened(Err(NnFailure::NotDirectory))
            ));
            assert!(closed.load(Ordering::Acquire));
            assert!(!original.snapshot().admission_closed);
            drop(original.reserve_owned(64).unwrap());
            control.stop();
        };
        let (result, ()) = tokio::join!(run, consumer);
        assert!(result.is_ok());
        operation.drain_discovery().await.unwrap();
        assert!(original.snapshot().admission_closed);
        drop((operation, control));
        assert_retired(&original);
    })
    .unwrap();
}
#[test]
fn hdfs_repair_shared_allowance_counts_original_kdc_assignments() {
    let limits = DiscoveryLimits {
        calls: 64,
        attempts: 8,
        stream_bytes: 4096,
        entries: 5000,
        connect: Duration::from_secs(5),
    };
    let assigned = ledger::AssignedSnapshot {
        physical_attempts: 3,
        kdc_exchanges: 3,
        kdc_stream_bytes: 1024,
        ..Default::default()
    };
    let allowance = nn_allowance(&limits, assigned).unwrap();
    assert_eq!(allowance.max_calls, 8 - 3 - 1);
    assert_eq!(allowance.max_stream_bytes, 3072);
    let limits = DiscoveryLimits { calls: 1, ..limits };
    assert_eq!(nn_allowance(&limits, assigned).unwrap().max_calls, 1);
    let limits = DiscoveryLimits {
        attempts: 4,
        ..limits
    };
    assert_eq!(
        nn_allowance(&limits, assigned),
        Err(HdfsAccessFailure::DiscoveryLimit(
            HdfsDiscoveryLimit::Requests
        ))
    );
}
