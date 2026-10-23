//! Preparation-profile probes use only the public prepare seam. Malformed
//! bytes never reach a test-side upstream materializer.
use super::*;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Default)]
struct Control {
    held: Rc<Cell<u64>>,
    reservations: usize,
    ceiling: u64,
    checkpoints: usize,
    fail_at: Option<usize>,
}
struct Permit {
    held: Rc<Cell<u64>>,
    bytes: u64,
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.held.set(self.held.get() - self.bytes);
    }
}
impl PhysicalControl for Control {
    type Error = &'static str;
    type Permit = Permit;
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        let ordinal = self.checkpoints;
        self.checkpoints += 1;
        if self.fail_at == Some(ordinal) {
            return Err("original preparation stop");
        }
        Ok(())
    }
    fn reserve(&mut self, bytes: u64) -> Result<Self::Permit, Self::Error> {
        if self.held.get() + bytes > self.ceiling {
            return Err("shared working ceiling");
        }
        self.reservations += 1;
        self.held.set(self.held.get() + bytes);
        Ok(Permit {
            held: self.held.clone(),
            bytes,
        })
    }
}
fn unsigned(mut n: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    loop {
        let low = (n & 127) as u8;
        n >>= 7;
        bytes.push(low | if n == 0 { 0 } else { 128 });
        if n == 0 {
            return bytes;
        }
    }
}
fn integer(n: i64) -> Vec<u8> {
    unsigned(((n as u64) << 1) ^ ((n >> 63) as u64))
}
fn text(value: &str) -> Vec<u8> {
    let mut v = unsigned(value.len() as u64);
    v.extend_from_slice(value.as_bytes());
    v
}
fn structure(fields: Vec<(i16, u8, Vec<u8>)>) -> Vec<u8> {
    let mut out = Vec::new();
    for (id, tag, value) in fields {
        out.push(tag);
        out.extend(integer(id as i64));
        out.extend(value);
    }
    out.push(0);
    out
}
fn list(values: Vec<Vec<u8>>) -> Vec<u8> {
    let mut out = if values.len() < 15 {
        vec![(values.len() as u8) << 4 | 12]
    } else {
        let mut h = vec![0xfc];
        h.extend(unsigned(values.len() as u64));
        h
    };
    for value in values {
        out.extend(value);
    }
    out
}
fn node(name: &str, physical: Option<i64>, rep: Option<i64>, children: Option<i64>) -> Vec<u8> {
    let mut fields = vec![(4, 8, text(name))];
    if let Some(n) = physical {
        fields.push((1, 5, integer(n)));
    }
    if let Some(n) = rep {
        fields.push((3, 5, integer(n)));
    }
    if let Some(n) = children {
        fields.push((5, 5, integer(n)));
    }
    structure(fields)
}
fn file(nodes: Vec<Vec<u8>>, extra: Vec<(i16, u8, Vec<u8>)>) -> Vec<u8> {
    file_with_data(nodes, extra, &[])
}
fn file_with_data(nodes: Vec<Vec<u8>>, extra: Vec<(i16, u8, Vec<u8>)>, data: &[u8]) -> Vec<u8> {
    let mut fields = vec![
        (1, 5, integer(1)),
        (2, 9, list(nodes)),
        (3, 6, integer(0)),
        (4, 9, list(vec![])),
    ];
    for field in extra {
        if let Some(existing) = fields.iter_mut().find(|existing| existing.0 == field.0) {
            *existing = field;
        } else {
            fields.push(field);
        }
    }
    let footer = structure(fields);
    let mut source = b"PAR1".to_vec();
    source.extend_from_slice(data);
    source.extend_from_slice(&footer);
    source.extend_from_slice(&(footer.len() as u32).to_le_bytes());
    source.extend_from_slice(b"PAR1");
    source
}
fn reject_before_metadata(source: &[u8], limits: PhysicalLimits) {
    let mut control = Control {
        ceiling: 128 * 1024 * 1024,
        ..Control::default()
    };
    assert!(prepare(source, limits, &mut control).is_err());
    assert!(
        control.reservations <= 1,
        "metadata construction was not admitted"
    );
    assert_eq!(control.held.get(), 0);
}

