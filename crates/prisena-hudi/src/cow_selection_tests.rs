use crate::cow_selection::*;
use crate::cow_selection_fixture_sources as fixtures;
fn file(name: &'static str, bytes: u64) -> Member<'static> {
    Member {
        name,
        kind: Kind::File,
        bytes,
        payload: None,
    }
}
fn dir(name: &'static str) -> Member<'static> {
    Member {
        name,
        kind: Kind::Directory,
        bytes: 0,
        payload: None,
    }
}
const P:&[u8]=b"hoodie.table.version=6\nhoodie.timeline.layout.version=1\nhoodie.table.type=COPY_ON_WRITE\nhoodie.archivelog.folder=archived\nhoodie.table.create.schema=unadmitted-inner-schema\n";
const C1:&[u8]=br#"{"operationType":"UPSERT","compacted":false,"partitionToWriteStats":{"p":[{"fileId":"f","path":"p/f_t_1.parquet","prevCommit":"null","fileSizeInBytes":10}]}}"#;
const C2:&[u8]=br#"{"operationType":"UPSERT","compacted":false,"partitionToWriteStats":{"p":[{"fileId":"f","path":"p/f_t_2.parquet","prevCommit":"1","fileSizeInBytes":20}]}}"#;
const R2:&[u8]=br#"{"operationType":"INSERT_OVERWRITE_TABLE","compacted":false,"partitionToReplaceFileIds":{"p":["f"]},"partitionToWriteStats":{"p":[{"fileId":"g","path":"p/g_t_2.parquet","prevCommit":"null","fileSizeInBytes":11}]}}"#;
struct Case {
    properties: &'static [u8],
    active: Vec<Member<'static>>,
    physical: Vec<Member<'static>>,
    archive: Vec<Member<'static>>,
}
impl Case {
    fn empty() -> Self {
        Self {
            properties: P,
            active: vec![
                Member {
                    name: "hoodie.properties",
                    kind: Kind::File,
                    bytes: P.len() as u64,
                    payload: Some(P),
                },
                dir("archived"),
            ],
            physical: vec![
                dir(".hoodie"),
                file(".hoodie/hoodie.properties", P.len() as u64),
                dir(".hoodie/archived"),
            ],
            archive: vec![],
        }
    }
    fn fixture() -> Self {
        let f = fixtures::ALL
            .iter()
            .find(|f| f.name == "v6_nonpartitioned")
            .unwrap();
        Self {
            properties: f.input.properties,
            active: f.input.active.members.to_vec(),
            physical: f.input.physical.members.to_vec(),
            archive: vec![],
        }
    }
    fn metadata(&mut self, name: &'static str, full: &'static str, payload: &'static [u8]) {
        self.active.push(Member {
            name,
            kind: Kind::File,
            bytes: payload.len() as u64,
            payload: Some(payload),
        });
        self.physical.push(file(full, payload.len() as u64));
    }
    fn input(&self) -> Input<'_> {
        Input {
            properties: self.properties,
            active: Namespace {
                directory: ACTIVE_DIRECTORY,
                members: &self.active,
                truncated: false,
            },
            archive: Namespace {
                directory: ARCHIVE_DIRECTORY,
                members: &self.archive,
                truncated: false,
            },
            physical: PhysicalInventory {
                members: &self.physical,
                truncated: false,
            },
        }
    }
    fn initial() -> Self {
        let mut c = Self::empty();
        c.metadata("1.commit", ".hoodie/1.commit", C1);
        c.physical.push(file("p/f_t_1.parquet", 10));
        c
    }
}
fn run(c: &Case) -> Result<OwnedSelection, Error<()>> {
    select(c.input(), Limits::default(), || Ok(()))
}
#[test]
fn seven_original_archives_select_the_exact_expected_current_bases() {
    for f in fixtures::ALL {
        let out = select(f.input, Limits::default(), || Ok::<_, ()>(())).unwrap();
        assert_eq!(out.latest(), f.latest);
        assert_eq!(
            out.selected()
                .iter()
                .map(|s| f.input.physical.members[s.physical_ordinal].name)
                .collect::<Vec<_>>(),
            f.expected,
            "{}",
            f.name
        );
        assert!(
            out.transitions()
                .iter()
                .filter(|g| g.completed())
                .all(|g| g.states[2].is_some())
        );
        if f.latest.is_none() {
            assert!(matches!(
                out.schema(),
                SchemaSource::NoCompletedWrite {
                    create_schema_declared: true
                }
            ));
        }
    }
}
#[test]
fn requested_and_legacy_inflight_markers_coexist_with_completed_state() {
    let c = Case::fixture();
    let out = run(&c).unwrap();
    assert_eq!(out.transitions().len(), 2);
    assert!(
        out.transitions()
            .iter()
            .all(|g| g.states.iter().all(Option::is_some))
    );
    assert!(
        !out.physical_bases()
            .iter()
            .any(|f| f.disposition == Disposition::Pending)
    );
}
#[test]
fn unresolved_pending_before_and_after_latest_never_becomes_committed() {
    let mut c = Case::fixture();
    c.metadata("000.commit.requested", ".hoodie/000.commit.requested", b"");
    c.metadata("000.inflight", ".hoodie/000.inflight", b"");
    c.metadata("9.inflight", ".hoodie/9.inflight", b"");
    c.physical.push(file("pending_t_000.parquet", 1));
    c.physical.push(file("future_t_9.parquet", 1));
    let out = run(&c).unwrap();
    assert_eq!(out.latest(), Some("20240418173551906"));
    assert_eq!(out.selected().len(), 1);
    let p = out
        .transitions()
        .iter()
        .filter(|t| !t.completed())
        .map(|g| g.instant.as_str())
        .collect::<Vec<_>>();
    assert_eq!(p, ["000", "9"]);
    assert_eq!(
        out.physical_bases()
            .iter()
            .filter(|p| p.disposition == Disposition::Pending)
            .count(),
        2
    );
}
#[test]
fn replacement_removes_groups_before_adding_new_writes() {
    let mut c = Case::initial();
    c.metadata("2.replacecommit", ".hoodie/2.replacecommit", R2);
    c.physical.push(file("p/g_t_2.parquet", 11));
    let out = run(&c).unwrap();
    assert_eq!(out.latest(), Some("2"));
    assert_eq!(out.selected().len(), 1);
    assert_eq!(
        c.physical[out.selected()[0].physical_ordinal].name,
        "p/g_t_2.parquet"
    );
    assert_eq!(
        out.physical_bases()
            .iter()
            .filter(|p| p.disposition == Disposition::NonSelectedCommitted)
            .count(),
        1
    );
}
#[test]
fn empty_overwrite_removes_groups_and_reuse_is_temporal_not_permanent_union() {
    let mut c = Case::initial();
    c.metadata("2.replacecommit",".hoodie/2.replacecommit",br#"{"operationType":"INSERT_OVERWRITE_TABLE","partitionToReplaceFileIds":{"p":["f"]},"partitionToWriteStats":{}}"#);
    let out = run(&c).unwrap();
    assert_eq!(out.latest(), Some("2"));
    assert!(out.selected().is_empty());
    c.metadata("3.commit",".hoodie/3.commit",br#"{"operationType":"UPSERT","partitionToWriteStats":{"p":[{"fileId":"f","path":"p/f_t_3.parquet","prevCommit":"null","fileSizeInBytes":30}]}}"#);
    c.physical.push(file("p/f_t_3.parquet", 30));
    let out = run(&c).unwrap();
    assert_eq!(out.latest(), Some("3"));
    assert_eq!(out.selected().len(), 1);
    assert_eq!(
        c.physical[out.selected()[0].physical_ordinal].name,
        "p/f_t_3.parquet"
    );
}
#[test]
fn selected_latest_missing_refuses_without_older_fallback_but_obsolete_absence_is_legal() {
    let mut c = Case::initial();
    c.metadata("2.commit", ".hoodie/2.commit", C2);
    assert!(matches!(run(&c), Err(Error::MissingSelected(_))));
    c.physical.retain(|m| m.name != "p/f_t_1.parquet");
    c.physical.push(file("p/f_t_2.parquet", 20));
    let out = run(&c).unwrap();
    assert_eq!(out.latest(), Some("2"));
    assert_eq!(out.selected().len(), 1);
}
#[test]
fn missing_predecessor_unknown_replacement_and_conflicting_group_writes_refuse() {
    let mut c = Case::empty();
    c.metadata("2.commit", ".hoodie/2.commit", C2);
    c.physical.push(file("p/f_t_2.parquet", 20));
    assert!(matches!(
        run(&c),
        Err(Error::Incomplete("predecessor has no current active group"))
    ));
    let mut c = Case::empty();
    c.metadata("2.replacecommit", ".hoodie/2.replacecommit", R2);
    c.physical.push(file("p/g_t_2.parquet", 11));
    assert!(matches!(
        run(&c),
        Err(Error::Incomplete("replacement group has no active origin"))
    ));
    let mut c = Case::empty();
    c.metadata("1.commit",".hoodie/1.commit",br#"{"operationType":"UPSERT","partitionToWriteStats":{"p":[{"fileId":"f","path":"p/f_t_1.parquet"},{"fileId":"f","path":"p/f_u_1.parquet"}]}}"#);
    c.physical.push(file("p/f_t_1.parquet", 10));
    c.physical.push(file("p/f_u_1.parquet", 10));
    assert!(matches!(
        run(&c),
        Err(Error::Conflict("same group/instant writes"))
    ));
}
#[test]
fn distinct_write_actions_with_same_requested_time_refuse() {
    let mut c = Case::initial();
    c.metadata("1.replacecommit", ".hoodie/1.replacecommit", R2);
    assert!(matches!(
        run(&c),
        Err(Error::Conflict(
            "same requested instant has distinct write actions"
        ))
    ));
}
#[test]
fn rollback_restore_unknown_and_mor_actions_are_explicitly_unsupported() {
    for (name, full) in [
        ("3.rollback", ".hoodie/3.rollback"),
        ("3.restore.requested", ".hoodie/3.restore.requested"),
        ("3.vendor", ".hoodie/3.vendor"),
        ("3.deltacommit", ".hoodie/3.deltacommit"),
        ("3.compaction.requested", ".hoodie/3.compaction.requested"),
        ("3.schemacommit", ".hoodie/3.schemacommit"),
    ] {
        let mut c = Case::initial();
        c.metadata(name, full, b"not commit JSON");
        assert!(matches!(run(&c), Err(Error::Unsupported(_))), "{name}");
    }
}
#[test]
fn clean_timestamp_is_observed_without_becoming_latest_or_resurrecting_a_file() {
    let mut c = Case::initial();
    c.metadata(
        "99.clean",
        ".hoodie/99.clean",
        b"uninterpreted clean payload",
    );
    let out = run(&c).unwrap();
    assert_eq!(out.latest(), Some("1"));
    assert_eq!(out.clean_ordinals().len(), 1);
    c.physical.retain(|m| m.name != "p/f_t_1.parquet");
    assert!(matches!(run(&c), Err(Error::MissingSelected(_))));
}
#[test]
fn correct_archive_namespace_and_complete_observation_are_mandatory() {
    let c = Case::initial();
    let mut i = c.input();
    i.archive.directory = "archived";
    assert!(matches!(
        select(i, Limits::default(), || Ok::<_, ()>(())),
        Err(Error::Unsupported(_))
    ));
    let mut c = Case::initial();
    c.physical
        .push(file(".hoodie/archived/.commits_.archive.1", 1));
    assert!(matches!(
        run(&c),
        Err(Error::Unsupported("nonempty archive namespace"))
    ));
    let c = Case::initial();
    for axis in 0..3 {
        let mut i = c.input();
        match axis {
            0 => i.active.truncated = true,
            1 => i.archive.truncated = true,
            _ => i.physical.truncated = true,
        };
        assert!(matches!(
            select(i, Limits::default(), || Ok::<_, ()>(())),
            Err(Error::Incomplete(_))
        ))
    }
}
#[test]
fn unrelated_future_or_older_physical_base_cannot_pass_an_active_minimum_heuristic() {
    for path in ["old_t_0.parquet", "new_t_9.parquet"] {
        let mut c = Case::initial();
        c.physical.push(file(path, 1));
        assert!(matches!(run(&c), Err(Error::UnexplainedPhysical(_))))
    }
}
#[test]
fn omitted_active_members_size_mismatch_duplicate_paths_and_mor_logs_refuse() {
    let mut c = Case::initial();
    c.physical.push(file(".hoodie/9.commit", 1));
    assert!(matches!(
        run(&c),
        Err(Error::Incomplete("immediate metadata member omitted"))
    ));
    let mut c = Case::initial();
    c.physical
        .iter_mut()
        .find(|m| m.name == "p/f_t_1.parquet")
        .unwrap()
        .bytes = 11;
    assert!(matches!(
        run(&c),
        Err(Error::Conflict("selected size declaration"))
    ));
    let mut c = Case::initial();
    c.physical.push(file("p/f_t_1.parquet", 10));
    assert!(matches!(
        run(&c),
        Err(Error::Conflict("duplicate physical spelling"))
    ));
    let mut c = Case::initial();
    c.physical.push(file("p/.f_1.log.1_token", 1));
    assert!(matches!(run(&c), Err(Error::Unsupported("MOR log member"))));
}
#[test]
fn original_callback_survives_every_reached_checkpoint_and_work_caps_only_narrow() {
    let c = Case::initial();
    let mut calls = 0;
    let out = select(c.input(), Limits::default(), || {
        calls += 1;
        Ok::<_, usize>(())
    })
    .unwrap();
    for stop in 1..=calls {
        let mut n = 0;
        let error = select(c.input(), Limits::default(), || {
            n += 1;
            if n == stop { Err(stop) } else { Ok(()) }
        })
        .unwrap_err();
        assert_eq!(error, Error::Interrupted(stop));
    }
    let exact = Limits {
        work_steps: out.work_steps(),
        ..Limits::default()
    };
    assert!(select(c.input(), exact, || Ok::<_, ()>(())).is_ok());
    assert!(
        select(
            c.input(),
            Limits {
                work_steps: exact.work_steps - 1,
                ..exact
            },
            || Ok::<_, ()>(())
        )
        .is_err()
    );
    assert!(
        select(
            c.input(),
            Limits {
                groups: 0,
                ..Limits::default()
            },
            || Ok::<_, ()>(())
        )
        .is_err()
    );
    let mut called = false;
    assert!(
        select(
            c.input(),
            Limits {
                groups: 1025,
                ..Limits::default()
            },
            || {
                called = true;
                Ok::<_, ()>(())
            }
        )
        .is_err()
    );
    assert!(!called);
}
#[test]
fn timeline_input_order_does_not_choose_the_snapshot() {
    let mut c = Case::fixture();
    let before = run(&c).unwrap();
    let selected = before
        .selected()
        .iter()
        .map(|s| c.physical[s.physical_ordinal].name)
        .collect::<Vec<_>>();
    c.active.reverse();
    let after = run(&c).unwrap();
    assert_eq!(after.latest(), Some("20240418173551906"));
    assert_eq!(
        after
            .selected()
            .iter()
            .map(|s| c.physical[s.physical_ordinal].name)
            .collect::<Vec<_>>(),
        selected
    );
}

#[test]
fn lexical_requested_order_is_used_without_numeric_or_calendar_conversion() {
    let mut c = Case::initial();
    c.metadata("10.commit",".hoodie/10.commit",br#"{"operationType":"UPSERT","partitionToWriteStats":{"p":[{"fileId":"f","path":"p/f_t_10.parquet","prevCommit":"1","fileSizeInBytes":10}]}}"#);
    c.metadata("2.commit",".hoodie/2.commit",br#"{"operationType":"UPSERT","partitionToWriteStats":{"p":[{"fileId":"f","path":"p/f_t_2.parquet","prevCommit":"10","fileSizeInBytes":20}]}}"#);
    c.physical.push(file("p/f_t_10.parquet", 10));
    c.physical.push(file("p/f_t_2.parquet", 20));
    let out = run(&c).unwrap();
    assert_eq!(out.latest(), Some("2"));
    assert_eq!(
        out.transitions()
            .iter()
            .map(|g| g.instant.as_str())
            .collect::<Vec<_>>(),
        ["1", "10", "2"]
    );
}
#[test]
fn non_fixture_operation_and_compacted_metadata_fail_the_staged_profile() {
    for bytes in [
        br#"{"operationType":"COMPACT","partitionToWriteStats":{}}"#.as_slice(),
        br#"{"operationType":"UPSERT","compacted":true,"partitionToWriteStats":{}}"#,
    ] {
        let mut c = Case::empty();
        c.metadata("1.commit", ".hoodie/1.commit", bytes);
        assert!(matches!(run(&c), Err(Error::Unsupported(_))));
    }
}

fn with_properties(bytes: &'static [u8]) -> Case {
    let mut c = Case::initial();
    c.properties = bytes;
    let member = c
        .active
        .iter_mut()
        .find(|m| m.name == "hoodie.properties")
        .unwrap();
    member.bytes = bytes.len() as u64;
    member.payload = Some(bytes);
    c.physical
        .iter_mut()
        .find(|m| m.name == ".hoodie/hoodie.properties")
        .unwrap()
        .bytes = bytes.len() as u64;
    c
}
macro_rules! dropped_properties {
    ($tail:literal) => { concat!("hoodie.table.version=6\nhoodie.timeline.layout.version=1\nhoodie.table.type=COPY_ON_WRITE\nhoodie.archivelog.folder=archived\n", $tail).as_bytes() }
}
#[test]
fn dropped_partition_profile_accepts_only_absent_or_decoded_exact_false() {
    for bytes in [
        dropped_properties!(""),
        dropped_properties!("hoodie.datasource.write.drop.partition.columns=false\n"),
        dropped_properties!("hoodie.datasource.write.drop.partition.colu\\u006dns=f\\u0061lse\n"),
    ] {
        let c = with_properties(bytes);
        assert_eq!(run(&c).unwrap().selected().len(), 1);
    }
    for bytes in [
        dropped_properties!("hoodie.datasource.write.drop.partition.columns=true\n"),
        dropped_properties!("hoodie.datasource.write.drop.partition.columns=tr\\u0075e\n"),
    ] {
        let c = with_properties(bytes);
        assert!(matches!(
            run(&c),
            Err(Error::Unsupported("dropped partition fields"))
        ));
    }
}
#[test]
fn malformed_literal_and_escaped_partition_modes_are_not_silently_false() {
    for bytes in [
        dropped_properties!("hoodie.datasource.write.drop.partition.columns=TRUE\n"),
        dropped_properties!("hoodie.datasource.write.drop.partition.columns=False\n"),
        dropped_properties!("hoodie.datasource.write.drop.partition.columns=garbage\n"),
        dropped_properties!("hoodie.datasource.write.drop.partition.columns=\n"),
        dropped_properties!("hoodie.datasource.write.drop.partition.columns=false \n"),
        dropped_properties!("hoodie.datasource.write.drop.partition.columns=\\u0054RUE\n"),
        dropped_properties!("hoodie.datasource.write.drop.partition.colu\\u006dns=gar\\u0062age\n"),
    ] {
        let c = with_properties(bytes);
        assert!(matches!(
            run(&c),
            Err(Error::Conflict("invalid dropped-partition boolean"))
        ));
    }
}
#[test]
fn duplicate_decoded_partition_modes_use_the_actual_last_property_occurrence() {
    for bytes in [
        dropped_properties!(
            "hoodie.datasource.write.drop.partition.columns=true\nhoodie.datasource.write.drop.partition.columns=false\n"
        ),
        dropped_properties!(
            "hoodie.datasource.write.drop.partition.columns=garbage\nhoodie.datasource.write.drop.partition.colu\\u006dns=f\\u0061lse\n"
        ),
    ] {
        let c = with_properties(bytes);
        assert_eq!(run(&c).unwrap().selected().len(), 1);
    }
    for bytes in [
        dropped_properties!(
            "hoodie.datasource.write.drop.partition.columns=false\nhoodie.datasource.write.drop.partition.columns=TRUE\n"
        ),
        dropped_properties!(
            "hoodie.datasource.write.drop.partition.columns=false\nhoodie.datasource.write.drop.partition.colu\\u006dns=garbage\n"
        ),
    ] {
        let c = with_properties(bytes);
        assert!(matches!(
            run(&c),
            Err(Error::Conflict("invalid dropped-partition boolean"))
        ));
    }
}
