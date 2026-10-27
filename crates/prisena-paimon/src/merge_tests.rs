use super::*;
use std::convert::Infallible;
fn live() -> Result<(), Infallible> {
    Ok(())
}
fn columns() -> [Column; 2] {
    [
        Column {
            kind: Kind::Int,
            nullable: false,
        },
        Column {
            kind: Kind::String,
            nullable: true,
        },
    ]
}
#[test]
fn a_newer_retract_removes_the_older_add_after_global_merge() {
    let columns = columns();
    let old = [Value::Int(1), Value::String("old")];
    let deleted = [Value::Int(1), Value::Null];
    let rows = [
        Row {
            key: 1,
            internal_sequence: 10,
            kind: 0,
            values: &old,
        },
        Row {
            key: 1,
            internal_sequence: 11,
            kind: 3,
            values: &deleted,
        },
    ];
    let mut order = [usize::MAX; 2];
    let mut sort = [usize::MAX; 2];
    let mut output = [usize::MAX; 2];
    let merged = deduplicate(
        Input {
            columns: &columns,
            rows: &rows,
            options: Options::default(),
        },
        &mut order,
        &mut sort,
        &mut output,
        Limits::default(),
        &mut live,
    )
    .unwrap();
    assert!(merged.indices().is_empty());
    assert_eq!(merged.stats().supplied_rows, 2);
    assert_eq!(merged.stats().winning_retracts, 1);
}

fn scratch(n: usize) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
    (
        vec![usize::MAX; n],
        vec![usize::MAX; n],
        vec![usize::MAX; n],
    )
}

#[test]
fn all_32_official_sort_observations_match_or_refuse_the_recorded_ambiguity() {
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "../../../test-data/paimon-pk-oracle-v1/oracle.json"
    ))
    .unwrap();
    let cases = oracle["officialSortMergeCases"].as_array().unwrap();
    assert_eq!(cases.len(), 32);
    let columns = [
        Column {
            kind: Kind::String,
            nullable: true,
        },
        Column {
            kind: Kind::BigInt,
            nullable: true,
        },
    ];
    let mut ambiguous = 0;
    for case in cases {
        // These are the two official sorting algorithms, not table merge engines.
        assert!(matches!(
            case["algorithm"]["engine"].as_str().unwrap(),
            "MIN_HEAP" | "LOSER_TREE"
        ));
        let input = case["inputReaders"].as_array().unwrap();
        let values: Vec<_> = input
            .iter()
            .map(|row| {
                [
                    Value::String(row["payload"].as_str().unwrap()),
                    Value::BigInt(row["sourceSequence"].as_i64().unwrap()),
                ]
            })
            .collect();
        let rows: Vec<_> = input
            .iter()
            .zip(&values)
            .map(|(row, values)| Row {
                key: row["key"][0].as_i64().unwrap().try_into().unwrap(),
                internal_sequence: row["sequence"].as_i64().unwrap(),
                kind: row["kindByte"].as_i64().unwrap().try_into().unwrap(),
                values,
            })
            .collect();
        let user = case["algorithm"]["userSequenceFields"].as_array().unwrap();
        let sequence = if user.is_empty() {
            Sequence::Internal
        } else {
            assert_eq!(user, &vec![serde_json::json!("version")]);
            Sequence::UserFields {
                fields: &[1],
                direction: if case["algorithm"]["userSequenceAscending"]
                    .as_bool()
                    .unwrap()
                {
                    Direction::Ascending
                } else {
                    Direction::Descending
                },
            }
        };
        let options = Options {
            sequence,
            ignore_delete: case["algorithm"]["ignoreDelete"].as_bool().unwrap(),
            ..Options::default()
        };
        let (mut order, mut sort, mut output) = scratch(rows.len());
        let result = deduplicate(
            Input {
                columns: &columns,
                rows: &rows,
                options,
            },
            &mut order,
            &mut sort,
            &mut output,
            Limits::default(),
            &mut live,
        );
        if case["finiteProfileDisposition"] == "UnsupportedAmbiguousEqualSequence" {
            assert!(
                matches!(
                    result,
                    Err(Error::Unsupported(Refusal::AmbiguousEqualSequence))
                ),
                "{}",
                case["case"]
            );
            assert!(output.iter().all(|&index| index == usize::MAX));
            ambiguous += 1;
        } else {
            let merged = result.unwrap();
            let actual:Vec<_>=merged.indices().iter().map(|&index|{let row=&rows[index];let [Value::String(payload),Value::BigInt(version)]=row.values else{panic!("literal fixture types")};serde_json::json!({"key":[row.key],"sequence":row.internal_sequence,"kindByte":row.kind,"payload":payload,"sourceSequence":version})}).collect();
            let expected:Vec<_>=case["resultBeforeDropDelete"].as_array().unwrap().iter().filter(|row|row["add"].as_bool().unwrap()).map(|row|serde_json::json!({"key":row["key"],"sequence":row["sequence"],"kindByte":row["kindByte"],"payload":row["payload"],"sourceSequence":row["sourceSequence"]})).collect();
            assert_eq!(actual, expected, "{} {:?}", case["case"], case["algorithm"]);
            let payloads: Vec<_> = actual.iter().map(|row| row["payload"].clone()).collect();
            assert_eq!(
                serde_json::Value::Array(payloads),
                case["derivedAfterDropRetractsPayloads"]
            );
        }
    }
    assert_eq!(ambiguous, 4);
}

