//! CR-6 native request transport, independent of any Driver retry behavior.
use super::*;

#[test]
fn cr6_pending_preserves_origin_inside_existing_control_headroom() {
    let policy = Policy::resolve(&super::super::core_tests::fixture_policy()).unwrap();
    for native_retry_origin in [
        PreparationRetryOrigin::None,
        PreparationRetryOrigin::NativeExplicitRetry,
    ] {
        let directory = super::super::core_tests::directory();
        let request = PreparationRequest {
            native_retry_origin,
            id: OperationId(1),
            owner: directory.owner.clone(),
            pass: PassId(1),
            binding: None,
            directory,
            scope: NativeScope::Directory,
            query: BrowserQuery {
                sort: BrowserSort::SourceOrder,
                name_filter: None,
            },
            purpose: OperationPurpose::InitialEnumeration,
            limits: policy.slice,
            cleanup: policy.cleanup,
            capability_epoch: CapabilityEpoch(1),
            policy_epoch: policy.epoch,
            completion_rule: CompletionRule::LocalOperationDeadline,
            acquisition: BrowserLeaseAcquisition::NoCredential,
            scheduling_class: BrowserInterest::ForegroundDirect,
            reservation_deadline: Tick(100),
        };
        let pending = Pending::<()> {
            queued_at: Tick(0),
            request: request.clone(),
            work: NamespaceWork::Enumerate(EnumerationStart::Beginning),
            previous_payment: None,
            foreground: true,
            requalify: true,
        };
        assert_eq!(pending.request, request);
        assert_eq!(pending.request.native_retry_origin, native_retry_origin);
        // This checks the added field's real enclosing layouts against the
        // existing control allowance, not the whole native heap/RSS budget.
        let control_shapes = std::mem::size_of_val(&pending)
            + std::mem::size_of::<PreparationRequest>()
            + std::mem::size_of::<Prepared<()>>();
        assert!(u64::try_from(control_shapes).unwrap() <= policy.lease_bytes().unwrap());
        println!(
            "CR6_LAYOUT request={} pending={} prepared={} lease_floor={}",
            std::mem::size_of::<PreparationRequest>(),
            std::mem::size_of_val(&pending),
            std::mem::size_of::<Prepared<()>>(),
            policy.lease_bytes().unwrap()
        );
    }
}