#[test]
fn strict_profile_refuses_unknown_crypto_and_external_constructor_instructions() {
    let root = || vec![node("schema", None, None, Some(0))];
    reject_before_metadata(
        &file(root(), vec![(100, 1, vec![])]),
        PhysicalLimits::default(),
    );
    // Known encryption presence is refused without parsing it into a tree.
    reject_before_metadata(
        &file(root(), vec![(8, 12, vec![0])]),
        PhysicalLimits::default(),
    );
    let column = structure(vec![(1, 8, text("../external.parquet"))]);
    let group = structure(vec![
        (1, 9, list(vec![column])),
        (2, 6, integer(0)),
        (3, 6, integer(0)),
    ]);
    reject_before_metadata(
        &file(
            vec![
                node("schema", None, None, Some(1)),
                node("x", Some(2), Some(0), None),
            ],
            vec![(4, 9, list(vec![group]))],
        ),
        PhysicalLimits::default(),
    );
}
#[test]
fn flattened_depth_children_orphans_repetition_and_alias_names_fail_before_metadata() {
    let cases = vec![
        vec![node("schema", None, None, Some(1))],
        vec![
            node("schema", None, None, Some(0)),
            node("x", Some(2), Some(0), None),
        ],
        vec![
            node("schema", None, None, Some(1)),
            node("x", Some(2), None, None),
        ],
        vec![
            node("schema", None, None, Some(1)),
            node("x", Some(2), Some(0), Some(1)),
            node("y", Some(2), Some(0), None),
        ],
        vec![
            node("schema", None, None, Some(2)),
            node("x", Some(2), Some(0), None),
            node("x", Some(2), Some(0), None),
        ],
    ];
    for nodes in cases {
        reject_before_metadata(&file(nodes, vec![]), PhysicalLimits::default());
    }
    // Wire nesting stays shallow: this attack uses only the flattened schema.
    let mut deep = vec![node("schema", None, None, Some(1))];
    for _ in 0..33 {
        deep.push(node("s", None, Some(1), Some(1)));
    }
    deep.push(node("leaf", Some(2), Some(0), None));
    reject_before_metadata(&file(deep, vec![]), PhysicalLimits::default());
}
#[test]
fn root_to_leaf_path_capacity_is_admitted_before_schema_descriptor_duplicates_names() {
    let source = file(
        vec![
            node("schema", None, None, Some(1)),
            node("group", None, Some(1), Some(1)),
            node("leaf", Some(2), Some(0), None),
        ],
        vec![],
    );
    let limits = PhysicalLimits {
        max_path_bytes: 9,
        max_path_slots: 2,
        ..PhysicalLimits::default()
    };
    let mut control = Control {
        ceiling: 128 * 1024 * 1024,
        ..Control::default()
    };
    let prepared = prepare(&source, limits, &mut control).unwrap();
    assert_eq!(prepared.schema().num_columns(), 1);
    assert_eq!(
        prepared.schema().column(0).path().parts(),
        &["group".to_owned(), "leaf".to_owned()]
    );
    drop(prepared);
    assert_eq!(control.held.get(), 0);
    reject_before_metadata(
        &source,
        PhysicalLimits {
            max_path_bytes: 8,
            ..limits
        },
    );
    reject_before_metadata(
        &source,
        PhysicalLimits {
            max_path_slots: 1,
            ..limits
        },
    );
}
#[test]
fn the_shared_ledger_can_refuse_before_the_first_collecting_allocation() {
    let source = file(vec![node("schema", None, None, Some(0))], vec![]);
    let mut control = Control::default();
    let error = prepare(&source, PhysicalLimits::default(), &mut control)
        .err()
        .unwrap();
    assert_eq!(error.into_interrupted(), Some("shared working ceiling"));
    assert_eq!(control.reservations, 0);
    assert_eq!(control.held.get(), 0);
}

