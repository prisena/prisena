//! WP14-2 uses the real Projection/Reconcile/Delivery, not a second browser.
use super::*;
use crate::workspace_browser::browser::layout::LayoutEvidence;
use prisena_format_plugin_contract::{
    RecognitionMarkerKindV1 as Kind, RecognitionMarkerV1 as Marker, SourceMode,
};
use prisena_format_plugin_host::DirectoryLayoutRule;

fn marker(name: &str, kind: Kind) -> Marker {
    Marker {
        path: name.into(),
        kind,
    }
}
fn rules<'a>(format: &'a str, markers: &'a [Marker]) -> DirectoryLayoutRule<'a> {
    DirectoryLayoutRule {
        format_id: format,
        source_modes: &[SourceMode::LocalFd],
        markers,
    }
}
fn projection(source: EndpointKind, rules: &[DirectoryLayoutRule<'_>]) -> Projection {
    let mut p = Projection::new(directory(), Policy::resolve(&fixture_policy()).unwrap());
    p.layout = LayoutEvidence::test_rules(rules, source, CapabilityEpoch(1));
    p
}
fn put(
    p: &mut Projection,
    name: &[u8],
    kind: BrowserEntryKind,
    facet: BrowserFacet,
    time: u64,
    pass: Option<PassId>,
) {
    let mut value = entry("unused");
    value.key.name = RawName::new(name.to_vec(), 1024).unwrap();
    value.key.facet = facet;
    value.kind = kind;
    p.apply(value, evidence(&p.directory, time, time), pass, Tick(time))
        .unwrap();
}
fn formats(p: &Projection) -> Vec<String> {
    p.layout
        .hint()
        .map(|hint| {
            hint.formats()
                .iter()
                .map(|format| {
                    assert_eq!(format.callability, BrowserQualificationState::Unsupported);
                    format.format_id.clone()
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn passive_layout_uses_raw_names_kinds_and_all_markers_without_cross_facet_erasure() {
    let markers = [
        marker("_delta_log", Kind::Directory),
        marker("metadata", Kind::Directory),
    ];
    let rule = [rules("synthetic", &markers)];
    for endpoint in [
        EndpointKind::S3GeneralBucket,
        EndpointKind::S3Compatible,
        EndpointKind::Sftp,
        EndpointKind::Ftps,
    ] {
        let mut p = projection(endpoint, &rule);
        put(
            &mut p,
            b"_delta_log/",
            BrowserEntryKind::Prefix,
            BrowserFacet::Prefix,
            1,
            None,
        );
        assert!(formats(&p).is_empty());
        put(
            &mut p,
            b"metadata",
            BrowserEntryKind::Directory,
            BrowserFacet::Name,
            2,
            None,
        );
        assert_eq!(formats(&p), ["synthetic"]);
        put(
            &mut p,
            b"_delta_log",
            BrowserEntryKind::File,
            BrowserFacet::Object,
            3,
            None,
        );
        assert_eq!(
            formats(&p),
            ["synthetic"],
            "object and prefix are separate name facets"
        );
    }
    for kind in [
        BrowserEntryKind::File,
        BrowserEntryKind::Symlink,
        BrowserEntryKind::Unknown,
        BrowserEntryKind::Unsupported,
    ] {
        let mut p = projection(EndpointKind::Sftp, &rule);
        put(&mut p, b"_delta_log", kind, BrowserFacet::Name, 1, None);
        put(
            &mut p,
            b"metadata",
            BrowserEntryKind::Directory,
            BrowserFacet::Name,
            2,
            None,
        );
        assert!(formats(&p).is_empty());
    }
    for raw in [b"_DELTA_LOG".as_slice(), b"_delta_lo\xff".as_slice()] {
        let mut p = projection(EndpointKind::Sftp, &rule);
        put(
            &mut p,
            raw,
            BrowserEntryKind::Directory,
            BrowserFacet::Name,
            1,
            None,
        );
        put(
            &mut p,
            b"metadata",
            BrowserEntryKind::Directory,
            BrowserFacet::Name,
            2,
            None,
        );
        assert!(formats(&p).is_empty());
    }
    let unicode = [marker("é", Kind::Directory)];
    let mut p = projection(EndpointKind::Sftp, &[rules("unicode", &unicode)]);
    put(
        &mut p,
        "e\u{301}".as_bytes(),
        BrowserEntryKind::Directory,
        BrowserFacet::Name,
        1,
        None,
    );
    assert!(formats(&p).is_empty(), "no Unicode normalization");
}

#[test]
fn passive_layout_partitions_source_eligibility_and_retains_ambiguity() {
    let markers = [marker("metadata", Kind::Directory)];
    let nested = [marker("nested/schema", Kind::Directory)];
    let mut eligible = rules("iceberg", &nested);
    eligible.source_modes = &[SourceMode::RemoteProxy];
    let input = [
        rules("paimon", &markers),
        rules("iceberg", &markers),
        eligible,
        rules("nested", &nested),
    ];
    let mut p = projection(EndpointKind::S3GeneralBucket, &input);
    put(
        &mut p,
        b"metadata/",
        BrowserEntryKind::Prefix,
        BrowserFacet::Prefix,
        1,
        None,
    );
    assert_eq!(
        formats(&p),
        ["paimon"],
        "another eligible provider excludes the whole format"
    );
    let mut p = projection(EndpointKind::Ftps, &input);
    put(
        &mut p,
        b"metadata",
        BrowserEntryKind::Directory,
        BrowserFacet::Name,
        1,
        None,
    );
    assert_eq!(formats(&p), ["iceberg", "paimon"]);
    for endpoint in [
        EndpointKind::LocalVolume,
        EndpointKind::Hdfs,
        EndpointKind::S3DirectoryBucket,
        EndpointKind::Ftp,
    ] {
        let mut p = projection(endpoint, &input);
        put(
            &mut p,
            b"metadata",
            BrowserEntryKind::Directory,
            BrowserFacet::Name,
            1,
            None,
        );
        assert!(formats(&p).is_empty());
        assert_eq!(p.layout.retained_bytes(), 0);
    }
}

#[test]
fn passive_layout_survives_filter_and_eviction_but_reconcile_withdraws_missing_evicted_marker() {
    let markers = [marker("_delta_log", Kind::Directory)];
    let mut p = projection(EndpointKind::Ftps, &[rules("delta", &markers)]);
    put(
        &mut p,
        b"_delta_log",
        BrowserEntryKind::Directory,
        BrowserFacet::Name,
        1,
        None,
    );
    let mut filtered = query();
    filtered.name_filter = Some("unmatched".into());
    assert!(p.window(4, &filtered).is_empty());
    assert_eq!(formats(&p), ["delta"]);
    for n in 2..=5 {
        put(
            &mut p,
            format!("name-{n}").as_bytes(),
            BrowserEntryKind::File,
            BrowserFacet::Name,
            n,
            None,
        );
    }
    assert!(p.find(&entry("_delta_log").key).is_none());
    assert_eq!(formats(&p), ["delta"]);
    let mut reconcile = Reconcile::new(Policy::resolve(&fixture_policy()).unwrap());
    let pass = pass(&p.directory, 1, 10);
    reconcile.begin(pass.clone(), &p).unwrap();
    let mut source = traits();
    source.endpoint = EndpointKind::Ftps;
    let mut completed = end(&p.directory, pass.id.0, CompletenessBasis::ServerReported);
    completed.interval = ObservationInterval {
        start: Tick(20),
        end: Tick(30),
    };
    reconcile.end(completed, &mut p, &source, Tick(30)).unwrap();
    assert!(
        formats(&p).is_empty(),
        "absence must include bounded evidence outside ordinary residency"
    );
}

#[test]
fn passive_layout_partial_unknown_and_overlapping_observations_never_invent_absence() {
    let markers = [marker("_delta_log", Kind::Directory)];
    for basis in [
        CompletenessBasis::Unknown,
        CompletenessBasis::KnownTruncated,
    ] {
        let mut p = projection(EndpointKind::Sftp, &[rules("delta", &markers)]);
        put(
            &mut p,
            b"_delta_log",
            BrowserEntryKind::Directory,
            BrowserFacet::Name,
            1,
            None,
        );
        let pass = pass(&p.directory, 1, 10);
        let mut r = Reconcile::new(Policy::resolve(&fixture_policy()).unwrap());
        r.begin(pass.clone(), &p).unwrap();
        r.end(
            end(&p.directory, pass.id.0, basis),
            &mut p,
            &traits(),
            Tick(30),
        )
        .unwrap();
        assert_eq!(formats(&p), ["delta"]);
    }
    let mut p = projection(EndpointKind::Sftp, &[rules("delta", &markers)]);
    put(
        &mut p,
        b"_delta_log",
        BrowserEntryKind::Directory,
        BrowserFacet::Name,
        5,
        Some(PassId(1)),
    );
    let pass = pass(&p.directory, 2, 10);
    p.layout.withdraw_scope(
        &pass,
        &NativeScope::Directory,
        ObservationInterval {
            start: Tick(4),
            end: Tick(6),
        },
        CapabilityEpoch(1),
    );
    assert_eq!(formats(&p), ["delta"]);
    p.change_capability(CapabilityEpoch(2));
    assert!(formats(&p).is_empty());
}

#[test]
fn passive_layout_kind_changes_and_uncertainty_retract_until_fresh_evidence() {
    let markers = [marker("_delta_log", Kind::Directory)];
    let mut p = projection(EndpointKind::Sftp, &[rules("delta", &markers)]);
    put(
        &mut p,
        b"_delta_log",
        BrowserEntryKind::Directory,
        BrowserFacet::Name,
        1,
        None,
    );
    assert_eq!(formats(&p), ["delta"]);
    put(
        &mut p,
        b"_delta_log",
        BrowserEntryKind::Unknown,
        BrowserFacet::Name,
        2,
        None,
    );
    assert!(formats(&p).is_empty());
    put(
        &mut p,
        b"_delta_log",
        BrowserEntryKind::Directory,
        BrowserFacet::Name,
        3,
        None,
    );
    assert_eq!(formats(&p), ["delta"]);
    put(
        &mut p,
        b"_delta_log",
        BrowserEntryKind::File,
        BrowserFacet::Name,
        4,
        None,
    );
    assert!(formats(&p).is_empty());
}

#[test]
fn passive_layout_qualified_range_withdraws_only_its_original_prefix_keys() {
    let delta = [marker("_delta_log", Kind::Directory)];
    let other = [marker("metadata", Kind::Directory)];
    let mut p = projection(
        EndpointKind::S3GeneralBucket,
        &[rules("delta", &delta), rules("iceberg", &other)],
    );
    put(
        &mut p,
        b"_delta_log/",
        BrowserEntryKind::Prefix,
        BrowserFacet::Prefix,
        1,
        None,
    );
    put(
        &mut p,
        b"metadata/",
        BrowserEntryKind::Prefix,
        BrowserFacet::Prefix,
        2,
        None,
    );
    let pass = pass(&p.directory, 5, 10);
    let mut r = Reconcile::new(Policy::resolve(&fixture_policy()).unwrap());
    r.begin(pass, &p).unwrap();
    let boundary = |name: &[u8]| RawKey {
        name: RawName::new(name.to_vec(), 128).unwrap(),
        comparator: BrowserComparator::Utf8UnsignedBytes,
        facet: BrowserFacet::Prefix,
    };
    let scope = NativeScope::KeyRange {
        after: Some(boundary(b"_a/")),
        through: Some(boundary(b"_e/")),
    };
    let basis = CompletenessBasis::Qualified {
        profile: "fixture-range".into(),
        scope: scope.clone(),
    };
    let mut source = traits();
    source.endpoint = EndpointKind::S3GeneralBucket;
    source.consistency = supported(PageConsistency::NamespaceConsistentRange);
    r.range_evidence(
        &basis,
        &evidence(&p.directory, 20, 21),
        &scope,
        &mut p,
        &source,
        Tick(21),
    )
    .unwrap();
    assert_eq!(formats(&p), ["iceberg"]);
}

#[test]
fn passive_layout_refuses_overfull_rule_sets_without_truncating_ambiguity() {
    let markers = [marker("metadata", Kind::Directory)];
    let ids = (0..65)
        .map(|n| format!("format-{n:02}"))
        .collect::<Vec<_>>();
    let input = ids.iter().map(|id| rules(id, &markers)).collect::<Vec<_>>();
    let mut p = projection(EndpointKind::Ftps, &input);
    put(
        &mut p,
        b"metadata",
        BrowserEntryKind::Directory,
        BrowserFacet::Name,
        1,
        None,
    );
    assert!(formats(&p).is_empty());
    assert_eq!(p.layout.retained_bytes(), 0);
}

#[test]
fn passive_layout_evicted_uncertain_marker_keeps_newer_absence_against_late_positive() {
    let markers = [marker("_delta_log", Kind::Directory)];
    let mut p = projection(EndpointKind::Ftps, &[rules("delta", &markers)]);
    put(
        &mut p,
        b"_delta_log",
        BrowserEntryKind::Directory,
        BrowserFacet::Name,
        1,
        None,
    );
    put(
        &mut p,
        b"_delta_log",
        BrowserEntryKind::Unknown,
        BrowserFacet::Name,
        2,
        None,
    );
    for time in 3..=6 {
        put(
            &mut p,
            format!("other-{time}").as_bytes(),
            BrowserEntryKind::File,
            BrowserFacet::Name,
            time,
            None,
        );
    }
    assert!(p.find(&entry("_delta_log").key).is_none());
    let pass = pass(&p.directory, 1, 10);
    let mut r = Reconcile::new(Policy::resolve(&fixture_policy()).unwrap());
    r.begin(pass.clone(), &p).unwrap();
    let mut completed = end(&p.directory, pass.id.0, CompletenessBasis::ServerReported);
    completed.interval = ObservationInterval {
        start: Tick(20),
        end: Tick(30),
    };
    r.end(completed, &mut p, &traits(), Tick(30)).unwrap();
    put(
        &mut p,
        b"_delta_log",
        BrowserEntryKind::Directory,
        BrowserFacet::Name,
        5,
        None,
    );
    assert!(
        formats(&p).is_empty(),
        "a previously uncertain marker still needs the newer absence fence"
    );
    put(
        &mut p,
        b"_delta_log",
        BrowserEntryKind::Directory,
        BrowserFacet::Name,
        40,
        None,
    );
    assert_eq!(formats(&p), ["delta"]);
}

#[tokio::test]
async fn passive_layout_original_lease_funds_rules_pending_old_status_and_releases_at_end() {
    let fake = fake(false);
    fake.directories.store(true, Ordering::SeqCst);
    let mut source = traits();
    source.endpoint = EndpointKind::Sftp;
    *fake.reported_traits.lock().unwrap() = Some(source);
    let mut b =
        StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), fixture_policy()).unwrap();
    b.register_owner(owner(1)).unwrap();
    b.register_root(registration(1, true)).unwrap();
    let baseline = b.stats().resources;
    let view = observed(b.command(&owner(1), observe(1)));
    pump(&mut b, 80).await;
    let markers = [marker("name-0", Kind::Directory)];
    let rules = [rules("synthetic", &markers)];
    let requests = fake.requests.lock().unwrap().len();
    let before = b.stats().resources.bytes;
    assert!(b.test_set_layout_rules([1; 32], &rules));
    let installed = b.stats().resources.bytes;
    assert!(installed > before);
    // The initial event was not yet sent, so the latest target contains the hint.
    let event = b.next_event(&owner(1), &view).unwrap().unwrap();
    let BrowserEventBody::Snapshot {
        snapshot: BrowserSnapshot::Complete { window },
    } = &event.body
    else {
        panic!("complete snapshot");
    };
    assert!(window.status.layout_hint.is_some());
    assert!(b.test_set_layout_rules([2; 32], &[]));
    assert!(
        b.next_event(&owner(1), &view).unwrap().is_none(),
        "old sent view awaits ACK"
    );
    assert!(
        b.stats().resources.bytes >= installed,
        "withdrawing current hint does not refund pending old status"
    );
    assert_eq!(
        fake.requests.lock().unwrap().len(),
        requests,
        "no source work for either catalog change"
    );
    b.command(
        &owner(1),
        Command::Ack(BrowserAckRequest {
            request_sequence: 2,
            view: view.clone(),
            sequence: event.sequence,
        }),
    );
    let update = b.next_event(&owner(1), &view).unwrap().unwrap();
    let next_status = match update.body {
        BrowserEventBody::Status { status } => status.state,
        BrowserEventBody::Patch { patch } => patch.status,
        _ => panic!("updated status"),
    };
    assert!(next_status.layout_hint.is_none());
    b.command(
        &owner(1),
        Command::Release(BrowserReleaseRequest {
            request_sequence: 3,
            view,
        }),
    );
    pump(&mut b, 30).await;
    assert_eq!(
        b.stats().resources,
        baseline,
        "last lease release returns to its original account baseline"
    );
}

#[tokio::test]
async fn passive_layout_publication_funding_failure_drops_only_optional_hint() {
    let fake = fake(false);
    fake.directories.store(true, Ordering::SeqCst);
    let mut source = traits();
    source.endpoint = EndpointKind::Ftps;
    *fake.reported_traits.lock().unwrap() = Some(source);
    let mut b =
        StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), fixture_policy()).unwrap();
    b.register_owner(owner(1)).unwrap();
    b.register_root(registration(1, true)).unwrap();
    let view = observed(b.command(&owner(1), observe(1)));
    pump(&mut b, 80).await;
    let markers = [marker("name-0", Kind::Directory)];
    b.test_set_layout_rules([1; 32], &[rules("synthetic", &markers)]);
    assert!(!b.view(&owner(1), &view).unwrap().0.rows.is_empty());
    let requests = fake.requests.lock().unwrap().len();
    b.test_publish_view(&owner(1), &view, true).unwrap();
    let event = b.next_event(&owner(1), &view).unwrap().unwrap();
    let BrowserEventBody::Snapshot {
        snapshot: BrowserSnapshot::Complete { window },
    } = event.body
    else {
        panic!("complete");
    };
    assert!(window.status.layout_hint.is_none());
    assert!(!window.entries.is_empty());
    assert_eq!(fake.requests.lock().unwrap().len(), requests);
}