fn reference_rows<'a>(
    case: &serde_json::Value,
    physical: &'a serde_json::Value,
    apply_oracle_dv: bool,
) -> Vec<&'a serde_json::Value> {
    let table = case["table"].as_str().unwrap();
    let snapshot = case["snapshotId"].as_i64().unwrap();
    let mut selected = Vec::new();
    for file in case["officialMetadataActiveFiles"].as_array().unwrap() {
        let id = &file["identity"];
        let name = id["fileName"].as_str().unwrap();
        let path = format!("{table}/bucket-{}/{name}", id["bucket"].as_i64().unwrap());
        let observed: Vec<_> = physical["physicalFiles"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|file| file["path"] == path)
            .collect();
        assert_eq!(observed.len(), 1, "exact reference physical member");
        let masks: Vec<_> = if apply_oracle_dv {
            physical["deletionVectors"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|mask| {
                    table == "pk_dv"
                        && mask["dataFileName"] == name
                        && mask["sourceSelections"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|selection| selection["snapshotId"] == snapshot)
                })
                .collect()
        } else {
            Vec::new()
        };
        assert!(masks.len() <= 1);
        for row in observed[0]["rows"].as_array().unwrap() {
            let ordinal = row["physicalFileOrdinal"].as_u64().unwrap();
            if masks.iter().any(|mask| {
                mask["officialDeletedPhysicalFileOrdinals"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|deleted| deleted.as_u64() == Some(ordinal))
            }) {
                continue;
            }
            selected.push(row);
        }
    }
    selected
}
fn merge_reference_rows(
    case: &serde_json::Value,
    physical: &serde_json::Value,
    apply_oracle_dv: bool,
) -> serde_json::Value {
    let selected = reference_rows(case, physical, apply_oracle_dv);
    let values: Vec<_> = selected
        .iter()
        .map(|row| {
            let row = &row["values"];
            [
                Value::Int(row["id"].as_i64().unwrap().try_into().unwrap()),
                row["value"].as_str().map_or(Value::Null, Value::String),
            ]
        })
        .collect();
    let rows: Vec<_> = selected
        .iter()
        .zip(&values)
        .map(|(row, values)| {
            let row = &row["values"];
            Row {
                key: row["_KEY_id"].as_i64().unwrap().try_into().unwrap(),
                internal_sequence: row["_SEQUENCE_NUMBER"].as_i64().unwrap(),
                kind: row["_VALUE_KIND"].as_i64().unwrap().try_into().unwrap(),
                values,
            }
        })
        .collect();
    let columns = columns();
    let (mut order, mut sort, mut output) = scratch(rows.len());
    let merged = deduplicate(
        Input {
            columns: &columns,
            rows: &rows,
            options: Options::default(),
        },
        &mut order,
        &mut sort,
        &mut output,
        Limits::default(),
        &mut live,
    )
    .unwrap();
    serde_json::Value::Array(
        merged
            .indices()
            .iter()
            .map(|&index| {
                let [Value::Int(id), value] = rows[index].values else {
                    panic!("literal fixture types")
                };
                let text = match value {
                    Value::Null => serde_json::Value::Null,
                    Value::String(s) => serde_json::json!(s),
                    _ => panic!("literal STRING"),
                };
                serde_json::json!([id, text])
            })
            .collect(),
    )
}

