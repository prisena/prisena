//! Real S3 next/finish with scripted HTTP and the core's actual authority.
use super::*;
use crate::workspace_browser::{
    authority::Authority,
    core_tests::{directory, fixture_policy, slice},
    policy::Policy,
    scheduler::Scheduler,
};
use std::collections::VecDeque;
use std::sync::{Mutex, atomic::AtomicU64};
use transport::{BodySink, HttpResponse};

#[derive(Default)]
struct TestClock(AtomicU64);
impl BrowserClock for TestClock {
    fn now(&self) -> Tick {
        Tick(self.0.load(Ordering::Acquire))
    }
}
struct Bytes(u64);
impl RetainedOwnership for Bytes {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: self.0,
            ..LiveResources::default()
        }
    }
}
struct Reply {
    body: Vec<u8>,
    on_dispatch: Option<Box<dyn FnOnce() + Send>>,
}
struct Script(Mutex<VecDeque<Reply>>);
struct Body(Option<Vec<u8>>);
impl HttpBody for Body {
    async fn read(&mut self, sink: &mut impl BodySink) -> Result<bool, BrowserFailure> {
        match self.0.take() {
            Some(bytes) => {
                sink.accept(&bytes)?;
                Ok(true)
            }
            None => Ok(false),
        }
    }
}
impl HttpTransport for Script {
    type Body = Body;
    async fn execute(
        &self,
        _: &S3DiscoveryClient,
        _: reqwest::Request,
    ) -> Result<HttpResponse<Body>, BrowserFailure> {
        let reply = self
            .0
            .lock()
            .unwrap()
            .pop_front()
            .expect("scripted request");
        if let Some(hook) = reply.on_dispatch {
            hook();
        }
        Ok(HttpResponse {
            retry_after: None,
            status: 200,
            length: Some(reply.body.len() as u64),
            body: Body(Some(reply.body)),
        })
    }
}
fn page(name: &str, token: &str) -> Reply {
    Reply {
        body: format!("<ListBucketResult><EncodingType>url</EncodingType><IsTruncated>true</IsTruncated><NextContinuationToken>{token}</NextContinuationToken><Contents><Key>tables/{name}</Key><Size>1</Size></Contents></ListBucketResult>").into_bytes(),
        on_dispatch: None,
    }
}
fn operation() -> (S3Operation<Script>, Arc<TestClock>, Arc<Authority>) {
    let clock = Arc::new(TestClock::default());
    let policy = Policy::resolve(&fixture_policy()).unwrap();
    let authority =
        Arc::new(Authority::new(Scheduler::new(policy, clock.now()), clock.clone()).unwrap());
    let mut directory = directory();
    directory.locator.clear();
    let slice = slice(&directory, CompletionRule::S3DispatchedBeforeExpiry);
    authority
        .register(
            &slice,
            BrowserInterest::VisibleDirectory,
            WorkCost::default(),
        )
        .unwrap();
    let client = S3DiscoveryClient::for_test(
        "https://example.invalid/".parse().unwrap(),
        Some("warehouse"),
        "tables/",
    );
    let native_clock = clock.clone();
    let operation = S3Operation {
        health: EndpointHealth::unshared(Duration::from_secs(60))
            .admit(slice.id, clock.now())
            .unwrap(),
        idle_deadline: None,
        stop: S3Stop(Arc::new(StopState {
            operation: slice.id,
            reason: AtomicU8::new(0),
            wake: tokio::sync::Notify::new(),
        })),
        slice,
        client: Arc::new(client),
        transport: Arc::new(Script(Mutex::new(VecDeque::from([page("a", "next-a")])))),
        endpoint: EndpointKind::S3GeneralBucket,
        policy: S3Policy {
            input: ProtocolInputLimits {
                body_bytes: 8192,
                packet_bytes: 4096,
                ..policy.protocol
            },
            locator: policy.locators,
            native_page_entries: policy.projection.native_batch.count,
            capability_epoch: CapabilityEpoch(1),
            policy_epoch: policy.epoch,
            backoff_max: policy.calibration.backoff_max,
            health_capacity: policy.projection.directories.count,
        },
        clock: Arc::new(move || native_clock.now()),
        authority: authority.clone(),
        reserve: Arc::new(|bytes| Ok(Box::new(Bytes(bytes)))),
        checkpoint_bound: policy.projection.cursors.bytes,
        continuation: None,
        start_after: None,
        last_key: None,
        prefix: b"tables/".to_vec(),
        interval: None,
        end: None,
        terminal: false,
        accounting: S3Accounting::default(),
        pass_omissions: OmissionCounts::default(),
        paid: Paid::new(Box::new(Bytes(policy.slice.retained_bytes))),
        reservations: Box::new(Bytes(0)),
    };
    (operation, clock, authority)
}
fn demand() -> BatchDemand {
    BatchDemand {
        entries: 4,
        retained_bytes: 1_000_000,
        backpressure_budget: std::time::Duration::from_millis(100),
    }
}
fn partial(reason: StopReason) -> FinishReason {
    FinishReason::Partial {
        reason: if reason == StopReason::Deadline {
            BrowserLimitReason::Deadline
        } else {
            BrowserLimitReason::Entries
        },
        restart_required: false,
    }
}

