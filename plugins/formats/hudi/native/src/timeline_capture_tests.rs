use super::*;
use std::convert::Infallible;

fn properties(bytes: &[u8]) -> PropertiesInspection {
    prisena_hudi::inspect_properties(bytes, &Default::default(), || Ok::<_, Infallible>(()))
        .unwrap()
}

fn observed(length: u64) -> LocalSourceWitness {
    LocalSourceWitness {
        device: 1,
        inode: 2,
        length,
        modified_seconds: 3,
        modified_nanoseconds: 4,
        changed_seconds: 5,
        changed_nanoseconds: 6,
    }
}

fn listing(names: &[(&str, LocalSourceEntryKind, u64)]) -> LocalSourceDirectoryListing {
    LocalSourceDirectoryListing {
        witness: observed(0),
        entries: names
            .iter()
            .enumerate()
            .map(|(i, (name, kind, length))| {
                let mut witness = observed(*length);
                witness.inode += i as u64;
                prisena_format_worker_runtime::LocalSourceDirectoryEntry {
                    name: (*name).into(),
                    kind: *kind,
                    witness,
                }
            })
            .collect(),
        raw_entries: names.len() + 2,
        retained_bytes: 0,
    }
}

#[test]
fn declared_profiles_select_only_fixed_literal_active_directories() {
    for (version, layout, expected) in [
        ("6", "1", TimelineProfile::Table6Layout1),
        ("8", "2", TimelineProfile::Table8Layout2),
        ("9", "2", TimelineProfile::Table9Layout2),
    ] {
        let input = properties(
            format!("hoodie.table.version={version}\nhoodie.timeline.layout.version={layout}\n")
                .as_bytes(),
        );
        assert_eq!(selected(&input).unwrap(), expected);
    }
    let v6 = properties(b"hoodie.table.version=6\nhoodie.timeline.layout.version=1\nhoodie.timeline.path=/unrelated\n");
    assert_eq!(selected(&v6).unwrap(), TimelineProfile::Table6Layout1);
    for path in [
        "../outside",
        "/outside",
        "nested/timeline",
        "timeline%2felsewhere",
        "",
    ] {
        let input = properties(
            format!("hoodie.table.version=8\nhoodie.timeline.layout.version=2\nhoodie.timeline.path={path}\n").as_bytes(),
        );
        assert!(selected(&input).is_err());
    }
    assert!(selected(&properties(b"hoodie.table.name=declaration-only\n")).is_err());
}

#[test]
fn owned_entries_keep_every_listing_ordinal_name_state_and_witness_without_a_snapshot() {
    let source = listing(&[
        ("hoodie.properties", LocalSourceEntryKind::File, 100),
        ("1.commit.requested", LocalSourceEntryKind::File, 0),
        ("1.inflight", LocalSourceEntryKind::File, 0),
        ("1.commit", LocalSourceEntryKind::File, 3),
        ("archived", LocalSourceEntryKind::Directory, 0),
        ("2.vendor", LocalSourceEntryKind::File, 200),
    ]);
    let output = entries(&source, TimelineProfile::Table6Layout1, || Ok(())).unwrap();
    assert_eq!(output.len(), source.entries.len());
    for (i, (captured, original)) in output.iter().zip(&source.entries).enumerate() {
        assert_eq!(captured.ordinal, i);
        assert_eq!(captured.name, original.name);
        assert_eq!(captured.witness, original.witness);
        assert_eq!(captured.kind, original.kind);
        assert!(
            captured.payload.is_none(),
            "source capture is a separate step"
        );
    }
    assert!(!output[0].canonical);
    assert!(output[1].canonical && !output[1].completed);
    assert!(output[2].canonical && !output[2].completed);
    assert!(output[3].canonical && output[3].completed);
    assert!(!output[4].canonical);
    assert!(!output[5].canonical);
}

#[test]
fn malformed_names_special_instant_shapes_and_payload_limits_refuse_whole_output() {
    for name in [
        "1.commit.unknown",
        "1/2.commit",
        "1\\2.commit",
        "1_2.commit",
    ] {
        let source = listing(&[(name, LocalSourceEntryKind::File, 1)]);
        assert!(entries(&source, TimelineProfile::Table6Layout1, || Ok(())).is_err());
    }
    let source = listing(&[("1.commit", LocalSourceEntryKind::Directory, 0)]);
    assert!(entries(&source, TimelineProfile::Table6Layout1, || Ok(())).is_err());
    let source = listing(&[(
        "1.commit",
        LocalSourceEntryKind::File,
        MAX_PAYLOAD_BYTES as u64 + 1,
    )]);
    assert!(entries(&source, TimelineProfile::Table6Layout1, || Ok(())).is_err());
    let names = (0..5).map(|i| format!("{i}.commit")).collect::<Vec<_>>();
    let input = names
        .iter()
        .map(|name| {
            (
                name.as_str(),
                LocalSourceEntryKind::File,
                MAX_PAYLOAD_BYTES as u64,
            )
        })
        .collect::<Vec<_>>();
    let source = listing(&input);
    assert!(entries(&source, TimelineProfile::Table6Layout1, || Ok(())).is_err());
}

#[test]
fn requested_layout_observer_covers_owned_names_parser_and_every_cancelled_prefix() {
    let names = (0..MAX_ENTRIES)
        .map(|i| format!("{i}.{}", "x".repeat(250)))
        .collect::<Vec<_>>();
    let input = names
        .iter()
        .map(|name| (name.as_str(), LocalSourceEntryKind::File, 0))
        .collect::<Vec<_>>();
    let source = listing(&input);
    let (result, peak, reallocations) =
        crate::test_alloc::measure(|| entries(&source, TimelineProfile::Table6Layout1, || Ok(())));
    assert_eq!(result.unwrap().len(), MAX_ENTRIES);
    assert!(peak as u64 <= working_quote().unwrap());
    assert_eq!(reallocations, 0);
    let mut calls = 0;
    entries(&source, TimelineProfile::Table6Layout1, || {
        calls += 1;
        Ok(())
    })
    .unwrap();
    for cancel_at in 1..=calls {
        let mut current = 0;
        let (error, peak, reallocations) = crate::test_alloc::measure(|| {
            entries(&source, TimelineProfile::Table6Layout1, || {
                current += 1;
                if current == cancel_at {
                    Err(AdapterFailure::new(
                        "trustedCancellation",
                        "timeline-observer",
                    ))
                } else {
                    Ok(())
                }
            })
            .err()
            .unwrap()
        });
        assert!(peak as u64 <= working_quote().unwrap());
        assert_eq!(reallocations, 0);
        assert_eq!(error.code, "trustedCancellation");
        assert_eq!(error.subject, "timeline-observer");
    }
}

#[test]
fn namespace_hash_binds_original_names_kinds_and_all_witness_fields() {
    let original = listing(&[("1.commit", LocalSourceEntryKind::File, 3)]);
    let hash = |value: &LocalSourceDirectoryListing| {
        let mut digest = Sha256::new();
        namespace_digest(&mut digest, ".hoodie", value);
        <[u8; 32]>::from(digest.finalize())
    };
    let expected = hash(&original);
    let mut changed = original.clone();
    changed.entries[0].name = "2.commit".into();
    assert_ne!(expected, hash(&changed));
    let mut changed = original.clone();
    changed.entries[0].kind = LocalSourceEntryKind::Directory;
    assert_ne!(expected, hash(&changed));
    let mut changed = original.clone();
    changed.entries[0].witness.changed_nanoseconds += 1;
    assert_ne!(expected, hash(&changed));
}