#[test]
fn actual_pk_mor_versions_and_trusted_oracle_masked_dv_inputs_match_all_eight_reader_cases() {
    let metadata: serde_json::Value = serde_json::from_str(include_str!(
        "../../../test-data/paimon-standard-v1/METADATA_ORACLE.json"
    ))
    .unwrap();
    let physical: serde_json::Value = serde_json::from_str(include_str!(
        "../../../test-data/paimon-pk-oracle-v1/oracle.json"
    ))
    .unwrap();
    let mut seen = 0;
    for case in metadata["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|case| case["table"] != "append")
    {
        // Test-only trusted reference selection and already decoded official DV
        // ordinals. This is not a DV decoder or an application source gate.
        let actual = merge_reference_rows(case, &physical, true);
        assert_eq!(
            actual, case["logicalRows"],
            "{} {}",
            case["table"], case["snapshotId"]
        );
        seen += 1;
    }
    assert_eq!(seen, 8);
}

#[test]
fn pure_merge_does_not_pretend_to_apply_an_unprovided_deletion_vector() {
    let metadata: serde_json::Value = serde_json::from_str(include_str!(
        "../../../test-data/paimon-standard-v1/METADATA_ORACLE.json"
    ))
    .unwrap();
    let physical: serde_json::Value = serde_json::from_str(include_str!(
        "../../../test-data/paimon-pk-oracle-v1/oracle.json"
    ))
    .unwrap();
    let case = metadata["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["table"] == "pk_dv" && case["snapshotId"] == 6)
        .unwrap();
    assert_eq!(
        merge_reference_rows(case, &physical, false),
        serde_json::json!([[1, "a"], [2, "b2"], [3, "c"], [4, "d"]])
    );
    assert_ne!(
        merge_reference_rows(case, &physical, false),
        case["logicalRows"]
    );
    assert_eq!(
        merge_reference_rows(case, &physical, true),
        case["logicalRows"]
    );
}

fn logical<'a>(merged: &Merged<'a, '_>) -> Vec<(i32, Option<&'a str>)> {
    merged
        .indices()
        .iter()
        .map(|&index| {
            let row = &merged.rows[index];
            let text = match row.values[1] {
                Value::Null => None,
                Value::String(text) => Some(text),
                _ => panic!("STRING fixture"),
            };
            (row.key, text)
        })
        .collect()
}
fn permute<'a>(
    rows: &[Row<'a>],
    used: &mut [bool],
    selected: &mut Vec<Row<'a>>,
    run: &mut impl FnMut(&[Row<'a>]),
) {
    if selected.len() == rows.len() {
        run(selected);
        return;
    }
    for index in 0..rows.len() {
        if !used[index] {
            used[index] = true;
            selected.push(rows[index]);
            permute(rows, used, selected, run);
            selected.pop();
            used[index] = false;
        }
    }
}
#[test]
fn permutations_repeats_and_absent_level_filename_precedence_preserve_logical_values() {
    let columns = columns();
    let values = [
        [Value::Int(1), Value::String("old")],
        [Value::Int(1), Value::String("new")],
        [Value::Int(2), Value::String("gone")],
        [Value::Int(2), Value::Null],
        [Value::Int(3), Value::String("keep")],
    ];
    let rows = [
        Row {
            key: 1,
            internal_sequence: 1,
            kind: 0,
            values: &values[0],
        },
        Row {
            key: 1,
            internal_sequence: 3,
            kind: 2,
            values: &values[1],
        },
        Row {
            key: 2,
            internal_sequence: 2,
            kind: 0,
            values: &values[2],
        },
        Row {
            key: 2,
            internal_sequence: 4,
            kind: 3,
            values: &values[3],
        },
        Row {
            key: 3,
            internal_sequence: -1,
            kind: 0,
            values: &values[4],
        },
    ];
    let mut checked = 0;
    permute(
        &rows,
        &mut [false; 5],
        &mut Vec::with_capacity(5),
        &mut |permutation| {
            // No level, filename, reader order or acquisition ordinal is an input.
            for repeated in [false, true] {
                let mut input = permutation.to_vec();
                if repeated {
                    input.extend_from_slice(permutation);
                }
                let (mut order, mut sort, mut output) = scratch(input.len());
                let merged = deduplicate(
                    Input {
                        columns: &columns,
                        rows: &input,
                        options: Options::default(),
                    },
                    &mut order,
                    &mut sort,
                    &mut output,
                    Limits::default(),
                    &mut live,
                )
                .unwrap();
                assert_eq!(logical(&merged), [(1, Some("new")), (3, Some("keep"))]);
                assert_eq!(merged.stats().supplied_rows, input.len());
                assert_eq!(merged.stats().logical_adds, 2);
                checked += 1;
            }
        },
    );
    assert_eq!(checked, 240);
}

#[test]
fn signed_key_internal_and_user_sequence_extrema_do_not_wrap_or_reverse_internal_fallback() {
    let columns = [
        Column {
            kind: Kind::String,
            nullable: true,
        },
        Column {
            kind: Kind::BigInt,
            nullable: true,
        },
    ];
    let values = [
        [Value::String("low-user"), Value::BigInt(i64::MIN)],
        [Value::String("high-user"), Value::BigInt(i64::MAX)],
    ];
    let rows = [
        Row {
            key: 1,
            internal_sequence: i64::MAX,
            kind: 0,
            values: &values[0],
        },
        Row {
            key: 1,
            internal_sequence: i64::MIN,
            kind: 0,
            values: &values[1],
        },
    ];
    for (direction, wanted) in [
        (Direction::Ascending, "high-user"),
        (Direction::Descending, "low-user"),
    ] {
        let (mut order, mut sort, mut output) = scratch(2);
        let options = Options {
            sequence: Sequence::UserFields {
                fields: &[1],
                direction,
            },
            ..Options::default()
        };
        let merged = deduplicate(
            Input {
                columns: &columns,
                rows: &rows,
                options,
            },
            &mut order,
            &mut sort,
            &mut output,
            Limits::default(),
            &mut live,
        )
        .unwrap();
        assert!(matches!(merged.row(0).unwrap().values[0],Value::String(text) if text==wanted));
    }
    let same = [
        [Value::String("internal-min"), Value::BigInt(i64::MIN)],
        [Value::String("internal-max"), Value::BigInt(i64::MIN)],
    ];
    let rows = [
        Row {
            key: i32::MIN,
            internal_sequence: i64::MIN,
            kind: 0,
            values: &same[0],
        },
        Row {
            key: i32::MIN,
            internal_sequence: i64::MAX,
            kind: 0,
            values: &same[1],
        },
        Row {
            key: i32::MAX,
            internal_sequence: -1,
            kind: 0,
            values: &same[0],
        },
    ];
    for sequence in [
        Sequence::Internal,
        Sequence::UserFields {
            fields: &[1],
            direction: Direction::Descending,
        },
    ] {
        let (mut order, mut sort, mut output) = scratch(3);
        let options = Options {
            sequence,
            ..Options::default()
        };
        let merged = deduplicate(
            Input {
                columns: &columns,
                rows: &rows,
                options,
            },
            &mut order,
            &mut sort,
            &mut output,
            Limits::default(),
            &mut live,
        )
        .unwrap();
        assert_eq!(merged.row(0).unwrap().key, i32::MIN);
        assert_eq!(merged.row(0).unwrap().internal_sequence, i64::MAX);
        assert_eq!(merged.row(1).unwrap().key, i32::MAX);
    }
}

#[test]
fn same_rank_identical_adds_are_logical_representatives_but_different_values_refuse() {
    let columns = columns();
    let a = [Value::Int(1), Value::String("same")];
    let b = [Value::Int(1), Value::String("different")];
    for different in [false, true] {
        let rows = [
            Row {
                key: 1,
                internal_sequence: 10,
                kind: 0,
                values: &a,
            },
            Row {
                key: 1,
                internal_sequence: 10,
                kind: 2,
                values: if different { &b } else { &a },
            },
        ];
        for reversed in [false, true] {
            let input = if reversed { [rows[1], rows[0]] } else { rows };
            let (mut order, mut sort, mut output) = scratch(2);
            let result = deduplicate(
                Input {
                    columns: &columns,
                    rows: &input,
                    options: Options::default(),
                },
                &mut order,
                &mut sort,
                &mut output,
                Limits::default(),
                &mut live,
            );
            if different {
                assert!(matches!(
                    result,
                    Err(Error::Unsupported(Refusal::AmbiguousEqualSequence))
                ));
                assert_eq!(output, [usize::MAX; 2]);
            } else {
                let merged = result.unwrap();
                assert_eq!(logical(&merged), [(1, Some("same"))]);
                assert!(matches!(merged.row(0).unwrap().kind, 0 | 2));
            }
        }
    }
}

#[test]
fn a_strictly_newer_add_or_retract_supersedes_old_ambiguous_adds() {
    let columns = columns();
    let values = [
        [Value::Int(1), Value::String("A")],
        [Value::Int(1), Value::String("B")],
        [Value::Int(1), Value::String("latest")],
    ];
    for final_kind in [0, 3] {
        let rows = [
            Row {
                key: 1,
                internal_sequence: 10,
                kind: 0,
                values: &values[0],
            },
            Row {
                key: 1,
                internal_sequence: 10,
                kind: 0,
                values: &values[1],
            },
            Row {
                key: 1,
                internal_sequence: 11,
                kind: final_kind,
                values: &values[2],
            },
        ];
        permute(
            &rows,
            &mut [false; 3],
            &mut Vec::with_capacity(3),
            &mut |rows| {
                let (mut order, mut sort, mut output) = scratch(3);
                let merged = deduplicate(
                    Input {
                        columns: &columns,
                        rows,
                        options: Options::default(),
                    },
                    &mut order,
                    &mut sort,
                    &mut output,
                    Limits::default(),
                    &mut live,
                )
                .unwrap();
                assert_eq!(
                    logical(&merged),
                    if final_kind == 0 {
                        vec![(1, Some("latest"))]
                    } else {
                        Vec::new()
                    }
                );
            },
        );
    }
}

#[test]
fn delete_only_ignore_delete_and_all_four_row_kinds_follow_add_retract_semantics() {
    let columns = columns();
    let add = [Value::Int(1), Value::String("add")];
    let retract = [Value::Int(1), Value::Null];
    for retract_kind in [1, 3] {
        for add_kind in [0, 2] {
            for newer in [false, true] {
                for ignore_delete in [false, true] {
                    let rows = [
                        Row {
                            key: 1,
                            internal_sequence: 10,
                            kind: add_kind,
                            values: &add,
                        },
                        Row {
                            key: 1,
                            internal_sequence: if newer { 11 } else { 10 },
                            kind: retract_kind,
                            values: &retract,
                        },
                    ];
                    let (mut order, mut sort, mut output) = scratch(2);
                    let options = Options {
                        ignore_delete,
                        ..Options::default()
                    };
                    let merged = deduplicate(
                        Input {
                            columns: &columns,
                            rows: &rows,
                            options,
                        },
                        &mut order,
                        &mut sort,
                        &mut output,
                        Limits::default(),
                        &mut live,
                    )
                    .unwrap();
                    assert_eq!(merged.indices().len(), usize::from(!newer || ignore_delete));
                }
            }
        }
        let rows = [Row {
            key: 1,
            internal_sequence: 11,
            kind: retract_kind,
            values: &retract,
        }];
        for ignore_delete in [false, true] {
            let (mut order, mut sort, mut output) = scratch(1);
            let merged = deduplicate(
                Input {
                    columns: &columns,
                    rows: &rows,
                    options: Options {
                        ignore_delete,
                        ..Options::default()
                    },
                },
                &mut order,
                &mut sort,
                &mut output,
                Limits::default(),
                &mut live,
            )
            .unwrap();
            assert!(merged.indices().is_empty());
        }
    }
}

#[test]
fn complete_nullable_replacement_and_surviving_not_null_validation_are_not_partial_update() {
    let mut columns = columns();
    let old = [Value::Int(1), Value::String("old")];
    let null = [Value::Int(1), Value::Null];
    let rows = [
        Row {
            key: 1,
            internal_sequence: 10,
            kind: 0,
            values: &old,
        },
        Row {
            key: 1,
            internal_sequence: 11,
            kind: 0,
            values: &null,
        },
    ];
    let (mut order, mut sort, mut output) = scratch(2);
    let merged = deduplicate(
        Input {
            columns: &columns,
            rows: &rows,
            options: Options::default(),
        },
        &mut order,
        &mut sort,
        &mut output,
        Limits::default(),
        &mut live,
    )
    .unwrap();
    assert_eq!(logical(&merged), [(1, None)]);
    columns[1].nullable = false;
    for kind in [0, 3] {
        let rows = [
            Row {
                key: 1,
                internal_sequence: 10,
                kind: 0,
                values: &old,
            },
            Row {
                key: 1,
                internal_sequence: 11,
                kind,
                values: &null,
            },
        ];
        let (mut order, mut sort, mut output) = scratch(2);
        let result = deduplicate(
            Input {
                columns: &columns,
                rows: &rows,
                options: Options::default(),
            },
            &mut order,
            &mut sort,
            &mut output,
            Limits::default(),
            &mut live,
        );
        if kind == 0 {
            assert!(matches!(
                result,
                Err(Error::Invalid("null surviving value"))
            ));
            assert_eq!(output, [usize::MAX; 2]);
        } else {
            assert!(result.unwrap().indices().is_empty());
        }
    }
}

#[test]
fn non_key_filter_after_merge_cannot_resurrect_an_old_matching_row() {
    let columns = columns();
    let old = [Value::Int(1), Value::String("match")];
    let new = [Value::Int(1), Value::String("no")];
    let rows = [
        Row {
            key: 1,
            internal_sequence: 0,
            kind: 0,
            values: &old,
        },
        Row {
            key: 1,
            internal_sequence: 1,
            kind: 0,
            values: &new,
        },
    ];
    let (mut order, mut sort, mut output) = scratch(2);
    let merged = deduplicate(
        Input {
            columns: &columns,
            rows: &rows,
            options: Options::default(),
        },
        &mut order,
        &mut sort,
        &mut output,
        Limits::default(),
        &mut live,
    )
    .unwrap();
    let filtered: Vec<_> = logical(&merged)
        .into_iter()
        .filter(|(_, value)| *value == Some("match"))
        .collect();
    assert!(filtered.is_empty());
    assert_eq!(merged.stats().supplied_rows, 2);
}

#[test]
fn unsupported_engine_and_sequence_profiles_never_fall_back_to_internal_ordering() {
    let columns = [
        Column {
            kind: Kind::String,
            nullable: true,
        },
        Column {
            kind: Kind::BigInt,
            nullable: true,
        },
    ];
    let values = [Value::String("payload"), Value::BigInt(2)];
    let row = [Row {
        key: 1,
        internal_sequence: 10,
        kind: 0,
        values: &values,
    }];
    for engine in [
        Engine::PartialUpdate,
        Engine::Aggregate,
        Engine::FirstRow,
        Engine::Unsupported,
    ] {
        let (mut order, mut sort, mut output) = scratch(1);
        let result = deduplicate(
            Input {
                columns: &columns,
                rows: &row,
                options: Options {
                    engine,
                    ..Options::default()
                },
            },
            &mut order,
            &mut sort,
            &mut output,
            Limits::default(),
            &mut live,
        );
        assert!(matches!(
            result,
            Err(Error::Unsupported(Refusal::MergeEngine))
        ));
        assert_eq!(output, [usize::MAX]);
    }
    for fields in [&[][..], &[0][..], &[2][..], &[usize::MAX][..], &[0, 1][..]] {
        let (mut order, mut sort, mut output) = scratch(1);
        let options = Options {
            sequence: Sequence::UserFields {
                fields,
                direction: Direction::Ascending,
            },
            ..Options::default()
        };
        let result = deduplicate(
            Input {
                columns: &columns,
                rows: &row,
                options,
            },
            &mut order,
            &mut sort,
            &mut output,
            Limits::default(),
            &mut live,
        );
        assert!(matches!(
            result,
            Err(Error::Unsupported(
                Refusal::UserSequenceFields | Refusal::UserSequenceType
            ))
        ));
        assert_eq!(output, [usize::MAX]);
    }
    let null = [Value::String("payload"), Value::Null];
    let row = [Row {
        key: 1,
        internal_sequence: 10,
        kind: 3,
        values: &null,
    }];
    let (mut order, mut sort, mut output) = scratch(1);
    let options = Options {
        sequence: Sequence::UserFields {
            fields: &[1],
            direction: Direction::Ascending,
        },
        ignore_delete: true,
        ..Options::default()
    };
    let result = deduplicate(
        Input {
            columns: &columns,
            rows: &row,
            options,
        },
        &mut order,
        &mut sort,
        &mut output,
        Limits::default(),
        &mut live,
    );
    assert!(matches!(
        result,
        Err(Error::Unsupported(Refusal::UserSequenceNull))
    ));
    assert_eq!(output, [usize::MAX]);
    let (mut order, mut sort, mut output) = scratch(1);
    let result = deduplicate(
        Input {
            columns: &columns,
            rows: &row,
            options: Options {
                snapshot_ordering: true,
                ..Options::default()
            },
        },
        &mut order,
        &mut sort,
        &mut output,
        Limits::default(),
        &mut live,
    );
    assert!(matches!(
        result,
        Err(Error::Unsupported(Refusal::SnapshotOrdering))
    ));
}

#[test]
fn malformed_kind_arity_type_and_unsupported_columns_refuse_without_publishing() {
    let columns = columns();
    let values = [Value::Int(1), Value::String("value")];
    for kind in [i8::MIN, -1, 4, i8::MAX] {
        let row = [Row {
            key: 1,
            internal_sequence: 0,
            kind,
            values: &values,
        }];
        let (mut order, mut sort, mut output) = scratch(1);
        assert!(matches!(
            deduplicate(
                Input {
                    columns: &columns,
                    rows: &row,
                    options: Options::default()
                },
                &mut order,
                &mut sort,
                &mut output,
                Limits::default(),
                &mut live
            ),
            Err(Error::Invalid("row kind"))
        ));
        assert_eq!(output, [usize::MAX]);
    }
    for bad in [&values[..1], &[Value::Int(1), Value::Boolean(true)][..]] {
        let row = [Row {
            key: 1,
            internal_sequence: 0,
            kind: 0,
            values: bad,
        }];
        let (mut order, mut sort, mut output) = scratch(1);
        assert!(matches!(
            deduplicate(
                Input {
                    columns: &columns,
                    rows: &row,
                    options: Options::default()
                },
                &mut order,
                &mut sort,
                &mut output,
                Limits::default(),
                &mut live
            ),
            Err(Error::Invalid(_))
        ));
        assert_eq!(output, [usize::MAX]);
    }
    let unsupported = [Column {
        kind: Kind::Unsupported,
        nullable: true,
    }];
    let row = [Row {
        key: 1,
        internal_sequence: 0,
        kind: 0,
        values: &[Value::Null],
    }];
    let (mut order, mut sort, mut output) = scratch(1);
    assert!(matches!(
        deduplicate(
            Input {
                columns: &unsupported,
                rows: &row,
                options: Options::default()
            },
            &mut order,
            &mut sort,
            &mut output,
            Limits::default(),
            &mut live
        ),
        Err(Error::Unsupported(Refusal::ValueType))
    ));
}

#[test]
fn empty_single_and_every_uneven_sort_width_keep_exact_ascending_keys() {
    let columns = [Column {
        kind: Kind::Int,
        nullable: false,
    }];
    for n in 0..=65 {
        let values: Vec<_> = (0..n).rev().map(|key| [Value::Int(key)]).collect();
        let rows: Vec<_> = values
            .iter()
            .map(|value| {
                let Value::Int(key) = value[0] else {
                    unreachable!()
                };
                Row {
                    key,
                    internal_sequence: i64::MIN,
                    kind: 0,
                    values: value,
                }
            })
            .collect();
        let (mut order, mut sort, mut output) = scratch(rows.len());
        let merged = deduplicate(
            Input {
                columns: &columns,
                rows: &rows,
                options: Options::default(),
            },
            &mut order,
            &mut sort,
            &mut output,
            Limits::default(),
            &mut live,
        )
        .unwrap();
        let keys: Vec<_> = (0..merged.indices().len())
            .map(|index| merged.row(index).unwrap().key)
            .collect();
        assert_eq!(keys, (0..n).collect::<Vec<_>>());
        assert_eq!(merged.stats().logical_adds, rows.len());
    }
}

#[test]
fn exact_quote_buffers_and_work_accept_while_each_one_less_refuses_before_output() {
    let columns = columns();
    let values = [
        [Value::Int(2), Value::String("two")],
        [Value::Int(1), Value::String("one")],
    ];
    let rows = [
        Row {
            key: 2,
            internal_sequence: 0,
            kind: 0,
            values: &values[0],
        },
        Row {
            key: 1,
            internal_sequence: 1,
            kind: 0,
            values: &values[1],
        },
    ];
    let quote = storage_quote(2, Limits::default()).unwrap();
    let (mut order, mut sort, mut output) = scratch(2);
    let stats = deduplicate(
        Input {
            columns: &columns,
            rows: &rows,
            options: Options::default(),
        },
        &mut order,
        &mut sort,
        &mut output,
        Limits::default(),
        &mut live,
    )
    .unwrap()
    .stats();
    let exact = Limits {
        max_storage_bytes: quote.requested_storage_bytes,
        max_rows: 2,
        max_columns: 2,
        max_key_bytes: 8,
        max_work_steps: stats.charged_work_steps,
        ..Limits::default()
    };
    let (mut order, mut sort, mut output) = scratch(2);
    assert_eq!(
        deduplicate(
            Input {
                columns: &columns,
                rows: &rows,
                options: Options::default()
            },
            &mut order,
            &mut sort,
            &mut output,
            exact,
            &mut live
        )
        .unwrap()
        .indices(),
        [1, 0]
    );
    for mode in 0..6 {
        let (mut order, mut sort, mut output) = scratch(2);
        let mut limits = exact;
        if mode == 0 {
            limits.max_storage_bytes -= 1;
        }
        if mode == 1 {
            limits.max_work_steps -= 1;
        }
        if mode == 2 {
            limits.max_rows -= 1;
        }
        if mode == 3 {
            limits.max_key_bytes -= 1;
        }
        if mode == 4 {
            limits.max_columns -= 1;
        }
        let order = if mode == 5 {
            &mut order[..1]
        } else {
            &mut order[..]
        };
        let result = deduplicate(
            Input {
                columns: &columns,
                rows: &rows,
                options: Options::default(),
            },
            order,
            &mut sort,
            &mut output,
            limits,
            &mut live,
        );
        assert!(matches!(result, Err(Error::Limit(_))));
        assert_eq!(output, [usize::MAX; 2]);
    }
    for which in [0, 1] {
        let (mut order, mut sort, mut output) = scratch(2);
        let (sort, output) = if which == 0 {
            (&mut sort[..1], &mut output[..])
        } else {
            (&mut sort[..], &mut output[..1])
        };
        assert!(matches!(
            deduplicate(
                Input {
                    columns: &columns,
                    rows: &rows,
                    options: Options::default()
                },
                &mut order,
                sort,
                output,
                exact,
                &mut live
            ),
            Err(Error::Limit("index slots"))
        ));
        assert!(output.iter().all(|&index| index == usize::MAX));
    }
}

#[test]
fn every_byte_axis_has_an_exact_boundary_and_one_less_refusal() {
    let columns = columns();
    let values = [Value::Int(1), Value::String("éxyz")];
    let rows = [Row {
        key: 1,
        internal_sequence: 0,
        kind: 0,
        values: &values,
    }];
    let exact = Limits {
        max_string_bytes: 5,
        max_row_value_bytes: 9,
        max_total_value_bytes: 9,
        ..Limits::default()
    };
    let (mut order, mut sort, mut output) = scratch(1);
    assert_eq!(
        deduplicate(
            Input {
                columns: &columns,
                rows: &rows,
                options: Options::default()
            },
            &mut order,
            &mut sort,
            &mut output,
            exact,
            &mut live
        )
        .unwrap()
        .indices(),
        [0]
    );
    for mode in 0..3 {
        let mut limits = exact;
        if mode == 0 {
            limits.max_string_bytes -= 1;
        } else if mode == 1 {
            limits.max_row_value_bytes -= 1;
        } else {
            limits.max_total_value_bytes -= 1;
        }
        let (mut order, mut sort, mut output) = scratch(1);
        assert!(matches!(
            deduplicate(
                Input {
                    columns: &columns,
                    rows: &rows,
                    options: Options::default()
                },
                &mut order,
                &mut sort,
                &mut output,
                limits,
                &mut live
            ),
            Err(Error::Limit(_))
        ));
        assert_eq!(output, [usize::MAX]);
    }
    let rows = [rows[0], rows[0]];
    let (mut order, mut sort, mut output) = scratch(2);
    assert!(matches!(
        deduplicate(
            Input {
                columns: &columns,
                rows: &rows,
                options: Options::default()
            },
            &mut order,
            &mut sort,
            &mut output,
            Limits {
                max_total_value_bytes: 17,
                ..Limits::default()
            },
            &mut live
        ),
        Err(Error::Limit("total value bytes"))
    ));
}

#[test]
fn overflow_requests_and_every_widened_axis_refuse_without_allocator_requests() {
    use crate::partition::tests::measured;
    let (_, calls) = measured(|| {
        assert!(matches!(
            storage_quote(usize::MAX, Limits::default()),
            Err(Error::Limit("rows"))
        ));
    });
    assert_eq!(calls, 0);
    let hard = Limits::default();
    let widened = [
        Limits {
            max_rows: hard.max_rows + 1,
            ..hard
        },
        Limits {
            max_columns: hard.max_columns + 1,
            ..hard
        },
        Limits {
            max_string_bytes: hard.max_string_bytes + 1,
            ..hard
        },
        Limits {
            max_row_value_bytes: hard.max_row_value_bytes + 1,
            ..hard
        },
        Limits {
            max_total_value_bytes: hard.max_total_value_bytes + 1,
            ..hard
        },
        Limits {
            max_key_bytes: hard.max_key_bytes + 1,
            ..hard
        },
        Limits {
            max_storage_bytes: usize::MAX,
            ..hard
        },
        Limits {
            max_work_steps: u64::MAX,
            ..hard
        },
    ];
    for limits in widened {
        let (result, calls) = measured(|| storage_quote(0, limits));
        assert!(matches!(result, Err(Error::Invalid("limits"))));
        assert_eq!(calls, 0);
    }
}

#[test]
fn every_observed_checkpoint_preserves_original_interrupt_and_unchanged_output() {
    use crate::partition::tests::measured;
    let columns = columns();
    let values = [
        [Value::Int(3), Value::String("three")],
        [Value::Int(1), Value::String("one")],
        [Value::Int(2), Value::String("two")],
        [Value::Int(1), Value::String("one")],
    ];
    let rows = [
        Row {
            key: 3,
            internal_sequence: 1,
            kind: 0,
            values: &values[0],
        },
        Row {
            key: 1,
            internal_sequence: 1,
            kind: 0,
            values: &values[1],
        },
        Row {
            key: 2,
            internal_sequence: 1,
            kind: 0,
            values: &values[2],
        },
        Row {
            key: 1,
            internal_sequence: 1,
            kind: 2,
            values: &values[3],
        },
    ];
    let (mut order, mut sort, mut output) = scratch(4);
    let mut count = 0;
    deduplicate(
        Input {
            columns: &columns,
            rows: &rows,
            options: Options::default(),
        },
        &mut order,
        &mut sort,
        &mut output,
        Limits::default(),
        &mut || {
            count += 1;
            Ok::<_, &'static str>(())
        },
    )
    .unwrap();
    for stop in 0..count {
        let (mut order, mut sort, mut output) = scratch(4);
        let mut ordinal = 0;
        let mut checkpoint = || {
            let current = ordinal;
            ordinal += 1;
            if current == stop {
                Err("original merge stop")
            } else {
                Ok(())
            }
        };
        let (result, calls) = measured(|| {
            deduplicate(
                Input {
                    columns: &columns,
                    rows: &rows,
                    options: Options::default(),
                },
                &mut order,
                &mut sort,
                &mut output,
                Limits::default(),
                &mut checkpoint,
            )
        });
        assert!(matches!(
            result,
            Err(Error::Interrupted("original merge stop"))
        ));
        assert_eq!(output, [usize::MAX; 4], "checkpoint {stop}");
        assert_eq!(calls, 0, "checkpoint {stop}");
    }
}

#[test]
fn interrupted_owning_cause_is_the_same_object_and_no_data_or_error_allocation_is_hidden() {
    use crate::partition::tests::measured;
    let columns = columns();
    let values = [Value::Int(1), Value::String("value")];
    let rows = [Row {
        key: 1,
        internal_sequence: 0,
        kind: 0,
        values: &values,
    }];
    let (mut order, mut sort, mut output) = scratch(1);
    let original = Box::new(77u64);
    let pointer = &*original as *const u64;
    let mut cause = Some(original);
    let (result, calls) = measured(|| {
        deduplicate(
            Input {
                columns: &columns,
                rows: &rows,
                options: Options::default(),
            },
            &mut order,
            &mut sort,
            &mut output,
            Limits::default(),
            &mut || Err::<(), _>(cause.take().unwrap()),
        )
    });
    match result {
        Err(Error::Interrupted(original)) => {
            assert_eq!(&*original as *const u64, pointer);
            assert_eq!(*original, 77);
        }
        _ => panic!("original typed object lost"),
    };
    assert_eq!(calls, 0);
    assert_eq!(output, [usize::MAX]);
}

#[test]
fn success_and_late_ambiguity_use_zero_heap_and_publish_no_partial_prefix() {
    use crate::partition::tests::measured;
    let columns = columns();
    let first = [Value::Int(1), Value::String("first")];
    let a = [Value::Int(2), Value::String("A")];
    let b = [Value::Int(2), Value::String("B")];
    for ambiguous in [false, true] {
        let rows = [
            Row {
                key: 1,
                internal_sequence: 0,
                kind: 0,
                values: &first,
            },
            Row {
                key: 2,
                internal_sequence: 1,
                kind: 0,
                values: &a,
            },
            Row {
                key: 2,
                internal_sequence: 1,
                kind: 2,
                values: if ambiguous { &b } else { &a },
            },
        ];
        let (mut order, mut sort, mut output) = scratch(3);
        let (result, calls) = measured(|| {
            deduplicate(
                Input {
                    columns: &columns,
                    rows: &rows,
                    options: Options::default(),
                },
                &mut order,
                &mut sort,
                &mut output,
                Limits::default(),
                &mut live,
            )
        });
        assert_eq!(calls, 0);
        if ambiguous {
            assert!(matches!(
                result,
                Err(Error::Unsupported(Refusal::AmbiguousEqualSequence))
            ));
            assert_eq!(output, [usize::MAX; 3]);
        } else {
            assert_eq!(
                logical(&result.unwrap()),
                [(1, Some("first")), (2, Some("A"))]
            );
        }
    }
}

#[test]
fn complete_string_equality_is_charged_in_bytes_even_for_shared_long_prefixes() {
    let columns = columns();
    let short = "12345678";
    let long = "x".repeat(4096);
    let mut work = [0; 2];
    for (case, text) in [short, long.as_str()].into_iter().enumerate() {
        let values = [Value::Int(1), Value::String(text)];
        let rows = [
            Row {
                key: 1,
                internal_sequence: 0,
                kind: 0,
                values: &values,
            },
            Row {
                key: 1,
                internal_sequence: 0,
                kind: 2,
                values: &values,
            },
        ];
        let (mut order, mut sort, mut output) = scratch(2);
        work[case] = deduplicate(
            Input {
                columns: &columns,
                rows: &rows,
                options: Options::default(),
            },
            &mut order,
            &mut sort,
            &mut output,
            Limits::default(),
            &mut live,
        )
        .unwrap()
        .stats()
        .charged_work_steps;
    }
    // Two input strings plus both sides of the exact payload equality. This is
    // a lower-bound policy assertion, not a CPU or timing measurement.
    assert!(work[1] - work[0] >= 4 * (long.len() - short.len()) as u64);
}