#[tokio::test]
async fn s3_soft_pause_transfers_the_last_committed_checkpoint_after_drain() {
    for reason in [StopReason::Deadline, StopReason::Capacity] {
        for in_flight in [false, true] {
            let (mut operation, clock, authority) = operation();
            match operation.next(demand()).await {
                DriverStep::Batch(_) => {}
                DriverStep::Failed(error) => panic!("first page: {error:?}"),
                _ => panic!("first page must be a batch"),
            }
            let stop = operation.stop_handle();
            let stop_now = move || {
                if reason == StopReason::Deadline {
                    clock.0.store(100, Ordering::Release);
                }
                stop.request_stop(reason);
            };
            if in_flight {
                let mut reply = page("b", "next-b");
                reply.on_dispatch = Some(Box::new(stop_now));
                operation.transport.0.lock().unwrap().push_back(reply);
            } else {
                stop_now();
            }
            let DriverStep::Failed(error) = operation.next(demand()).await else {
                panic!("soft stop")
            };
            assert_eq!(
                error.code,
                if reason == StopReason::Deadline {
                    BrowserErrorCode::OperationExpired
                } else {
                    BrowserErrorCode::Limit
                }
            );
            let id = operation.slice.id;
            let settled = operation.finish(partial(reason)).await;
            assert!(
                settled.continuation.is_some(),
                "{reason:?}, in_flight={in_flight}"
            );
            let cursor = settled.continuation.unwrap();
            assert_eq!(cursor.token, "next-a");
            assert_eq!(cursor.last_key.as_ref().unwrap().name.bytes(), b"a");
            assert_eq!(
                settled.settlement.facts.resources,
                ResourceSettlement::TransferredToObservation
            );
            assert_eq!(
                settled.settlement.facts.cost.physical_attempts,
                if in_flight { 2 } else { 1 }
            );
            if in_flight {
                assert!(settled.settlement.facts.cost.late_bytes > 0);
            }
            let watcher = settled.settlement.remaining.unwrap();
            assert!(watcher.live_resources().bytes > 0);
            authority.retire(id).unwrap();
            drop(cursor);
            assert_eq!(watcher.live_resources(), LiveResources::default());
        }
    }
}

#[tokio::test]
async fn s3_hard_stop_overrides_soft_pause_and_refuses_checkpoint_transfer() {
    for soft in [StopReason::Deadline, StopReason::Capacity] {
        for hard in [
            StopReason::Cancelled,
            StopReason::OwnerReleased,
            StopReason::Revoked,
            StopReason::Rebinding,
        ] {
            let (mut operation, _, _) = operation();
            match operation.next(demand()).await {
                DriverStep::Batch(_) => {}
                DriverStep::Failed(error) => panic!("first page: {error:?}"),
                _ => panic!("first page must be a batch"),
            }
            let stop = operation.stop_handle();
            stop.request_stop(soft);
            stop.request_stop(hard);
            stop.request_stop(soft);
            assert_eq!(
                stop.check().unwrap_err().code,
                if hard == StopReason::Revoked {
                    BrowserErrorCode::Revoked
                } else {
                    BrowserErrorCode::Cancelled
                }
            );
            let settled = operation.finish(partial(soft)).await;
            assert!(settled.continuation.is_none());
            assert_eq!(
                settled.settlement.facts.resources,
                ResourceSettlement::Released
            );
            assert_eq!(settled.settlement.facts.live, LiveResources::default());
            assert!(settled.settlement.remaining.is_none());
        }
    }
}

#[tokio::test]
async fn s3_transfer_requires_partial_a_checkpoint_and_a_live_completion_fence() {
    for (has_checkpoint, reason, revoked) in [
        (false, partial(StopReason::Deadline), false),
        (
            true,
            FinishReason::Failed(failure(BrowserErrorCode::OperationExpired)),
            false,
        ),
        (
            true,
            FinishReason::Partial {
                reason: BrowserLimitReason::Deadline,
                restart_required: true,
            },
            false,
        ),
        (true, partial(StopReason::Deadline), true),
    ] {
        let (mut operation, _, _) = operation();
        if has_checkpoint {
            assert!(matches!(
                operation.next(demand()).await,
                DriverStep::Batch(_)
            ));
        }
        if revoked {
            Arc::get_mut(&mut operation.client)
                .unwrap()
                .set_browser_test_gates(|| Ok(()), || false);
        }
        operation.stop_handle().request_stop(StopReason::Deadline);
        let settled = operation.finish(reason).await;
        assert!(settled.continuation.is_none());
        assert_eq!(
            settled.settlement.facts.resources,
            ResourceSettlement::Released
        );
        assert_eq!(settled.settlement.facts.live, LiveResources::default());
        assert!(settled.settlement.remaining.is_none());
    }
}