// One declared Row Group/chunk drives all preparation validation loops. The
// single data byte is deliberately not a Page: prepare never reads rows, and
// this fixture is never handed to the checked batch visitor/reference reader.
fn one_chunk_source(name: &str) -> Vec<u8> {
    let metadata = structure(vec![
        (1, 5, integer(2)),
        (2, 9, vec![0x15, 0]), // one PLAIN encoding
        (3, 9, {
            let mut p = vec![0x18];
            p.extend(text(name));
            p
        }),
        (4, 5, integer(0)),
        (5, 6, integer(1)),
        (6, 6, integer(1)),
        (7, 6, integer(1)),
        (9, 6, integer(4)),
    ]);
    let chunk = structure(vec![(2, 6, integer(0)), (3, 12, metadata)]);
    let group = structure(vec![
        (1, 9, list(vec![chunk])),
        (2, 6, integer(1)),
        (3, 6, integer(1)),
    ]);
    file_with_data(
        vec![
            node("schema", None, None, Some(1)),
            node(name, Some(2), Some(0), None),
        ],
        vec![(3, 6, integer(1)), (4, 9, list(vec![group]))],
        &[0],
    )
}
fn is_work_error(error: &PhysicalError<&'static str>) -> bool {
    matches!(
        error,
        PhysicalError::Limit("preparation work")
            | PhysicalError::Footer(FooterError::Limit {
                axis: crate::FooterLimit::WorkSteps,
                ..
            })
    )
}
fn generous_control() -> Control {
    Control {
        ceiling: 128 * 1024 * 1024,
        ..Control::default()
    }
}
#[test]
fn preparation_zero_and_each_footer_pass_refuse_at_the_remaining_work_boundary() {
    let source = one_chunk_source("x");
    let mut control = generous_control();
    let limits = PhysicalLimits {
        max_work_steps: 0,
        ..PhysicalLimits::default()
    };
    let (result, allocations) = crate::adversarial::count_allocations(|| {
        prepare(&source, limits, &mut control).err().unwrap()
    });
    assert!(is_work_error(&result));
    assert_eq!(control.checkpoints, 1, "no footer traversal began");
    assert_eq!(control.reservations, 0);
    assert_eq!(allocations.calls, 0);
    assert_eq!(control.held.get(), 0);

    let mut control = generous_control();
    let limits = PhysicalLimits {
        max_work_steps: 1,
        ..limits
    };
    let error = prepare(&source, limits, &mut control).err().unwrap();
    assert!(matches!(
        error,
        PhysicalError::Footer(FooterError::Limit {
            axis: crate::FooterLimit::WorkSteps,
            offset: 0,
        })
    ));
    assert_eq!(control.reservations, 0, "first pass had no work allowance");

    let tail = source.len() - 8;
    let length = u32::from_le_bytes(source[tail..tail + 4].try_into().unwrap()) as usize;
    let stats = footer::physical_footer(&source[tail - length..tail], &limits.footer, None, || {
        Ok::<_, &'static str>(())
    })
    .unwrap();
    let mut control = generous_control();
    let limits = PhysicalLimits {
        max_work_steps: 1 + stats.work_steps + 4,
        ..limits
    };
    let error = prepare(&source, limits, &mut control).err().unwrap();
    assert!(matches!(
        error,
        PhysicalError::Footer(FooterError::Limit {
            axis: crate::FooterLimit::WorkSteps,
            offset: 0,
        })
    ));
    assert_eq!(
        control.reservations, 1,
        "second pass exhausted the shared remainder"
    );
    assert_eq!(control.held.get(), 0);
}
#[test]
fn preparation_work_is_cumulative_through_constructor_and_final_path_verification() {
    let source = one_chunk_source("x");
    let defaults = PhysicalLimits::default();
    let mut lower = 0;
    let mut upper = defaults.max_work_steps;
    // Determine the public seam's exact minimum for this deterministic recipe;
    // failures must all be the work axis, never a substituted syntax error.
    while lower < upper {
        let middle = lower + (upper - lower) / 2;
        let mut control = generous_control();
        match prepare(
            &source,
            PhysicalLimits {
                max_work_steps: middle,
                ..defaults
            },
            &mut control,
        ) {
            Ok(prepared) => {
                drop(prepared);
                upper = middle;
            }
            Err(error) => {
                assert!(is_work_error(&error), "{error}");
                lower = middle + 1;
            }
        }
        assert_eq!(control.held.get(), 0);
    }
    let exact = upper;
    let mut control = generous_control();
    let prepared = prepare(
        &source,
        PhysicalLimits {
            max_work_steps: exact,
            ..defaults
        },
        &mut control,
    )
    .unwrap();
    assert_eq!(prepared.schema().num_columns(), 1);
    assert_eq!(control.reservations, 2);
    drop(prepared);
    assert_eq!(control.held.get(), 0);
    let mut control = generous_control();
    let error = prepare(
        &source,
        PhysicalLimits {
            max_work_steps: exact - 1,
            ..defaults
        },
        &mut control,
    )
    .err()
    .unwrap();
    assert!(is_work_error(&error));
    assert_eq!(
        control.reservations, 2,
        "one smaller refuses final verification after construction"
    );
    assert_eq!(
        control.held.get(),
        0,
        "both capture and metadata permits drain on work refusal"
    );
}
#[test]
fn shared_work_checkpoints_preserve_the_original_error_and_drain_every_stage() {
    let source = one_chunk_source(&"x".repeat(1024));
    let mut complete = generous_control();
    let prepared = prepare(&source, PhysicalLimits::default(), &mut complete).unwrap();
    drop(prepared);
    assert_eq!(complete.held.get(), 0);
    assert!(
        complete.checkpoints > 10,
        "large known text exercises periodic work checks"
    );
    for ordinal in 0..complete.checkpoints {
        let mut control = Control {
            fail_at: Some(ordinal),
            ..generous_control()
        };
        let error = prepare(&source, PhysicalLimits::default(), &mut control)
            .err()
            .unwrap();
        assert_eq!(error.into_interrupted(), Some("original preparation stop"));
        assert_eq!(control.held.get(), 0, "checkpoint {ordinal}");
    }
}

