mod native;
mod wp9;

use super::*;
use std::collections::{HashMap, VecDeque};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU64},
};
use transport::{BodySink, HttpResponse};

fn policy() -> S3Policy {
    S3Policy {
        input: ProtocolInputLimits {
            body_bytes: 1024 * 1024,
            packet_bytes: 8192,
            line_bytes: 4096,
            collection_items: 1000,
            decoded_bytes: 4 * 1024 * 1024,
            native_continuation_bytes: 2048,
            read_ahead: CountAndBytes { count: 0, bytes: 0 },
        },
        locator: LocatorLimits {
            raw_name_bytes: 1024,
            locator_bytes: 1024,
            metadata_bytes: 1024,
            depth: 8,
        },
        native_page_entries: 500,
        capability_epoch: CapabilityEpoch(1),
        policy_epoch: PolicyEpoch(1),
        backoff_max: Duration::from_secs(60),
        health_capacity: 256,
    }
}

fn directory() -> DirectoryBinding {
    DirectoryBinding {
        expected_identity: None,
        owner: NativeOwner {
            window: OwnerId(1),
            document: OwnerDocumentEpoch(1),
        },
        root: BrowserRootId("root".into()),
        mount_epoch: MountAuthorityEpoch(1),
        directory_epoch: DirectoryBindingEpoch::after(0).unwrap(),
        locator: Vec::new(),
    }
}

fn binding() -> BindingRevision {
    BindingRevision {
        connection: "connection".into(),
        revision: "revision-test".into(),
        binding: "binding".into(),
        endpoint: "endpoint".into(),
        trust_epoch: 1,
    }
}

fn request(id: u64, acquisition: BrowserLeaseAcquisition) -> PreparationRequest {
    PreparationRequest {
        native_retry_origin: PreparationRetryOrigin::None,
        id: OperationId(id),
        owner: directory().owner,
        pass: PassId(1),
        binding: Some(binding()),
        directory: directory(),
        scope: NativeScope::Directory,
        query: BrowserQuery {
            sort: BrowserSort::SourceOrder,
            name_filter: None,
        },
        purpose: OperationPurpose::InitialEnumeration,
        limits: SliceLimits {
            connect: std::time::Duration::from_secs(5),
            handshake_input_bytes: 8 * 1024 * 1024,
            logical_requests: 10,
            physical_attempts: 30,
            batches: 10,
            entries: 2000,
            source_bytes: 16 * 1024 * 1024,
            retained_bytes: 8 * 1024 * 1024,
            wall: Duration::from_secs(10),
        },
        cleanup: CleanupLimits {
            calls: 1,
            bytes: 0,
            tasks: 0,
            grace: Duration::from_secs(1),
        },
        capability_epoch: CapabilityEpoch(1),
        policy_epoch: PolicyEpoch(1),
        completion_rule: CompletionRule::S3DispatchedBeforeExpiry,
        acquisition,
        scheduling_class: BrowserInterest::VisibleDirectory,
        reservation_deadline: Tick(1000),
    }
}

fn demand() -> BatchDemand {
    BatchDemand {
        entries: 500,
        retained_bytes: 4 * 1024 * 1024,
        backpressure_budget: std::time::Duration::from_millis(10_000),
    }
}
fn key(name: &[u8], facet: BrowserFacet) -> RawKey {
    RawKey {
        name: RawName::new(name.to_vec(), 1024).unwrap(),
        comparator: BrowserComparator::Utf8UnsignedBytes,
        facet,
    }
}
fn object(name: &str) -> String {
    format!(
        "<Contents><Key>{name}</Key><Size>42</Size><LastModified>2026-10-29T11:12:13.123Z</LastModified><ETag>&quot;validator&quot;</ETag></Contents>"
    )
}
fn page(items: &str, token: Option<&str>) -> String {
    format!(
        "<ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"><EncodingType>url</EncodingType><IsTruncated>{}</IsTruncated>{}{items}</ListBucketResult>",
        token.is_some(),
        token.map_or(String::new(), |token| format!(
            "<NextContinuationToken>{token}</NextContinuationToken>"
        ))
    )
}

fn parse(
    body: &[u8],
    chunk_size: usize,
    limits: xml::XmlLimits,
) -> Result<xml::Page, BrowserFailure> {
    let mut parser = xml::ListParser::new(limits, b"tables/")?;
    for chunk in body.chunks(chunk_size) {
        parser.feed(chunk)?;
    }
    parser.finish().map_err(|page| page.failure)
}

#[test]
fn streaming_xml_preserves_exact_keys_metadata_and_object_prefix_facets() {
    let body = page(
        &(object("tables/a%25+%2B%00%01%FF%FE")
            + &object("tables/same")
            + "<CommonPrefixes><Prefix>tables/same/</Prefix></CommonPrefixes>"),
        None,
    );
    for size in [1, 2, 7, 61, body.len()] {
        let parsed = parse(
            body.as_bytes(),
            size,
            policy().xml(500, 1024 * 1024, 4 * 1024 * 1024),
        )
        .unwrap();
        assert_eq!(parsed.entries[0].key.name.bytes(), b"a% +\0\x01\xff\xfe");
        assert_eq!(parsed.entries[0].size, Some(42));
        assert_eq!(parsed.entries[0].etag.as_deref(), Some("\"validator\""));
        assert!(parsed.entries[0].identity.is_none());
        assert_eq!(
            parsed.entries[0].modified.as_ref().unwrap().nanoseconds,
            123_000_000
        );
        assert_eq!(
            parsed.entries[0].modified.as_ref().unwrap().precision,
            BrowserTimePrecision::Milliseconds
        );
        assert_eq!(parsed.entries[1].key.name.bytes(), b"same");
        assert_eq!(parsed.entries[2].key.name.bytes(), b"same/");
        assert_ne!(parsed.entries[1].key.facet, parsed.entries[2].key.facet);
        assert_eq!(parsed.omissions, OmissionCounts::default());
    }
}

#[test]
fn url_encoded_names_distinguish_spaces_from_literal_plus() {
    let body = page(
        &(object("tables/a+b")
            + &object("tables/a%2Bb")
            + "<CommonPrefixes><Prefix>tables/my+folder/</Prefix></CommonPrefixes>"),
        None,
    );
    let parsed = parse(body.as_bytes(), 1, policy().xml(10, 8192, 65536)).unwrap();
    assert_eq!(parsed.entries[0].key.name.bytes(), b"a b");
    assert_eq!(parsed.entries[1].key.name.bytes(), b"a+b");
    assert_eq!(parsed.entries[2].key.name.bytes(), b"my folder/");
}

#[test]
fn bad_key_encoding_is_counted_without_replacement_or_collisions() {
    let body = page(
        &(object("tables/%")
            + &object("tables/%GG")
            + &object("tables/%E9")
            + &object("tables/%EF%BF%BD")),
        None,
    );
    let parsed = parse(body.as_bytes(), 1, policy().xml(10, 8192, 65536)).unwrap();
    assert_eq!(parsed.omissions.unrepresentable, 2);
    assert_eq!(parsed.entries.len(), 2);
    assert_eq!(parsed.entries[0].key.name.bytes(), b"\xe9");
    assert_eq!(parsed.entries[1].key.name.bytes(), b"\xef\xbf\xbd");
    assert_eq!(
        CompletenessBasis::ServerReported.after_end(parsed.omissions),
        CompletenessBasis::KnownTruncated
    );
}

#[test]
fn xml_invalid_keys_are_counted_and_invalidate_the_whole_document() {
    for name in ["tables/\u{1}", "tables/&#x0;"] {
        let body = page(&object(name), None);
        let mut parser = xml::ListParser::new(policy().xml(10, 8192, 65536), b"tables/").unwrap();
        let error = parser.feed(body.as_bytes()).err().unwrap();
        assert_eq!(error.code, BrowserErrorCode::Protocol);
        assert_eq!(parser.omissions.unrepresentable, 1);
    }
}

