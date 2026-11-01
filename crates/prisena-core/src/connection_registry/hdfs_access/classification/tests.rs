use super::*;
#[test]
fn hdfs_failure_classes_are_fixed_and_do_not_include_peer_diagnostics() {
    for (failure, class) in [
        (
            HdfsAccessFailure::NameNode(NnFailure::AccessDenied),
            HdfsFailureClass::Permission,
        ),
        (
            HdfsAccessFailure::NameNode(NnFailure::NotFound),
            HdfsFailureClass::Source,
        ),
        (
            HdfsAccessFailure::NameNode(NnFailure::Protection),
            HdfsFailureClass::Protection,
        ),
        (
            HdfsAccessFailure::Authentication(AuthFailure::Provider(HostFailure::Transport)),
            HdfsFailureClass::Network,
        ),
        (
            HdfsAccessFailure::Credential(ConnectionAvailability::Locked),
            HdfsFailureClass::CredentialUnavailable,
        ),
        (HdfsAccessFailure::Revoked, HdfsFailureClass::Revoked),
        (HdfsAccessFailure::Canceled, HdfsFailureClass::Canceled),
        (HdfsAccessFailure::Funding, HdfsFailureClass::Limit),
    ] {
        assert_eq!(failure.class(), class);
    }
}

// ADR-0245 D-H5/D-H9: identity-matched auth refusals pause conservatively;
// foreign or unidentifiable messages still cannot influence that Binding.
// Both the request identity and the error are fictitious in-process messages.
#[test]
fn refuses_to_retry_identity_matched_auth_failures_with_noncanonical_metadata() {
    use super::super::tests::peer::{error_reply, field, int, seq, tlv};
    fn name(parts: &[&str]) -> Vec<u8> {
        seq(&[
            field(0, int(1)),
            field(
                1,
                seq(&parts
                    .iter()
                    .map(|part| tlv(0x1b, part.as_bytes()))
                    .collect::<Vec<_>>()),
            ),
        ])
    }
    let realm = tlv(0x1b, b"PRISENA.TEST");
    let client = name(&["alice"]);
    let service = name(&["krbtgt", "PRISENA.TEST"]);
    let request = tlv(
        0x6a,
        &seq(&[field(
            4,
            seq(&[
                field(1, client.clone()),
                field(2, realm.clone()),
                field(3, service.clone()),
            ]),
        )]),
    );
    let valid = error_reply("alice", 24, false, None, false);
    assert_eq!(
        matched_error(&request, &valid, "alice@PRISENA.TEST"),
        Some(HdfsKdcFailure::Preauthentication)
    );
    let mut truncated = valid.clone();
    truncated.pop();
    let mut trailing = valid.clone();
    trailing.push(0);
    for bytes in [&truncated, &trailing] {
        assert_eq!(matched_error(&request, bytes, "alice@PRISENA.TEST"), None);
    }
    let build = |code, timestamp, micros, methods: Vec<u8>| {
        tlv(
            0x7e,
            &seq(&[
                field(0, int(5)),
                field(1, int(30)),
                field(4, tlv(0x18, timestamp)),
                field(5, int(micros)),
                field(6, int(code)),
                field(7, realm.clone()),
                field(8, client.clone()),
                field(9, realm.clone()),
                field(10, service.clone()),
                field(12, tlv(4, &methods)),
            ]),
        )
    };
    let empty = seq(&[]);
    let pa = |enctype| {
        seq(&[
            field(1, int(19)),
            field(2, tlv(4, &seq(&[seq(&[field(0, int(enctype))])]))),
        ])
    };
    for bytes in [
        build(24, b"invalid-clock!!", 0, empty.clone()),
        build(24, b"20231114221320Z", 1_000_000, empty.clone()),
        build(24, b"20231114221320Z", 0, seq(&[pa(20), pa(20)])),
        build(
            24,
            b"20231114221320Z",
            0,
            seq(&[seq(&[field(1, int(2)), field(2, tlv(4, &[1]))])]),
        ),
    ] {
        assert_eq!(
            matched_error(&request, &bytes, "alice@PRISENA.TEST"),
            Some(HdfsKdcFailure::Preauthentication)
        );
    }
    for identity in ["client", "realm", "service"] {
        assert_eq!(
            matched_error(
                &request,
                &error_reply("alice", 24, false, Some(identity), false),
                "alice@PRISENA.TEST"
            ),
            None
        );
    }
    assert_eq!(
        matched_error(
            &request,
            &build(25, b"20231114221320Z", 0, seq(&[pa(19)])),
            "alice@PRISENA.TEST"
        ),
        Some(HdfsKdcFailure::EnctypePolicy)
    );
    assert_eq!(
        matched_error(
            &request,
            &build(25, b"20231114221320Z", 0, seq(&[pa(20)])),
            "alice@PRISENA.TEST"
        ),
        None
    );
}

/// A deadline that wins the outer select while KDC IO is pending must feed
/// network backoff; canceling that same future alone must not invent an outage.
#[test]
fn refuses_to_erase_a_pending_kdc_timeout_when_the_outer_deadline_wins() {
    use super::super::tests::poll;
    #[derive(Default)]
    struct PendingIo {
        dispatch: dispatch::DispatchState,
    }
    impl TrackedIo for PendingIo {
        fn dispatch(&self) -> &dispatch::DispatchState {
            &self.dispatch
        }
    }
    impl HostIo for PendingIo {
        type Reply = Vec<u8>;
        fn checkpoint(&self) -> HostResult<CheckedTime> {
            Ok(CheckedTime::new(1_700_000_000, 0).unwrap())
        }
        async fn exchange(&self, _: &[u8], _: ExchangeAllowance) -> HostResult<Vec<u8>> {
            std::future::pending().await
        }
    }
    let original = PendingIo::default();
    let io = ObservedIo::new(&original, "alice@PRISENA.TEST");
    let mut exchange = Box::pin(io.exchange(
        &[1],
        ExchangeAllowance {
            deadline: Instant::now(),
            ordinal: 1,
            max_reply_bytes: 65536,
        },
    ));
    assert!(poll(exchange.as_mut()).is_pending());
    drop(exchange);
    let canceled = HdfsAccessFailure::Authentication(AuthFailure::Provider(HostFailure::Canceled));
    assert_eq!(
        io.feedback(canceled, Some(HdfsAccessFailure::Deadline)),
        HdfsFailureClass::Network
    );
    assert_eq!(
        io.feedback(canceled, Some(HdfsAccessFailure::Canceled)),
        HdfsFailureClass::Canceled
    );
}