#[test]
fn detached_footer_preparation_preserves_the_existing_work_and_resource_handoff() {
    let source = one_chunk_source("x");
    let limits = PhysicalLimits::default();
    let mut complete_control = generous_control();
    let complete = prepare(&source, limits, &mut complete_control).unwrap();
    let tail = source.len() - 8;
    let length = u32::from_le_bytes(source[tail..tail + 4].try_into().unwrap()) as usize;
    let start = tail - length;
    let footer = source[start..tail].to_vec();
    let location = FooterLocation {
        source_length: source.len() as u64,
        footer_start: start as u64,
    };
    let mut footer_control = generous_control();
    // Match the existing caller's fixed framing observation before delegation.
    footer_control.checkpoint().unwrap();
    limits.validate::<&str>().unwrap();
    let mut work = PreparationWork::new(limits.max_work_steps);
    work.charge(1, &mut footer_control).unwrap();
    let detached =
        prepare_metadata(&footer, location, limits, &mut work, 0, &mut footer_control).unwrap();
    assert_eq!(
        complete.schema(),
        detached.metadata.file_metadata().schema_descr()
    );
    assert_eq!(complete.metadata_allowance, detached.metadata_allowance);
    assert_eq!(complete_control.checkpoints, footer_control.checkpoints);
    assert_eq!(complete_control.reservations, footer_control.reservations);
    assert_eq!(complete_control.held.get(), footer_control.held.get());
    drop(detached);
    drop(complete);
    assert_eq!(complete_control.held.get(), 0);
    assert_eq!(footer_control.held.get(), 0);
}

#[test]
fn detached_footer_geometry_refuses_before_collecting_or_materializing() {
    let source = one_chunk_source("x");
    let tail = source.len() - 8;
    let length = u32::from_le_bytes(source[tail..tail + 4].try_into().unwrap()) as usize;
    let start = tail - length;
    let limits = PhysicalLimits::default();
    for location in [
        FooterLocation {
            source_length: source.len() as u64,
            footer_start: start as u64 + 1,
        },
        FooterLocation {
            source_length: 7,
            footer_start: 4,
        },
        FooterLocation {
            source_length: u64::MAX,
            footer_start: start as u64,
        },
    ] {
        let mut control = generous_control();
        let mut work = PreparationWork::new(limits.max_work_steps);
        assert!(
            prepare_metadata(
                &source[start..tail],
                location,
                limits,
                &mut work,
                0,
                &mut control
            )
            .is_err()
        );
        assert_eq!(control.reservations, 0);
        assert_eq!(control.checkpoints, 0);
        assert_eq!(work.used, 0);
        assert_eq!(control.held.get(), 0);
    }
}

#[test]
fn detached_footer_geometry_rejects_checked_arithmetic_failures_before_work() {
    let source = one_chunk_source("x");
    let tail = source.len() - 8;
    let length = u32::from_le_bytes(source[tail..tail + 4].try_into().unwrap()) as usize;
    let footer = &source[tail - length..tail];
    let limits = PhysicalLimits::default();
    for location in [
        FooterLocation {
            source_length: 7,
            footer_start: u64::MAX,
        },
        FooterLocation {
            source_length: 16,
            footer_start: u64::MAX,
        },
        FooterLocation {
            source_length: 7,
            footer_start: 4,
        },
    ] {
        let mut control = generous_control();
        let mut work = PreparationWork::new(limits.max_work_steps);
        let error = prepare_metadata(footer, location, limits, &mut work, 0, &mut control)
            .err()
            .expect("invalid footer arithmetic must refuse");
        assert!(matches!(error, PhysicalError::Invalid("footer interval")));
        assert_eq!(control.checkpoints, 0);
        assert_eq!(control.reservations, 0);
        assert_eq!(control.held.get(), 0);
        assert_eq!(work.used, 0);
    }
}