#[test]
fn malformed_successful_xml_is_never_an_empty_directory() {
    let valid = page("", None);
    let malformed = [
        String::new(),
        "<Other/>".into(),
        "<ListBucketResult>".into(),
        valid.replace("</ListBucketResult>", ""),
        valid.clone() + &valid,
        valid.replace("false", "maybe"),
        valid.replace("false", "true"),
        valid.replace("<IsTruncated>false</IsTruncated>", ""),
        valid.replace("<EncodingType>url</EncodingType>", ""),
        valid.replace("url", "gzip"),
        valid.replace("</EncodingType>", "</Wrong>"),
        page("<Contents/>", None),
        page("<Contents><Key>x<Key>y</Key></Key></Contents>", None),
        page(&object("outside/scope"), None),
        page(&object("tables/a/b"), None),
        page(&object("tables/&unknown;"), None),
        format!("<!DOCTYPE ListBucketResult [<!ENTITY x 'boom'>]>{valid}"),
        page("<IsTruncated>false</IsTruncated>", None),
        page("<NextContinuationToken>extra</NextContinuationToken>", None),
    ];
    for body in malformed {
        let error = parse(body.as_bytes(), 1, policy().xml(10, 65536, 65536))
            .err()
            .unwrap_or_else(|| panic!("accepted {body:?}"));
        assert_eq!(error.code, BrowserErrorCode::Protocol, "{body:?}");
    }
}

#[test]
fn all_allocation_axes_are_checked_before_growth() {
    let limits = policy().xml(10, 65536, 65536);
    let body = page(&object("tables/first"), None);
    let mut small_body = limits;
    small_body.body = body.len() - 1;
    assert_eq!(
        parse(body.as_bytes(), 1, small_body).err().unwrap().code,
        BrowserErrorCode::Limit
    );
    let mut small_element = limits;
    small_element.element = 32;
    assert_eq!(
        parse(body.as_bytes(), 1, small_element).err().unwrap().code,
        BrowserErrorCode::Limit
    );
    let mut small_text = limits;
    small_text.text = 3;
    assert_eq!(
        parse(body.as_bytes(), 1, small_text).err().unwrap().code,
        BrowserErrorCode::Limit
    );
    let mut small_items = limits;
    small_items.items = 1;
    assert_eq!(
        parse(
            page(&(object("tables/a") + &object("tables/b")), None).as_bytes(),
            1,
            small_items
        )
        .err()
        .unwrap()
        .limiting_axis,
        Some(BrowserLimitReason::Entries)
    );
    let mut small_retained = limits;
    small_retained.retained = 1;
    assert_eq!(
        xml::ListParser::new(small_retained, b"")
            .err()
            .unwrap()
            .code,
        BrowserErrorCode::Limit
    );
    let long_name = "a".repeat(1025);
    let parsed = parse(page(&object(&long_name), None).as_bytes(), 1, limits).unwrap();
    assert_eq!(parsed.omissions.unrepresentable, 1);
    assert!(parsed.entries.is_empty());
    let oversized_token = "t".repeat(2049);
    assert_eq!(
        parse(page("", Some(&oversized_token)).as_bytes(), 1, limits)
            .err()
            .unwrap()
            .code,
        BrowserErrorCode::Limit
    );
}

#[derive(Default)]
struct Gates {
    revoked: AtomicBool,
    expired: AtomicBool,
    locked: AtomicBool,
    acquired: AtomicU64,
    generation_expires: AtomicU64,
    mixed_modes: AtomicBool,
}

struct FakeSource {
    client: Arc<S3DiscoveryClient>,
    gates: Arc<Gates>,
    acquisition: BrowserLeaseAcquisition,
    binding: BindingRevision,
    endpoint: EndpointKind,
}

impl LeaseSource for FakeSource {
    fn accepts_acquisition(&self, mode: BrowserLeaseAcquisition) -> bool {
        mode == self.acquisition
            || (self.gates.mixed_modes.load(Ordering::Acquire)
                && mode == BrowserLeaseAcquisition::FreshPerOperation)
    }
    async fn acquire_for(
        &self,
        mode: BrowserLeaseAcquisition,
        cost: &mut WorkCost,
    ) -> Result<AcquiredLease, BrowserFailure> {
        let source = FakeSource {
            client: self.client.clone(),
            gates: self.gates.clone(),
            acquisition: mode,
            binding: self.binding.clone(),
            endpoint: self.endpoint,
        };
        let lease = source.acquire().await?;
        cost.authentications = u64::from(mode == BrowserLeaseAcquisition::FreshPerOperation);
        Ok(lease)
    }
    fn acquisition(&self) -> BrowserLeaseAcquisition {
        self.acquisition
    }
    fn binding(&self) -> &BindingRevision {
        &self.binding
    }
    fn endpoint(&self) -> EndpointKind {
        self.endpoint
    }
    fn prefix(&self) -> &[u8] {
        b"tables/"
    }
    async fn acquire(&self) -> Result<AcquiredLease, BrowserFailure> {
        let generation = if self.acquisition == BrowserLeaseAcquisition::FreshPerOperation {
            if self.gates.locked.load(Ordering::Acquire) {
                return Err(failure(BrowserErrorCode::CredentialUnavailable));
            }
            self.gates.acquired.fetch_add(1, Ordering::AcqRel) + 1
        } else {
            100
        };
        Ok(AcquiredLease {
            client: Arc::clone(&self.client),
            generation: Generation {
                id: GenerationId(generation),
                expires: match self.gates.generation_expires.load(Ordering::Acquire) {
                    0 => None,
                    expiry => Some(Tick(expiry)),
                },
            },
        })
    }
}

struct Answer {
    status: u16,
    body: Vec<u8>,
    length: Option<u64>,
    hook: Option<Box<dyn FnOnce() + Send>>,
    pause: Option<Arc<tokio::sync::Notify>>,
    fail_after: Option<usize>,
}
impl Answer {
    fn xml(body: String) -> Self {
        Self {
            status: 200,
            body: body.into_bytes(),
            length: None,
            hook: None,
            pause: None,
            fail_after: None,
        }
    }
}
#[derive(Clone)]
struct FakeHttp {
    answers: Arc<Mutex<VecDeque<Answer>>>,
    requests: Arc<Mutex<Vec<String>>>,
}
struct FakeBody {
    bytes: Vec<u8>,
    position: usize,
    fail_after: Option<usize>,
}

impl HttpBody for FakeBody {
    async fn read(&mut self, sink: &mut impl BodySink) -> Result<bool, BrowserFailure> {
        if self.fail_after.is_some_and(|after| self.position >= after) {
            return Err(failure(BrowserErrorCode::EndpointUnavailable));
        }
        if self.position == self.bytes.len() {
            return Ok(false);
        }
        let end = (self.position + 17).min(self.bytes.len());
        sink.accept(&self.bytes[self.position..end])?;
        self.position = end;
        Ok(true)
    }
}

impl HttpTransport for FakeHttp {
    type Body = FakeBody;
    async fn execute(
        &self,
        _client: &S3DiscoveryClient,
        request: reqwest::Request,
    ) -> Result<HttpResponse<FakeBody>, BrowserFailure> {
        self.requests
            .lock()
            .unwrap()
            .push(request.url().as_str().to_owned());
        let answer = self
            .answers
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected actual HTTP attempt");
        if let Some(hook) = answer.hook {
            hook();
        }
        if let Some(pause) = answer.pause {
            pause.notified().await;
        }
        Ok(HttpResponse {
            retry_after: None,
            status: answer.status,
            length: answer.length,
            body: FakeBody {
                bytes: answer.body,
                position: 0,
                fail_after: answer.fail_after,
            },
        })
    }
}

struct Reserved(u64);
impl RetainedOwnership for Reserved {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: self.0,
            permits: 1,
            ..LiveResources::default()
        }
    }
}

struct FakeAuthority {
    on_admit: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    next: AtomicU64,
    registered: Mutex<HashMap<DispatchId, RegisteredTicket<DispatchTicket>>>,
    outcomes: Mutex<Vec<RequestOutcome>>,
    now: Arc<AtomicU64>,
    retained_on_settlement: Mutex<Option<Box<dyn RetainedOwnership>>>,
}
impl FakeAuthority {
    fn new(now: Arc<AtomicU64>) -> Self {
        Self {
            on_admit: Mutex::new(None),
            next: AtomicU64::new(1),
            registered: Mutex::new(HashMap::new()),
            outcomes: Mutex::new(Vec::new()),
            now,
            retained_on_settlement: Mutex::new(None),
        }
    }
}

impl OperationAuthority for FakeAuthority {
    fn clock(&self) -> &dyn crate::workspace_browser::contract::BrowserClock {
        self
    }
    fn admit_delivery(&self, ticket: &DispatchTicket) -> Result<(), Box<RefusedResult>> {
        if validate_registered_ticket(self.registered.lock().unwrap().get(&ticket.id), ticket)
            .is_ok()
            && self.clock().now() < ticket.deadline
        {
            Ok(())
        } else {
            Err(Box::new(RefusedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                failure: crate::workspace_browser::policy::failure(BrowserErrorCode::Revoked),
                cost: WorkCost::default(),
            }))
        }
    }

    fn admit_request(
        &self,
        slice: &OperationSlice,
        intent: RequestIntent,
    ) -> Result<DispatchTicket, BrowserFailure> {
        let id = DispatchId(self.next.fetch_add(1, Ordering::AcqRel));
        let make = || DispatchTicket {
            id,
            authority: AuthorityId(1),
            operation: slice.id,
            owner: slice.owner.clone(),
            directory_epoch: slice.directory.directory_epoch,
            capability_epoch: slice.capability_epoch,
            generation: slice.generation.map(|g| g.id),
            dispatched_at: Tick(self.now.load(Ordering::Acquire)),
            deadline: slice.completion_rule.attempt_deadline(
                intent.requested_deadline,
                slice.deadline,
                slice.generation.and_then(|g| g.expires),
            ),
            rule: slice.completion_rule,
        };
        self.registered.lock().unwrap().insert(
            id,
            RegisteredTicket {
                facts: make(),
                consumed: false,
            },
        );
        if let Some(hook) = self.on_admit.lock().unwrap().take() {
            hook();
        }
        Ok(make())
    }
    fn complete_request(
        &self,
        ticket: DispatchTicket,
        outcome: RequestOutcome,
    ) -> CompletionDecision {
        let mut registered = self.registered.lock().unwrap();
        if let Err(error) = validate_registered_ticket(registered.get(&ticket.id), &ticket) {
            return CompletionDecision::InvalidTicket(error);
        }
        registered.get_mut(&ticket.id).unwrap().consumed = true;
        self.outcomes.lock().unwrap().push(outcome.clone());
        match outcome.result {
            Ok(()) => CompletionDecision::Observed(ObservedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                evidence: ObservationEvidence {
                    interval: ObservationInterval {
                        start: ticket.dispatched_at,
                        end: outcome.completed_at,
                    },
                    native_sequence: NativeObservationSequence(ticket.id.0),
                    entry_generation: None,
                    directory_epoch: ticket.directory_epoch,
                    capability_epoch: ticket.capability_epoch,
                },
            }),
            Err(failure) => CompletionDecision::Refused(RefusedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                failure,
                cost: outcome.cost,
            }),
        }
    }
    fn admit_cleanup(
        &self,
        _: OperationId,
        _: CleanupAction,
    ) -> Result<CleanupTicket, BrowserFailure> {
        panic!("no S3 protocol cleanup request is needed")
    }
    fn complete_cleanup(&self, _: CleanupTicket, _: WorkCost) -> Result<(), TicketRefusal> {
        panic!("no cleanup ticket")
    }
    fn settle_operation(
        &self,
        operation: OperationId,
        facts: SettlementFacts,
        remaining: Option<Box<dyn RetainedOwnership>>,
    ) -> Settlement {
        Settlement {
            operation,
            facts,
            remaining: combine_owners(
                remaining,
                self.retained_on_settlement.lock().unwrap().take(),
            ),
        }
    }
}

struct Harness {
    driver: S3Driver<FakeSource, FakeHttp>,
    http: FakeHttp,
    gates: Arc<Gates>,
    authority: Arc<FakeAuthority>,
    now: Arc<AtomicU64>,
}
impl Harness {
    fn new(
        answers: Vec<Answer>,
        endpoint: EndpointKind,
        acquisition: BrowserLeaseAcquisition,
    ) -> Self {
        let gates = Arc::new(Gates::default());
        let mut client = S3DiscoveryClient::for_test(
            "https://example.invalid/".parse().unwrap(),
            Some("warehouse"),
            "tables/",
        );
        let authorize = Arc::clone(&gates);
        let complete = Arc::clone(&gates);
        client.set_browser_test_gates(
            move || {
                use crate::connection_registry::AccessLeaseError;
                if authorize.revoked.load(Ordering::Acquire) {
                    Err(AccessLeaseError::Revoked)
                } else if authorize.expired.load(Ordering::Acquire) {
                    Err(AccessLeaseError::Expired)
                } else {
                    Ok(())
                }
            },
            move || !complete.revoked.load(Ordering::Acquire),
        );
        let source = FakeSource {
            client: Arc::new(client),
            gates: Arc::clone(&gates),
            acquisition,
            binding: binding(),
            endpoint,
        };
        let http = FakeHttp {
            answers: Arc::new(Mutex::new(answers.into())),
            requests: Arc::new(Mutex::new(Vec::new())),
        };
        let now = Arc::new(AtomicU64::new(1));
        let clock_now = Arc::clone(&now);
        let driver = S3Driver::new(
            source,
            http.clone(),
            directory(),
            policy(),
            Arc::new(move || Tick(clock_now.load(Ordering::Acquire))),
            Arc::new(|bytes| Ok(Box::new(Reserved(bytes)))),
        )
        .unwrap();
        Self {
            driver,
            http,
            gates,
            authority: Arc::new(FakeAuthority::new(Arc::clone(&now))),
            now,
        }
    }
    async fn begin(
        &self,
        request: PreparationRequest,
        work: NamespaceWork<S3Continuation>,
    ) -> Result<S3Operation<FakeHttp>, BrowserFailure> {
        let stop = self.driver.new_stop_handle(request.id);
        let prepared = self
            .driver
            .prepare(request, stop.clone())
            .await
            .map_err(|error| error.failure)?
            .into_operation()
            .map_err(|error| error.failure)?;
        self.driver
            .begin(prepared, work, stop, self.authority.clone())
            .map_err(|error| error.failure)
    }
    async fn operation(&self) -> S3Operation<FakeHttp> {
        self.begin(
            request(1, self.driver.lease_acquisition()),
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
        )
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn http_200_invalid_xml_returns_protocol_and_settles_the_attempt() {
    let harness = Harness::new(
        vec![Answer::xml("<nonsense/>".into())],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::Protocol,
            ..
        })
    ));
    assert_eq!(harness.http.requests.lock().unwrap().len(), 1);
    assert_eq!(harness.authority.outcomes.lock().unwrap().len(), 1);
    let settlement = operation
        .finish(FinishReason::Failed(failure(BrowserErrorCode::Protocol)))
        .await;
    assert_eq!(
        settlement.settlement.facts.resources,
        ResourceSettlement::Released
    );
    assert!(settlement.continuation.is_none());
}

#[tokio::test]
async fn ordered_relisting_preserves_unsigned_key_order() {
    let harness = Harness::new(
        vec![Answer::xml(page(
            &(object("tables/a-")
                + &object("tables/%FF")
                + "<CommonPrefixes><Prefix>tables/a/</Prefix></CommonPrefixes>"),
            None,
        ))],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let after = key(b"a", BrowserFacet::Object);
    let mut req = request(1, harness.driver.lease_acquisition());
    req.scope = NativeScope::KeyRange {
        after: Some(after.clone()),
        through: None,
    };
    let mut operation = harness
        .begin(
            req,
            NamespaceWork::Enumerate(EnumerationStart::StartAfter(after)),
        )
        .await
        .unwrap();
    let DriverStep::Batch(batch) = operation.next(demand()).await else {
        panic!("batch")
    };
    assert_eq!(
        batch
            .entries
            .iter()
            .map(|entry| entry.key.name.bytes())
            .collect::<Vec<_>>(),
        [b"a-".as_slice(), b"a/", b"\xff"]
    );
    let request = harness.http.requests.lock().unwrap()[0].clone();
    assert!(request.contains("start-after=tables%2Fa"));
    assert!(request.contains("encoding-type=url"));
    assert!(request.contains("delimiter=%2F"));
    let DriverStep::End(end) = operation.next(demand()).await else {
        panic!("end")
    };
    assert_eq!(end.signal, CompletionSignal::IsTruncatedFalse);
    assert!(matches!(
        end.completed_basis(),
        Some(CompletenessBasis::Qualified { .. })
    ));
    let settlement = operation.finish(FinishReason::End).await;
    assert_eq!(
        settlement.settlement.facts.resources,
        ResourceSettlement::TransferredToObservation
    );
    let remaining = settlement.settlement.remaining.unwrap();
    assert!(remaining.live_resources().bytes > 0);
    drop(batch);
    assert_eq!(remaining.live_resources(), LiveResources::default());
}

#[tokio::test]
async fn continuation_is_one_use_and_bound_to_original_pass_and_query() {
    let harness = Harness::new(
        vec![
            Answer::xml(page(&object("tables/a"), Some("opaque&amp;%+"))),
            Answer::xml(page(&object("tables/b"), None)),
        ],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Batch(_)
    ));
    let cursor = operation
        .finish(FinishReason::Partial {
            reason: BrowserLimitReason::Entries,
            restart_required: false,
        })
        .await
        .continuation
        .unwrap();
    let mut second = harness
        .begin(
            request(2, harness.driver.lease_acquisition()),
            NamespaceWork::Enumerate(EnumerationStart::Continuation(cursor)),
        )
        .await
        .unwrap();
    assert!(matches!(second.next(demand()).await, DriverStep::Batch(_)));
    assert!(
        harness.http.requests.lock().unwrap()[1].contains("continuation-token=opaque%26%25%2B")
    );
    assert_eq!(harness.gates.acquired.load(Ordering::Acquire), 2);
    assert!(matches!(second.next(demand()).await, DriverStep::End(_)));
    second.finish(FinishReason::End).await;

    let harness = Harness::new(
        vec![Answer::xml(page(&object("tables/a"), Some("opaque")))],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Batch(_)
    ));
    let cursor = operation
        .finish(FinishReason::Partial {
            reason: BrowserLimitReason::Entries,
            restart_required: false,
        })
        .await
        .continuation
        .unwrap();
    let mut changed = request(2, harness.driver.lease_acquisition());
    changed.query.name_filter = Some("other".into());
    assert_eq!(
        harness
            .begin(
                changed,
                NamespaceWork::Enumerate(EnumerationStart::Continuation(cursor))
            )
            .await
            .err()
            .unwrap()
            .code,
        BrowserErrorCode::ContinuationInvalid
    );
    assert_eq!(harness.http.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn backpressure_failure_preserves_cumulative_omissions() {
    let harness = Harness::new(
        vec![Answer::xml(page(
            &(object("tables/%GG") + &object("tables/a")),
            Some("next"),
        ))],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    let demand = BatchDemand {
        backpressure_budget: Duration::from_millis(1),
        ..demand()
    };
    let DriverStep::Batch(batch) = operation.next(demand).await else {
        panic!("batch")
    };
    assert_eq!(batch.omissions.unrepresentable, 1);
    harness.now.store(3, Ordering::Release);
    let DriverStep::Failed(failure) = operation.next(demand).await else {
        panic!("backpressure")
    };
    assert_eq!(
        failure.limiting_axis,
        Some(BrowserLimitReason::Backpressure)
    );
    assert_eq!(failure.omissions.unrepresentable, 1);
    let settlement = operation
        .finish(FinishReason::Failed(failure))
        .await
        .settlement;
    assert_eq!(settlement.facts.omissions.unrepresentable, 1);
}

#[tokio::test]
async fn a_compatible_prefix_entry_constructs_a_child_locator() {
    let harness = Harness::new(
        vec![Answer::xml(page(
            "<CommonPrefixes><Prefix>tables/sub/</Prefix></CommonPrefixes>",
            None,
        ))],
        EndpointKind::S3Compatible,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    let DriverStep::Batch(batch) = operation.next(demand()).await else {
        panic!("batch")
    };
    assert_eq!(
        batch.entries[0].key.comparator,
        BrowserComparator::NoGlobalOrder
    );
    let child = harness
        .driver
        .child_locator(&directory(), &batch.entries[0])
        .unwrap();
    assert_eq!(child.into_bytes(), b"sub/");
    operation.finish(FinishReason::End).await;
}

#[tokio::test]
async fn directory_buckets_are_not_qualified_and_compatible_order_is_unknown() {
    let harness = Harness::new(
        Vec::new(),
        EndpointKind::S3DirectoryBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let traits = harness.driver.source_traits(&directory()).unwrap();
    assert_eq!(
        traits.enumeration.qualification.application,
        BrowserQualificationState::NotQualified
    );
    assert_eq!(
        traits.enumeration.qualification.client,
        BrowserQualificationState::Unsupported
    );
    assert_eq!(
        traits.enumeration.qualification.configuration,
        BrowserQualificationState::NotQualified
    );
    assert_eq!(
        traits.comparator.value,
        Some(BrowserComparator::NoGlobalOrder)
    );
    assert_eq!(
        harness
            .begin(
                request(1, harness.driver.lease_acquisition()),
                NamespaceWork::Enumerate(EnumerationStart::Beginning)
            )
            .await
            .err()
            .unwrap()
            .code,
        BrowserErrorCode::UnsupportedPath
    );
    assert_eq!(harness.gates.acquired.load(Ordering::Acquire), 0);
    assert!(harness.http.requests.lock().unwrap().is_empty());
    let client = S3DiscoveryClient::for_test(
        "https://example.invalid".parse().unwrap(),
        Some("demo--zone--x-s3"),
        "",
    );
    assert_eq!(
        client.bucket_kind(),
        crate::remote_discovery::S3BucketKind::AwsDirectory
    );

    let harness = Harness::new(
        vec![Answer::xml(page(
            &(object("tables/z")
                + &object("tables/a")
                + "<CommonPrefixes><Prefix>tables/m/</Prefix></CommonPrefixes>"),
            None,
        ))],
        EndpointKind::S3Compatible,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let traits = harness.driver.source_traits(&directory()).unwrap();
    assert_eq!(
        traits.enumeration.qualification.client,
        BrowserQualificationState::Supported
    );
    assert_eq!(
        traits.enumeration.qualification.configuration,
        BrowserQualificationState::Supported
    );
    assert!(traits.comparator.value.is_none());
    assert_eq!(traits.consistency.value, Some(PageConsistency::Unknown));
    let mut operation = harness.operation().await;
    let DriverStep::Batch(batch) = operation.next(demand()).await else {
        panic!("batch")
    };
    assert_eq!(
        batch
            .entries
            .iter()
            .map(|entry| entry.key.name.bytes())
            .collect::<Vec<_>>(),
        [b"a".as_slice(), b"m/", b"z"]
    );
    assert!(
        batch
            .entries
            .iter()
            .all(|entry| entry.key.comparator == BrowserComparator::NoGlobalOrder)
    );
    assert_eq!(batch.basis, CompletenessBasis::ServerReported);
    let DriverStep::End(end) = operation.next(demand()).await else {
        panic!("end")
    };
    assert_eq!(
        end.completed_basis(),
        Some(CompletenessBasis::ServerReported)
    );
}

#[tokio::test]
async fn compatible_page_interleaves_prefixes_and_objects_by_raw_key() {
    let harness = Harness::new(
        vec![Answer::xml(page(
            &(object("tables/z")
                + &object("tables/a-")
                + &object("tables/mid")
                + &object("tables/a")
                + "<CommonPrefixes><Prefix>tables/z/</Prefix></CommonPrefixes>"
                + "<CommonPrefixes><Prefix>tables/a/</Prefix></CommonPrefixes>"
                + "<CommonPrefixes><Prefix>tables/m/</Prefix></CommonPrefixes>"),
            None,
        ))],
        EndpointKind::S3Compatible,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    let DriverStep::Batch(batch) = operation.next(demand()).await else {
        panic!("batch")
    };
    assert_eq!(
        batch
            .entries
            .iter()
            .map(|entry| (entry.key.name.bytes(), entry.key.facet))
            .collect::<Vec<_>>(),
        [
            (b"a".as_slice(), BrowserFacet::Object),
            (b"a-", BrowserFacet::Object),
            (b"a/", BrowserFacet::Prefix),
            (b"m/", BrowserFacet::Prefix),
            (b"mid", BrowserFacet::Object),
            (b"z", BrowserFacet::Object),
            (b"z/", BrowserFacet::Prefix),
        ]
    );
    operation.finish(FinishReason::End).await;
}

#[tokio::test]
async fn compatible_page_sorts_url_encoded_names_by_decoded_unsigned_bytes() {
    let harness = Harness::new(
        vec![Answer::xml(page(
            &(object("tables/%FF")
                + &object("tables/a%2bb")
                + &object("tables/a%25")
                + &object("tables/a+b")
                + &object("tables/%01")
                + "<CommonPrefixes><Prefix>tables/%FE/</Prefix></CommonPrefixes>"
                + "<CommonPrefixes><Prefix>tables/%00/</Prefix></CommonPrefixes>"
                + "<CommonPrefixes><Prefix>tables/a%20b/</Prefix></CommonPrefixes>"
                + "<CommonPrefixes><Prefix>tables/a%252F/</Prefix></CommonPrefixes>"
                + "<CommonPrefixes><Prefix>tables/%C3%A9/</Prefix></CommonPrefixes>"),
            None,
        ))],
        EndpointKind::S3Compatible,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    let DriverStep::Batch(batch) = operation.next(demand()).await else {
        panic!("batch")
    };
    assert_eq!(
        batch
            .entries
            .iter()
            .map(|entry| entry.key.name.bytes())
            .collect::<Vec<_>>(),
        [
            b"\0/".as_slice(),
            b"\x01",
            b"a b",
            b"a b/",
            b"a%",
            b"a%2F/",
            b"a+b",
            b"\xc3\xa9/",
            b"\xfe/",
            b"\xff",
        ]
    );
    assert_eq!(batch.omissions, OmissionCounts::default());
    operation.finish(FinishReason::End).await;
}

#[tokio::test]
async fn compatible_pages_keep_no_global_order_across_page_boundaries() {
    let harness = Harness::new(
        vec![
            Answer::xml(page(
                &(object("tables/z")
                    + &object("tables/t")
                    + "<CommonPrefixes><Prefix>tables/m/</Prefix></CommonPrefixes>"),
                Some("next"),
            )),
            Answer::xml(page(
                &(object("tables/b")
                    + &object("tables/a-")
                    + "<CommonPrefixes><Prefix>tables/a/</Prefix></CommonPrefixes>"),
                None,
            )),
        ],
        EndpointKind::S3Compatible,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let traits = harness.driver.source_traits(&directory()).unwrap();
    assert!(traits.comparator.value.is_none());
    assert_eq!(traits.positioning.value, Some(Positioning::ForwardOnly));
    assert_eq!(traits.consistency.value, Some(PageConsistency::Unknown));

    let mut operation = harness.operation().await;
    for expected in [
        [b"m/".as_slice(), b"t", b"z"],
        [b"a-".as_slice(), b"a/", b"b"],
    ] {
        let DriverStep::Batch(batch) = operation.next(demand()).await else {
            panic!("batch")
        };
        assert_eq!(
            batch
                .entries
                .iter()
                .map(|entry| entry.key.name.bytes())
                .collect::<Vec<_>>(),
            expected
        );
        assert!(
            batch
                .entries
                .iter()
                .all(|entry| entry.key.comparator == BrowserComparator::NoGlobalOrder)
        );
        assert!(matches!(batch.scope, NativeScope::Directory));
        assert_eq!(batch.basis, CompletenessBasis::ServerReported);
    }
    assert!(harness.http.requests.lock().unwrap()[1].contains("continuation-token=next"));
    let DriverStep::End(end) = operation.next(demand()).await else {
        panic!("end")
    };
    assert_eq!(end.consistency, PageConsistency::Unknown);
    assert_eq!(
        end.completed_basis(),
        Some(CompletenessBasis::ServerReported)
    );
    operation.finish(FinishReason::End).await;
}

#[tokio::test]
async fn revoked_late_page_is_refused_but_expiry_does_not_recall_dispatch() {
    for revoke in [true, false] {
        let harness = Harness::new(
            vec![Answer::xml(page(&object("tables/a"), Some("next")))],
            EndpointKind::S3GeneralBucket,
            BrowserLeaseAcquisition::FreshPerOperation,
        );
        let gates = Arc::clone(&harness.gates);
        harness.http.answers.lock().unwrap()[0].hook = Some(Box::new(move || {
            if revoke {
                gates.revoked.store(true, Ordering::Release);
            } else {
                gates.expired.store(true, Ordering::Release);
            }
        }));
        let mut operation = harness.operation().await;
        let step = operation.next(demand()).await;
        if revoke {
            assert!(matches!(
                step,
                DriverStep::Failed(BrowserFailure {
                    code: BrowserErrorCode::Revoked,
                    ..
                })
            ));
            assert!(operation.accounting.cost.late_bytes > 0);
        } else {
            assert!(matches!(step, DriverStep::Batch(_)));
            assert!(matches!(
                operation.next(demand()).await,
                DriverStep::Failed(BrowserFailure {
                    code: BrowserErrorCode::Expired,
                    ..
                })
            ));
        }
        assert_eq!(harness.http.requests.lock().unwrap().len(), 1);
        assert_eq!(harness.authority.outcomes.lock().unwrap().len(), 1);
        let settlement = operation
            .finish(FinishReason::Stopped(StopReason::Revoked))
            .await;
        assert!(settlement.continuation.is_none());
    }
}

#[tokio::test]
async fn every_retry_is_gated_and_stop_drains_the_already_dispatched_reply() {
    let harness = Harness::new(
        vec![
            Answer {
                status: 503,
                ..Answer::xml(String::new())
            },
            Answer::xml(page("", None)),
        ],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    let stop = operation.stop_handle();
    harness.http.answers.lock().unwrap()[0].hook = Some(Box::new(move || {
        stop.request_stop(StopReason::OwnerReleased)
    }));
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::Cancelled,
            ..
        })
    ));
    assert_eq!(harness.http.requests.lock().unwrap().len(), 1);
    assert_eq!(harness.authority.outcomes.lock().unwrap().len(), 1);

    let harness = Harness::new(
        vec![Answer::xml(page("", None))],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let pause = Arc::new(tokio::sync::Notify::new());
    let dispatched = Arc::new(tokio::sync::Notify::new());
    let signal = Arc::clone(&dispatched);
    harness.http.answers.lock().unwrap()[0].hook = Some(Box::new(move || signal.notify_one()));
    harness.http.answers.lock().unwrap()[0].pause = Some(Arc::clone(&pause));
    let mut operation = harness.operation().await;
    let stop = operation.stop_handle();
    let task = tokio::spawn(async move {
        let step = operation.next(demand()).await;
        (operation, step)
    });
    dispatched.notified().await;
    stop.request_stop(StopReason::Cancelled);
    assert!(!task.is_finished());
    pause.notify_one();
    let (operation, step) = task.await.unwrap();
    assert!(matches!(
        step,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::Cancelled,
            ..
        })
    ));
    assert!(operation.accounting.cost.late_bytes > 0);
    assert_eq!(
        operation
            .finish(FinishReason::Stopped(StopReason::Cancelled))
            .await
            .settlement
            .facts
            .resources,
        ResourceSettlement::Released
    );
}

#[tokio::test]
async fn both_lease_policies_freeze_one_generation_and_report_mount_reuse() {
    for acquisition in [
        BrowserLeaseAcquisition::MountedRootGeneration,
        BrowserLeaseAcquisition::FreshPerOperation,
    ] {
        let harness = Harness::new(
            vec![Answer::xml(page("", None))],
            EndpointKind::S3GeneralBucket,
            acquisition,
        );
        assert_eq!(harness.driver.lease_acquisition(), acquisition);
        let mut first = harness.operation().await;
        harness.gates.locked.store(true, Ordering::Release);
        assert!(matches!(first.next(demand()).await, DriverStep::Batch(_)));
        let second = harness
            .begin(
                request(2, acquisition),
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
            )
            .await;
        if acquisition == BrowserLeaseAcquisition::FreshPerOperation {
            assert_eq!(
                second.err().unwrap().code,
                BrowserErrorCode::CredentialUnavailable
            );
            assert_eq!(harness.gates.acquired.load(Ordering::Acquire), 1);
        } else {
            assert!(second.is_ok());
            assert_eq!(harness.gates.acquired.load(Ordering::Acquire), 0);
        }
    }
}

#[tokio::test]
async fn limits_and_operation_deadline_do_not_dispatch_or_renew() {
    let harness = Harness::new(
        vec![Answer::xml(page("", None))],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    harness.now.store(11_000, Ordering::Release);
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::OperationExpired,
            ..
        })
    ));
    assert!(harness.http.requests.lock().unwrap().is_empty());
    let harness = Harness::new(
        vec![Answer::xml(page("", None))],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    assert!(matches!(
        operation
            .next(BatchDemand {
                retained_bytes: 1,
                ..demand()
            })
            .await,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::Limit,
            ..
        })
    ));
    assert!(harness.http.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn d8_fake_http_measures_native_batches_separately_from_ui_windows() {
    let items = (0..500)
        .map(|i| object(&format!("tables/item-{i:04}")))
        .collect::<String>();
    let harness = Harness::new(
        vec![
            Answer {
                status: 503,
                ..Answer::xml(String::new())
            },
            Answer::xml(page(&items, None)),
        ],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    let DriverStep::Batch(batch) = operation.next(demand()).await else {
        panic!("500-entry native batch")
    };
    let windows = batch.entries.chunks(50).count();
    let measured = operation.accounting;
    assert_eq!(windows, 10);
    assert_eq!(measured.native_batches, 1);
    assert_eq!(measured.cost.logical_requests, 1);
    assert_eq!(measured.cost.physical_attempts, 2);
    assert_eq!(measured.cost.retries, 1);
    assert_eq!(harness.http.requests.lock().unwrap().len(), 2);
    println!(
        "D8 fake HTTP: 500 entries, 50-row UI windows={windows}, logical={}, attempts={}, retries={}, bytes={}, parser retained-capacity peak={} (not allocator/RSS peak)",
        measured.cost.logical_requests,
        measured.cost.physical_attempts,
        measured.cost.retries,
        measured.cost.source_bytes,
        measured.parser_peak_capacity
    );
}

#[tokio::test]
async fn actual_access_leases_keep_original_revision_across_edit_and_revoke() {
    use crate::application_settings::{Addressing, ConnectionEndpoint, TransportSecurity};
    use crate::connection_registry::{ConnectionChangeIntent, CredentialChangeIntent};
    for acquisition in [
        BrowserLeaseAcquisition::MountedRootGeneration,
        BrowserLeaseAcquisition::FreshPerOperation,
    ] {
        let fixture = native::AccessFixture::new(None, "warehouse").await;
        let source = fixture.source(acquisition);
        let registry = &fixture.registry;
        let locked = &fixture.locked;
        let reads = &fixture.reads;
        assert_eq!(source.acquisition(), acquisition);
        let first = source.acquire().await.unwrap();
        let second = source.acquire().await.unwrap();
        assert_eq!(
            first.generation == second.generation,
            acquisition == BrowserLeaseAcquisition::MountedRootGeneration
        );
        let expected_reads = if acquisition == BrowserLeaseAcquisition::FreshPerOperation {
            3
        } else {
            1
        };
        assert_eq!(reads.load(Ordering::Acquire), expected_reads);
        locked.store(true, Ordering::Release);
        first.client.authorize_browser_attempt().unwrap();
        assert_eq!(
            source.acquire().await.is_ok(),
            acquisition == BrowserLeaseAcquisition::MountedRootGeneration
        );
        locked.store(false, Ordering::Release);
        registry
            .lock()
            .unwrap()
            .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
                expected_document_revision: 2,
                connection_id: "connection".into(),
                expected_connection_revision: "revision-test".into(),
                endpoint: ConnectionEndpoint::AwsRegional {
                    region: "us-west-2".into(),
                },
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpsSystemTrust,
                credential: CredentialChangeIntent::KeepCurrent,
            })
            .unwrap();
        let after_edit = source.acquire().await.unwrap();
        assert_eq!(after_edit.client.connection_revision(), "revision-test");
        assert!(after_edit.client.admit_completion());
        let latest = registry.lock().unwrap().snapshot().connections[0]
            .connection_revision
            .clone();
        registry
            .lock()
            .unwrap()
            .revoke_previous("connection", &latest)
            .unwrap();
        assert!(!after_edit.client.admit_completion());
        assert_eq!(
            source.acquire().await.err().unwrap().code,
            BrowserErrorCode::Revoked
        );
    }
}

#[tokio::test]
async fn request_errors_oversized_bodies_and_continuation_failure_keep_honest_costs() {
    for answer in [
        Answer {
            length: Some(2 * 1024 * 1024),
            ..Answer::xml(page("", None))
        },
        Answer::xml(" ".repeat(1024 * 1024 + 1)),
    ] {
        let harness = Harness::new(
            vec![answer],
            EndpointKind::S3GeneralBucket,
            BrowserLeaseAcquisition::FreshPerOperation,
        );
        let mut operation = harness.operation().await;
        assert!(matches!(
            operation.next(demand()).await,
            DriverStep::Failed(BrowserFailure {
                code: BrowserErrorCode::Limit,
                ..
            })
        ));
        assert_eq!(operation.accounting.cost.physical_attempts, 1);
        assert_eq!(harness.authority.outcomes.lock().unwrap().len(), 1);
    }
    let harness = Harness::new(
        vec![
            Answer::xml(page(&object("tables/a"), Some("repeated"))),
            Answer::xml(page(&object("tables/b"), Some("repeated"))),
        ],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Batch(_)
    ));
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::ContinuationInvalid,
            ..
        })
    ));
    assert_eq!(harness.authority.outcomes.lock().unwrap().len(), 2);
    assert!(
        operation
            .finish(FinishReason::Partial {
                reason: BrowserLimitReason::ContinuationLost,
                restart_required: true
            })
            .await
            .continuation
            .is_none()
    );
}

#[tokio::test]
async fn window_upper_boundary_and_omissions_do_not_claim_the_rest_of_a_directory() {
    let harness = Harness::new(
        vec![Answer::xml(page(
            &(object("tables/b") + &object("tables/%GG") + &object("tables/d")),
            Some("unused"),
        ))],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut req = request(1, harness.driver.lease_acquisition());
    let after = key(b"a", BrowserFacet::Object);
    req.scope = NativeScope::KeyRange {
        after: Some(after.clone()),
        through: Some(key(b"c", BrowserFacet::Object)),
    };
    let mut operation = harness
        .begin(
            req,
            NamespaceWork::Enumerate(EnumerationStart::StartAfter(after)),
        )
        .await
        .unwrap();
    let DriverStep::Batch(batch) = operation.next(demand()).await else {
        panic!("batch")
    };
    assert_eq!(batch.entries.len(), 1);
    assert_eq!(batch.entries[0].key.name.bytes(), b"b");
    assert_eq!(batch.omissions.unrepresentable, 1);
    assert_eq!(batch.basis, CompletenessBasis::KnownTruncated);
    let DriverStep::End(end) = operation.next(demand()).await else {
        panic!("bounded range end")
    };
    assert_eq!(end.signal, CompletionSignal::BoundedResponseEnd);
    assert_eq!(
        end.completed_basis(),
        Some(CompletenessBasis::KnownTruncated)
    );
    assert_eq!(harness.http.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn d8_one_ui_window_can_require_multiple_actual_requests() {
    let first = (0..25)
        .map(|i| object(&format!("tables/item-{i:04}")))
        .collect::<String>();
    let second = (25..50)
        .map(|i| object(&format!("tables/item-{i:04}")))
        .collect::<String>();
    let harness = Harness::new(
        vec![
            Answer::xml(page(&first, Some("next"))),
            Answer::xml(page(&second, None)),
        ],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    let demand = BatchDemand {
        entries: 25,
        ..demand()
    };
    let mut ui_rows = 0;
    for _ in 0..2 {
        let DriverStep::Batch(batch) = operation.next(demand).await else {
            panic!("batch")
        };
        ui_rows += batch.entries.len();
    }
    assert_eq!(ui_rows, 50);
    let measured = operation.accounting;
    assert_eq!(measured.cost.physical_attempts, 2);
    assert_eq!(measured.native_batches, 2);
    println!(
        "D8 fake HTTP: one 50-row UI window, native batches={}, logical={}, attempts={}, parser retained-capacity peak={} (not allocator/RSS peak)",
        measured.native_batches,
        measured.cost.logical_requests,
        measured.cost.physical_attempts,
        measured.parser_peak_capacity
    );
}

#[test]
fn xml_declaration_grammar_and_position_are_validated() {
    let body = page("", None);
    for declaration in [
        "<?xml version='1.0' standalone='maybe'?>",
        "<?xml version='1.0'encoding='UTF-8'?>",
        "<?xml version='1.0' unknown='x'?>",
        "<?xml version='1.0' encoding='utf-8' encoding='utf-8'?>",
        "<?xml encoding='utf-8' version='1.0'?>",
        "<?xml version='1.0' standalone='yes' encoding='utf-8'?>",
        " <?xml version='1.0'?>",
        "<!--before--><?xml version='1.0'?>",
    ] {
        assert_eq!(
            parse(
                format!("{declaration}{body}").as_bytes(),
                1,
                policy().xml(10, 65536, 65536)
            )
            .err()
            .unwrap()
            .code,
            BrowserErrorCode::Protocol
        );
    }
    for declaration in [
        "<?xml version='1.0'?>",
        "<?xml version='1.0' encoding='UTF-8' standalone='yes'?>",
        "\u{feff}<?xml version='1.0' standalone='no'?>",
    ] {
        assert!(
            parse(
                format!("{declaration}{body}").as_bytes(),
                1,
                policy().xml(10, 65536, 65536)
            )
            .is_ok()
        );
    }
    let body = page(
        "<CommonPrefixes><Prefix>tables//</Prefix></CommonPrefixes>",
        Some("\u{feff}token"),
    );
    let parsed = parse(body.as_bytes(), 1, policy().xml(10, 65536, 65536)).unwrap();
    assert_eq!(parsed.entries[0].key.name.bytes(), b"/");
    assert_eq!(parsed.token.as_deref(), Some("\u{feff}token"));
    let leap = page(&object("tables/a"), None)
        .replace("2026-10-29T11:12:13.123Z", "2016-12-31T23:59:60.123Z");
    assert_eq!(
        parse(leap.as_bytes(), 1, policy().xml(10, 65536, 65536))
            .err()
            .unwrap()
            .code,
        BrowserErrorCode::Protocol
    );
}

#[tokio::test]
async fn failed_attempt_entries_are_paid_and_reduce_the_next_attempt_limit() {
    let partial =
        page(&(object("tables/a") + &object("tables/b")), None).replace("</ListBucketResult>", "");
    let harness = Harness::new(
        vec![
            Answer {
                fail_after: Some(partial.len()),
                ..Answer::xml(partial)
            },
            Answer::xml(page(&object("tables/a"), None)),
        ],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut req = request(1, harness.driver.lease_acquisition());
    req.limits.entries = 3;
    let mut operation = harness
        .begin(req, NamespaceWork::Enumerate(EnumerationStart::Beginning))
        .await
        .unwrap();
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Batch(_)
    ));
    assert_eq!(operation.accounting.cost.entries, 3);
    let requests = harness.http.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].contains("max-keys=3"));
    assert!(requests[1].contains("max-keys=1"));
    assert_eq!(
        harness.authority.outcomes.lock().unwrap()[0].cost.entries,
        2
    );
}

#[tokio::test]
async fn sparse_pages_reserve_every_transferred_vec_capacity_before_acquisition() {
    let answers = (0..9)
        .map(|i| Answer::xml(page("", Some(&format!("token-{i}")))))
        .chain([Answer::xml(page("", None))])
        .collect();
    let harness = Harness::new(
        answers,
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut too_many = request(1, harness.driver.lease_acquisition());
    too_many.limits.entries = 1;
    too_many.limits.batches = 1000;
    too_many.limits.retained_bytes = 1024; // Even one paid parser/page cannot fit.
    assert_eq!(
        harness
            .begin(
                too_many,
                NamespaceWork::Enumerate(EnumerationStart::Beginning)
            )
            .await
            .err()
            .unwrap()
            .code,
        BrowserErrorCode::Limit
    );
    assert_eq!(harness.gates.acquired.load(Ordering::Acquire), 0);
    let mut req = request(2, harness.driver.lease_acquisition());
    req.limits.entries = 1;
    let mut operation = harness
        .begin(req, NamespaceWork::Enumerate(EnumerationStart::Beginning))
        .await
        .unwrap();
    let mut batches = Vec::new();
    for _ in 0..10 {
        let DriverStep::Batch(batch) = operation.next(demand()).await else {
            panic!("empty page")
        };
        assert!(batch.entries.is_empty());
        assert_eq!(batch.basis, CompletenessBasis::Unknown);
        batches.push(batch);
    }
    assert!(matches!(operation.next(demand()).await, DriverStep::End(_)));
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Stopped
    ));
    let settlement = operation.finish(FinishReason::End).await;
    let retained = settlement.settlement.remaining.unwrap();
    assert!(
        retained.live_resources().bytes
            >= batches
                .iter()
                .map(|batch| batch.entries.capacity() * size_of::<NativeEntry>())
                .sum::<usize>() as u64
    );
    drop(batches);
    assert_eq!(retained.live_resources(), LiveResources::default());
}

#[tokio::test]
async fn settlement_keeps_both_authority_and_driver_owners_until_actual_release() {
    struct Sentinel(Arc<AtomicBool>);
    impl Drop for Sentinel {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    impl RetainedOwnership for Sentinel {
        fn live_resources(&self) -> LiveResources {
            LiveResources {
                tasks: 1,
                ..LiveResources::default()
            }
        }
    }
    let harness = Harness::new(
        vec![Answer::xml(page(&object("tables/a"), None))],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let dropped = Arc::new(AtomicBool::new(false));
    *harness.authority.retained_on_settlement.lock().unwrap() =
        Some(Box::new(Sentinel(Arc::clone(&dropped))));
    let mut operation = harness.operation().await;
    let DriverStep::Batch(batch) = operation.next(demand()).await else {
        panic!("batch")
    };
    let raw = operation.finish(FinishReason::End).await.settlement;
    let remaining = harness
        .authority
        .settle_operation(raw.operation, raw.facts, raw.remaining)
        .remaining
        .unwrap();
    assert!(!dropped.load(Ordering::Acquire));
    drop(batch);
    assert_eq!(remaining.live_resources().bytes, 0);
    assert_eq!(remaining.live_resources().tasks, 1);
    assert!(!dropped.load(Ordering::Acquire));
    drop(remaining);
    assert!(dropped.load(Ordering::Acquire));
}

#[tokio::test]
async fn all_retained_range_and_qualified_scope_copies_fit_original_reservation() {
    fn scope_bytes(scope: &NativeScope) -> usize {
        match scope {
            NativeScope::KeyRange { after, through } => after
                .iter()
                .chain(through)
                .map(|key| key.name.bytes().len())
                .sum(),
            _ => 0,
        }
    }
    let answers = (0..200)
        .map(|index| {
            let name = format!("tables/{index:04}{}", "a".repeat(1000));
            Answer::xml(page(
                &object(&name),
                (index < 199).then_some(format!("token-{index}")).as_deref(),
            ))
        })
        .collect();
    let mut harness = Harness::new(
        answers,
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    harness.driver.policy.native_page_entries = 1;
    harness.driver.policy.locator.metadata_bytes = 64;
    let mut req = request(1, harness.driver.lease_acquisition());
    req.limits.entries = 200;
    req.limits.batches = 200;
    req.limits.logical_requests = 200;
    req.limits.physical_attempts = 200;
    req.limits.retained_bytes = 2 * 1024 * 1024;
    let mut operation = harness
        .begin(req, NamespaceWork::Enumerate(EnumerationStart::Beginning))
        .await
        .unwrap();
    let mut batches = Vec::new();
    for _ in 0..200 {
        let DriverStep::Batch(batch) = operation.next(demand()).await else {
            panic!("long-name page")
        };
        batches.push(batch);
    }
    let live = batches[0].ownership.live_resources().bytes;
    let payload = batches
        .iter()
        .map(|batch| {
            batch.entries.capacity() * size_of::<NativeEntry>()
                + scope_bytes(&batch.scope)
                + batch
                    .entries
                    .iter()
                    .map(|entry| {
                        entry.key.name.bytes().len()
                            + entry.etag.as_ref().map_or(0, String::capacity)
                    })
                    .sum::<usize>()
                + match &batch.basis {
                    CompletenessBasis::Qualified { profile, scope } => {
                        profile.capacity() + scope_bytes(scope)
                    }
                    _ => 0,
                }
                + size_of::<NativeBatch>()
                + size_of::<Paid>()
        })
        .sum::<usize>();
    assert!(
        payload as u64 <= live,
        "retained payload {payload} exceeds reservation {live}"
    );
    assert!(matches!(operation.next(demand()).await, DriverStep::End(_)));
    let remaining = operation
        .finish(FinishReason::End)
        .await
        .settlement
        .remaining
        .unwrap();
    drop(batches);
    assert_eq!(remaining.live_resources(), LiveResources::default());
}

#[tokio::test]
async fn decoded_spaces_drive_child_prefix_and_start_after_without_plus_collisions() {
    for endpoint in [EndpointKind::S3GeneralBucket, EndpointKind::S3Compatible] {
        let harness = Harness::new(
            vec![
                Answer::xml(page(
                    &(object("tables/a+b")
                        + &object("tables/a%2Bb")
                        + "<CommonPrefixes><Prefix>tables/my+folder/</Prefix></CommonPrefixes>"),
                    None,
                )),
                Answer::xml(page(&object("tables/my+folder/child"), None)),
                Answer::xml(page(&object("tables/a%2Bb"), None)),
            ],
            endpoint,
            BrowserLeaseAcquisition::FreshPerOperation,
        );
        let mut root = harness.operation().await;
        let DriverStep::Batch(batch) = root.next(demand()).await else {
            panic!("distinct raw keys")
        };
        assert_eq!(batch.entries[0].key.name.bytes(), b"a b");
        assert_eq!(batch.entries[1].key.name.bytes(), b"a+b");
        let mut child_request = request(2, harness.driver.lease_acquisition());
        child_request.directory.locator = batch.entries[2].key.name.bytes().to_vec();
        child_request.directory.directory_epoch = DirectoryBindingEpoch::after(1).unwrap();
        let mut child = harness
            .begin(
                child_request,
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
            )
            .await
            .unwrap();
        let DriverStep::Batch(children) = child.next(demand()).await else {
            panic!("nonempty space-named directory")
        };
        assert_eq!(children.entries.len(), 1);
        assert_eq!(children.entries[0].key.name.bytes(), b"child");
        assert!(
            harness.http.requests.lock().unwrap()[1].contains("prefix=tables%2Fmy%20folder%2F")
        );
        if endpoint == EndpointKind::S3GeneralBucket {
            let after = batch.entries[0].key.clone();
            let mut window = request(3, harness.driver.lease_acquisition());
            window.scope = NativeScope::KeyRange {
                after: Some(after.clone()),
                through: None,
            };
            let mut operation = harness
                .begin(
                    window,
                    NamespaceWork::Enumerate(EnumerationStart::StartAfter(after)),
                )
                .await
                .unwrap();
            let DriverStep::Batch(next) = operation.next(demand()).await else {
                panic!("ordered window after a space")
            };
            assert_eq!(next.entries[0].key.name.bytes(), b"a+b");
            assert!(
                harness.http.requests.lock().unwrap()[2].contains("start-after=tables%2Fa%20b")
            );
        }
    }
}

#[tokio::test]
async fn idle_continuation_keeps_only_its_small_reservation_and_transferred_state() {
    let harness = Harness::new(
        vec![Answer::xml(page(&object("tables/a"), Some("next")))],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    let DriverStep::Batch(batch) = operation.next(demand()).await else {
        panic!("batch")
    };
    let large = batch.ownership.live_resources().bytes;
    assert!(large > 1024 * 1024);
    let allocation = operation.paid.watch();
    drop(batch);
    let finished = operation
        .finish(FinishReason::Partial {
            reason: BrowserLimitReason::Entries,
            restart_required: false,
        })
        .await;
    assert_eq!(allocation.live_resources(), LiveResources::default());
    assert_eq!(
        finished.settlement.facts.resources,
        ResourceSettlement::TransferredToObservation
    );
    assert!(finished.settlement.facts.live.bytes < 4096);
    let cursor = finished.continuation.unwrap();
    assert_eq!(cursor.token, "next");
    let remaining = finished.settlement.remaining.unwrap();
    assert_eq!(
        remaining.live_resources().bytes,
        cursor._paid.live_resources().bytes
    );
    drop(cursor);
    assert_eq!(remaining.live_resources(), LiveResources::default());
}

#[tokio::test]
async fn checkpoint_capacity_failure_preserves_the_previous_native_position() {
    let mut harness = Harness::new(
        vec![
            Answer::xml(page(&object("tables/a"), Some("one"))),
            Answer::xml(page(&object("tables/b"), Some("two"))),
        ],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let reserve_calls = Arc::new(AtomicU64::new(0));
    let calls = Arc::clone(&reserve_calls);
    harness.driver.reserve = Arc::new(move |bytes| {
        if calls.fetch_add(1, Ordering::AcqRel) == 2 {
            return Err(limited(BrowserLimitReason::ResourceCapacity));
        }
        Ok(Box::new(Reserved(bytes)))
    });
    let mut operation = harness.operation().await;
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Batch(_)
    ));
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::Limit,
            ..
        })
    ));
    let cursor = operation
        .finish(FinishReason::Partial {
            reason: BrowserLimitReason::ResourceCapacity,
            restart_required: false,
        })
        .await
        .continuation
        .unwrap();
    assert_eq!(cursor.token, "one");
    assert_eq!(cursor.last_key.unwrap().name.bytes(), b"a");
}

#[tokio::test]
async fn failed_retry_omissions_are_separate_from_published_omissions() {
    let partial = page(&object("tables/%GG"), None).replace("</ListBucketResult>", "");
    let harness = Harness::new(
        vec![
            Answer {
                fail_after: Some(partial.len()),
                ..Answer::xml(partial)
            },
            Answer::xml(page(&object("tables/%GG"), None)),
        ],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    let DriverStep::Batch(batch) = operation.next(demand()).await else {
        panic!("retry publishes one omission")
    };
    assert_eq!(batch.omissions.unrepresentable, 1);
    assert_eq!(operation.accounting.omissions.unrepresentable, 1);
    assert_eq!(
        operation
            .accounting
            .failed_attempt_omissions
            .unrepresentable,
        1
    );
    assert_eq!(operation.accounting.cost.entries, 2);
    let DriverStep::End(end) = operation.next(demand()).await else {
        panic!("end")
    };
    assert_eq!(end.omissions.unrepresentable, 1);
}

#[tokio::test]
async fn failed_attempt_keeps_omissions_detected_only_at_xml_eof() {
    let harness = Harness::new(
        vec![Answer::xml(
            "<ListBucketResult><EncodingType>url</EncodingType><Contents><Key>tables/\u{1}".into(),
        )],
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::Protocol,
            ..
        })
    ));
    assert_eq!(operation.accounting.native_batches, 0);
    assert_eq!(operation.accounting.omissions.unrepresentable, 0);
    assert_eq!(
        operation
            .accounting
            .failed_attempt_omissions
            .unrepresentable,
        1
    );
}

#[tokio::test]
async fn invalid_preparation_intent_is_not_reported_as_credential_revocation() {
    let harness = Harness::new(
        Vec::new(),
        EndpointKind::S3GeneralBucket,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    for case in 0..6 {
        let mut req = request(case + 1, harness.driver.lease_acquisition());
        let expected = match case {
            0 => {
                req.owner.window = OwnerId(77);
                BrowserErrorCode::UnsupportedPath
            }
            1 => {
                req.capability_epoch = CapabilityEpoch(0);
                BrowserErrorCode::ContinuationInvalid
            }
            2 => {
                req.policy_epoch = PolicyEpoch(77);
                BrowserErrorCode::ContinuationInvalid
            }
            3 => {
                req.acquisition = BrowserLeaseAcquisition::MountedRootGeneration;
                BrowserErrorCode::UnsupportedPath
            }
            4 => {
                req.query.name_filter = Some("x".repeat(MAX_BROWSER_TEXT_BYTES + 1));
                BrowserErrorCode::Limit
            }
            _ => {
                req.binding.as_mut().unwrap().binding = "other".into();
                BrowserErrorCode::UnsupportedPath
            }
        };
        let error = harness
            .begin(req, NamespaceWork::Enumerate(EnumerationStart::Beginning))
            .await
            .err()
            .unwrap();
        assert_eq!(error.code, expected);
        assert_ne!(error.code.recovery(), BrowserRecovery::AwaitUserActivation);
    }
    assert_eq!(harness.gates.acquired.load(Ordering::Acquire), 0);
}

#[tokio::test]
async fn compatible_response_without_encoding_echo_fails_closed() {
    let response =
        page(&object("tables/a+b"), None).replace("<EncodingType>url</EncodingType>", "");
    let harness = Harness::new(
        vec![Answer::xml(response)],
        EndpointKind::S3Compatible,
        BrowserLeaseAcquisition::FreshPerOperation,
    );
    let mut operation = harness.operation().await;
    assert!(matches!(
        operation.next(demand()).await,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::Protocol,
            ..
        })
    ));
    assert_eq!(operation.accounting.native_batches, 0);
}

#[test]
fn retry_jitter_is_bounded_by_the_original_attempt_policy() {
    for attempt in 1..REQUEST_ATTEMPTS {
        for _ in 0..32 {
            let delay = retry_delay(attempt).unwrap().as_millis();
            assert!((75 * u128::from(attempt)..=150 * u128::from(attempt)).contains(&delay));
        }
    }
}

impl BrowserClock for FakeAuthority {
    fn now(&self) -> Tick {
        Tick(self.now.load(Ordering::Acquire))
    }
}
