use crate::*;
use std::string::ToString;

#[test]
fn absent_success_is_not_a_closed_file() {
    let logical = [4, 8, 7, 16, 0, 0];
    let checked =
        preflight_get_located_file_info(NnLogicalLength::check(6).unwrap(), &logical, 7).unwrap();
    let requirements = closed_shape_scratch(&checked).unwrap();
    assert_eq!(requirements.block_slots, 0);
    let result = observe_closed_file(checked, &mut [], &mut []).unwrap();
    assert!(matches!(result, LocatedFileShape::Absent));
}

fn bytes(source: &str) -> std::vec::Vec<u8> {
    source
        .split_whitespace()
        .map(|x| u8::from_str_radix(x, 16).unwrap())
        .collect()
}
#[test]
fn empty_closed_shape_accepts_false_last_complete() {
    let logical = bytes(include_str!("../fixtures/semantic-empty.hex"));
    let checked = preflight_get_located_file_info(
        NnLogicalLength::check(logical.len() as u32).unwrap(),
        &logical,
        7,
    )
    .unwrap();
    let shape = observe_closed_file(checked, &mut [], &mut []).unwrap();
    let LocatedFileShape::Closed(shape) = shape else {
        panic!("not closed");
    };
    let content = shape.content();
    assert_eq!(
        (
            content.file_id(),
            content.length(),
            content.modification_time(),
            content.block_count()
        ),
        (42, 0, 1, 0)
    );
}

#[test]
fn full_two_block_shape_has_ordered_content_not_a_third_tail_block() {
    let logical = bytes(include_str!("../fixtures/semantic-two-block.hex"));
    let checked = preflight_get_located_file_info(
        NnLogicalLength::check(logical.len() as u32).unwrap(),
        &logical,
        7,
    )
    .unwrap();
    let req = closed_shape_scratch(&checked).unwrap();
    assert_eq!(req.block_slots, 3); // two vector elements plus one independent tail copy
    let mut slots = [BlockShapeSlot::EMPTY; 3];
    let mut order = [0; 3];
    let LocatedFileShape::Closed(shape) =
        observe_closed_file(checked, &mut slots, &mut order).unwrap()
    else {
        panic!("absent")
    };
    let content = shape.content();
    assert_eq!(
        (
            content.file_id(),
            content.length(),
            content.modification_time(),
            content.block_count()
        ),
        (42, 10, 1, 2)
    );
    assert_eq!(
        content.block(0),
        Some(BlockContentView {
            pool_id: "BP",
            block_id: 1,
            generation_stamp: 1,
            offset: 0,
            length: 4
        })
    );
    assert_eq!(
        content.block(1),
        Some(BlockContentView {
            pool_id: "BP",
            block_id: 2,
            generation_stamp: 2,
            offset: 4,
            length: 6
        })
    );
    assert_eq!(content.block(2), None);
}

fn closed<'a, 'b>(
    logical: &'a [u8],
    slots: &'b mut [BlockShapeSlot],
    order: &'b mut [u16],
) -> ClosedFileShape<'a, 'b> {
    let checked = preflight_get_located_file_info(
        NnLogicalLength::check(logical.len() as u32).unwrap(),
        logical,
        7,
    )
    .unwrap();
    let LocatedFileShape::Closed(shape) = observe_closed_file(checked, slots, order).unwrap()
    else {
        panic!("absent")
    };
    shape
}
#[test]
fn equivalent_content_ignores_private_token_bytes() {
    let logical = bytes(include_str!("../fixtures/semantic-two-block.hex"));
    let mut changed = logical.clone();
    for i in 0..changed.len() - 6 {
        if &changed[i..i + 6] == b"public" {
            changed[i + 5] = b'x';
        }
    }
    let (mut a, mut b) = ([BlockShapeSlot::EMPTY; 3], [BlockShapeSlot::EMPTY; 3]);
    let (mut ao, mut bo) = ([0; 3], [0; 3]);
    let (a, b) = (
        closed(&logical, &mut a, &mut ao),
        closed(&changed, &mut b, &mut bo),
    );
    assert!(a.same_file_content(&b));
}

#[test]
fn private_access_borrows_input_and_preserves_replica_shape() {
    let logical = bytes(include_str!("../fixtures/semantic-two-block.hex"));
    let mut slots = [BlockShapeSlot::EMPTY; 3];
    let mut order = [0; 3];
    let shape = closed(&logical, &mut slots, &mut order);
    let access = shape.access(0).unwrap();
    let token = access.token();
    assert_eq!(
        (
            token.identifier(),
            token.password(),
            token.kind(),
            token.service()
        ),
        (&b"public"[..], &[0; 32][..], "HDFS_BLOCK_TOKEN", "")
    );
    let pointer = token.identifier().as_ptr() as usize;
    assert!(
        pointer >= logical.as_ptr() as usize
            && pointer + 6 <= logical.as_ptr() as usize + logical.len()
    );
    assert_eq!(access.replica_count(), 1);
    assert_eq!(
        access.replica(0),
        Some(ReplicaView {
            ip: "127.0.0.1",
            host: "localhost",
            uuid: "dn-1",
            transfer_port: 9866,
            cached: false,
            storage_type: Some(1),
            storage_id: Some("s-1")
        })
    );
    assert_eq!(access.replica(1), None);
    assert!(shape.access(2).is_none());
}

#[derive(Clone)]
enum V {
    N(u64),
    B(std::vec::Vec<u8>),
}
#[derive(Clone)]
struct M(std::vec::Vec<(u32, V)>);
fn vi(bytes: &[u8], p: &mut usize) -> u64 {
    let mut n = 0;
    let mut shift = 0;
    loop {
        let b = bytes[*p];
        *p += 1;
        n |= u64::from(b & 127) << shift;
        if b < 128 {
            return n;
        }
        shift += 7;
    }
}
fn enc(n: u64, out: &mut std::vec::Vec<u8>) {
    let mut n = n;
    while n >= 128 {
        out.push((n as u8 & 127) | 128);
        n >>= 7;
    }
    out.push(n as u8);
}
impl M {
    fn read(bytes: &[u8]) -> Self {
        let mut p = 0;
        let mut f = std::vec::Vec::new();
        while p < bytes.len() {
            let tag = vi(bytes, &mut p);
            let v = match tag & 7 {
                0 => V::N(vi(bytes, &mut p)),
                2 => {
                    let len = vi(bytes, &mut p) as usize;
                    let b = bytes[p..p + len].to_vec();
                    p += len;
                    V::B(b)
                }
                _ => panic!("fixture wire"),
            };
            f.push(((tag >> 3) as u32, v));
        }
        Self(f)
    }
    fn write(&self) -> std::vec::Vec<u8> {
        let mut out = std::vec::Vec::new();
        for (f, v) in &self.0 {
            match v {
                V::N(n) => {
                    enc(u64::from(*f) * 8, &mut out);
                    enc(*n, &mut out);
                }
                V::B(b) => {
                    enc(u64::from(*f) * 8 + 2, &mut out);
                    enc(b.len() as u64, &mut out);
                    out.extend(b);
                }
            }
        }
        out
    }
    fn set(&mut self, field: u32, value: V) {
        self.0.retain(|(f, _)| *f != field);
        self.0.push((field, value));
    }
    fn remove(&mut self, field: u32) {
        self.0.retain(|(f, _)| *f != field);
    }
    fn nested(&mut self, field: u32, ordinal: usize, edit: impl FnOnce(&mut Self)) {
        let value = &mut self
            .0
            .iter_mut()
            .filter(|(f, _)| *f == field)
            .nth(ordinal)
            .unwrap()
            .1;
        let V::B(b) = value else {
            panic!("fixture message")
        };
        let mut m = Self::read(b);
        edit(&mut m);
        *b = m.write();
    }
}
fn status_fixture(name: &str) -> M {
    let logical = match name {
        "empty" => bytes(include_str!("../fixtures/semantic-empty.hex")),
        _ => bytes(include_str!("../fixtures/semantic-two-block.hex")),
    };
    let mut p = 0;
    let h = vi(&logical, &mut p) as usize;
    p += h;
    let _body = vi(&logical, &mut p);
    assert_eq!(vi(&logical, &mut p), 10);
    let len = vi(&logical, &mut p) as usize;
    M::read(&logical[p..p + len])
}
fn wrap(status: &M) -> std::vec::Vec<u8> {
    let status = status.write();
    let body = M(std::vec![(1, V::B(status))]).write();
    let mut logical = std::vec![4, 8, 7, 16, 0];
    enc(body.len() as u64, &mut logical);
    logical.extend(body);
    logical
}
fn edited(edit: impl FnOnce(&mut M)) -> std::vec::Vec<u8> {
    let mut m = status_fixture("two");
    edit(&mut m);
    wrap(&m)
}
#[test]
fn protobuf_field_order_preserves_parallel_access_values() {
    let logical =
        edited(|status| status.nested(12, 0, |loc| loc.nested(2, 0, |block| block.0.reverse())));
    let mut slots = [BlockShapeSlot::EMPTY; 3];
    let mut order = [0; 3];
    let shape = closed(&logical, &mut slots, &mut order);
    assert_eq!(
        shape.access(0).unwrap().replica(0).unwrap().storage_type,
        Some(1)
    );
    assert_eq!(
        shape.access(0).unwrap().replica(0).unwrap().storage_id,
        Some("s-1")
    );
}

fn admission(logical: &[u8]) -> Result<(), ShapeError> {
    let checked = preflight_get_located_file_info(
        NnLogicalLength::check(logical.len() as u32).unwrap(),
        logical,
        7,
    )
    .unwrap();
    let req = closed_shape_scratch(&checked).unwrap();
    let mut slots = std::vec![BlockShapeSlot::EMPTY;req.block_slots];
    let mut order = std::vec![0;req.duplicate_order_slots];
    observe_closed_file(checked, &mut slots, &mut order).map(|_| ())
}
fn fails(logical: &[u8], kind: ShapeErrorKind) {
    let e = admission(logical).unwrap_err();
    assert_eq!(e.kind, kind, "{e}");
    assert!(!e.to_string().contains("public"));
}
fn block_edit(status: &mut M, ordinal: usize, edit: impl FnOnce(&mut M)) {
    status.nested(12, 0, |l| l.nested(2, ordinal, edit));
}
fn tail_edit(status: &mut M, edit: impl FnOnce(&mut M)) {
    status.nested(12, 0, |l| l.nested(4, 0, edit));
}

#[test]
fn exact_cohort_presence_flags_type_and_metadata_are_not_defaults() {
    for field in [10, 11, 18] {
        fails(&edited(|s| s.remove(field)), ShapeErrorKind::Presence);
    }
    for flags in [2, 4, 8, 16, u32::MAX as u64] {
        fails(
            &edited(|s| s.set(18, V::N(flags))),
            ShapeErrorKind::Unsupported,
        );
    }
    assert!(admission(&edited(|s| s.set(18, V::N(1)))).is_ok());
    for replication in [0, 32768, 65535] {
        fails(
            &edited(|s| s.set(10, V::N(replication))),
            ShapeErrorKind::Unsupported,
        );
    }
    for replication in [9, 32767] {
        assert!(admission(&edited(|s| s.set(10, V::N(replication)))).is_ok());
    }
    fails(&edited(|s| s.set(11, V::N(0))), ShapeErrorKind::Unsupported);
    fails(&edited(|s| s.set(13, V::N(0))), ShapeErrorKind::Identity);
    fails(
        &edited(|s| s.set(9, V::B(std::vec![]))),
        ShapeErrorKind::Unsupported,
    );
    for file_type in [1, 3] {
        fails(
            &edited(|s| s.set(1, V::N(file_type))),
            ShapeErrorKind::Unsupported,
        );
    }
    fails(
        &edited(|s| s.nested(12, 0, |l| l.set(3, V::N(1)))),
        ShapeErrorKind::Unsupported,
    );
}
#[test]
fn empty_shape_refuses_invented_blocks_or_tail() {
    let mut status = status_fixture("two");
    status.set(3, V::N(0));
    status.nested(12, 0, |l| l.set(1, V::N(0)));
    fails(&wrap(&status), ShapeErrorKind::Coverage);
    status.nested(12, 0, |l| l.remove(2));
    fails(&wrap(&status), ShapeErrorKind::Coverage);
    status.nested(12, 0, |l| l.remove(4));
    assert!(admission(&wrap(&status)).is_ok());
}
#[test]
fn nonempty_requires_complete_tail_and_exact_coverage() {
    fails(
        &edited(|s| s.nested(12, 0, |l| l.remove(4))),
        ShapeErrorKind::Presence,
    );
    fails(
        &edited(|s| s.nested(12, 0, |l| l.set(5, V::N(0)))),
        ShapeErrorKind::Coverage,
    );
    fails(
        &edited(|s| tail_edit(s, |b| b.nested(1, 0, |e| e.set(3, V::N(3))))),
        ShapeErrorKind::Coverage,
    );
    for offset in [1, 3, 5] {
        fails(
            &edited(|s| block_edit(s, 1, |b| b.set(2, V::N(offset)))),
            ShapeErrorKind::Coverage,
        );
    }
    fails(&edited(|s| s.set(3, V::N(9))), ShapeErrorKind::Coverage);
    fails(
        &edited(|s| {
            s.set(3, V::N(11));
            s.nested(12, 0, |l| l.set(1, V::N(11)));
        }),
        ShapeErrorKind::Coverage,
    );
    fails(
        &edited(|s| block_edit(s, 0, |b| b.nested(1, 0, |e| e.set(4, V::N(0))))),
        ShapeErrorKind::Coverage,
    );
    fails(
        &edited(|s| {
            block_edit(s, 1, |b| b.nested(1, 0, |e| e.set(2, V::N(1))));
            tail_edit(s, |b| b.nested(1, 0, |e| e.set(2, V::N(1))));
        }),
        ShapeErrorKind::Identity,
    );
    fails(
        &edited(|s| {
            s.nested(12, 0, |l| {
                let pos: std::vec::Vec<_> =
                    l.0.iter()
                        .enumerate()
                        .filter(|(_, (f, _))| *f == 2)
                        .map(|(i, _)| i)
                        .collect();
                l.0.swap(pos[0], pos[1]);
            })
        }),
        ShapeErrorKind::Coverage,
    );
}
#[test]
fn arithmetic_and_opaque_high_bit_block_identity_are_checked_separately() {
    let max = i64::MAX as u64;
    fails(
        &edited(|s| {
            s.set(3, V::N(max));
            s.nested(12, 0, |l| l.set(1, V::N(max)));
            block_edit(s, 0, |b| b.nested(1, 0, |e| e.set(4, V::N(max))));
            block_edit(s, 1, |b| b.set(2, V::N(max)));
        }),
        ShapeErrorKind::Coverage,
    );
    for field in [2, 3] {
        fails(
            &edited(|s| block_edit(s, 0, |b| b.nested(1, 0, |e| e.set(field, V::N(0))))),
            ShapeErrorKind::Identity,
        );
    }
    let logical = edited(|s| {
        block_edit(s, 0, |b| {
            b.nested(1, 0, |e| {
                e.set(2, V::N(0x8000_0000_0000_0001));
                e.set(3, V::N(u64::MAX));
            })
        })
    });
    let mut slots = [BlockShapeSlot::EMPTY; 3];
    let mut order = [0; 3];
    let shape = closed(&logical, &mut slots, &mut order);
    assert_eq!(
        (
            shape.content().block(0).unwrap().block_id,
            shape.content().block(0).unwrap().generation_stamp
        ),
        (0x8000_0000_0000_0001, u64::MAX)
    );
}
#[test]
fn private_access_shape_refuses_malformed_arrays_tokens_and_replicas() {
    for len in [0, 31, 33] {
        fails(
            &edited(|s| {
                block_edit(s, 0, |b| {
                    b.nested(5, 0, |t| t.set(2, V::B(std::vec![0;len])))
                })
            }),
            ShapeErrorKind::Access,
        );
    }
    fails(
        &edited(|s| block_edit(s, 0, |b| b.nested(5, 0, |t| t.set(1, V::B(std::vec![]))))),
        ShapeErrorKind::Access,
    );
    fails(
        &edited(|s| {
            block_edit(s, 0, |b| {
                b.nested(5, 0, |t| t.set(3, V::B(b"OTHER".to_vec())))
            })
        }),
        ShapeErrorKind::Access,
    );
    fails(
        &edited(|s| block_edit(s, 0, |b| b.set(4, V::N(1)))),
        ShapeErrorKind::Access,
    );
    fails(
        &edited(|s| block_edit(s, 0, |b| b.remove(3))),
        ShapeErrorKind::Access,
    );
    fails(
        &edited(|s| block_edit(s, 0, |b| b.remove(6))),
        ShapeErrorKind::Access,
    );
    fails(
        &edited(|s| block_edit(s, 0, |b| b.set(7, V::N(5)))),
        ShapeErrorKind::Unsupported,
    );
    for field in [1, 2, 3] {
        fails(
            &edited(|s| {
                block_edit(s, 0, |b| {
                    b.nested(3, 0, |n| {
                        n.nested(1, 0, |id| id.set(field, V::B(std::vec![])))
                    })
                })
            }),
            ShapeErrorKind::Access,
        );
    }
    fails(
        &edited(|s| {
            block_edit(s, 0, |b| {
                b.nested(3, 0, |n| n.nested(1, 0, |id| id.set(4, V::N(0))))
            })
        }),
        ShapeErrorKind::Access,
    );
    fails(
        &edited(|s| {
            block_edit(s, 0, |b| {
                let duplicate = b.0.iter().find(|(f, _)| *f == 3).unwrap().clone();
                b.0.push(duplicate);
                b.0.push((6, V::N(0)));
                b.0.push((7, V::N(1)));
                b.0.push((8, V::B(b"s-2".to_vec())));
            })
        }),
        ShapeErrorKind::Access,
    );
}
#[test]
fn absent_optional_storage_is_preserved_and_partial_arrays_are_refused() {
    let logical = edited(|s| {
        block_edit(s, 0, |b| {
            b.remove(7);
            b.remove(8);
        })
    });
    let mut slots = [BlockShapeSlot::EMPTY; 3];
    let mut order = [0; 3];
    let shape = closed(&logical, &mut slots, &mut order);
    let access = shape.access(0).unwrap();
    let replica = access.replica(0).unwrap();
    assert_eq!((replica.storage_type, replica.storage_id), (None, None));
    let partial = edited(|s| {
        block_edit(s, 0, |b| {
            let mut duplicate = b.0.iter().find(|(f, _)| *f == 3).unwrap().clone();
            let V::B(n) = &mut duplicate.1 else {
                panic!("node")
            };
            let mut nmsg = M::read(n);
            nmsg.nested(1, 0, |id| id.set(3, V::B(b"dn-2".to_vec())));
            *n = nmsg.write();
            b.0.push(duplicate);
            b.0.push((6, V::N(1)));
        })
    });
    fails(&partial, ShapeErrorKind::Access);
}
#[test]
fn content_changes_and_access_only_changes_have_distinct_comparison() {
    let original = wrap(&status_fixture("two"));
    for change in [0, 1, 2, 3, 4] {
        let changed = edited(|s| match change {
            0 => s.set(13, V::N(43)),
            1 => s.set(7, V::N(2)),
            2 => {
                s.set(3, V::N(11));
                s.nested(12, 0, |l| l.set(1, V::N(11)));
                block_edit(s, 1, |b| b.nested(1, 0, |e| e.set(4, V::N(7))));
                tail_edit(s, |b| b.nested(1, 0, |e| e.set(4, V::N(7))));
            }
            3 => {
                block_edit(s, 0, |b| b.nested(1, 0, |e| e.set(2, V::N(3))));
            }
            _ => block_edit(s, 0, |b| b.nested(1, 0, |e| e.set(3, V::N(3)))),
        });
        let (mut a, mut b) = ([BlockShapeSlot::EMPTY; 3], [BlockShapeSlot::EMPTY; 3]);
        let (mut ao, mut bo) = ([0; 3], [0; 3]);
        assert!(
            !closed(&original, &mut a, &mut ao)
                .same_file_content(&closed(&changed, &mut b, &mut bo))
        );
    }
    let changed = edited(|s| {
        s.set(8, V::N(20));
        s.set(5, V::B(b"different-owner".to_vec()));
        s.set(10, V::N(9));
        block_edit(s, 0, |b| {
            b.set(6, V::B(std::vec![1]));
            b.set(8, V::B(b"different-storage".to_vec()));
        });
    });
    let (mut a, mut b) = ([BlockShapeSlot::EMPTY; 3], [BlockShapeSlot::EMPTY; 3]);
    let (mut ao, mut bo) = ([0; 3], [0; 3]);
    assert!(
        closed(&original, &mut a, &mut ao).same_file_content(&closed(&changed, &mut b, &mut bo))
    );
}
#[test]
fn caller_scratch_capacity_is_admitted_before_mutation_and_uses_actual_layout() {
    let logical = bytes(include_str!("../fixtures/semantic-two-block.hex"));
    let checked = preflight_get_located_file_info(
        NnLogicalLength::check(logical.len() as u32).unwrap(),
        &logical,
        7,
    )
    .unwrap();
    let req = closed_shape_scratch(&checked).unwrap();
    std::println!(
        "shape layout: slot={} align={} order={} align={} three-slot-total={}",
        core::mem::size_of::<BlockShapeSlot>(),
        req.block_slot_alignment,
        core::mem::size_of::<u16>(),
        req.duplicate_order_alignment,
        req.scratch_bytes
    );
    let mut slots = [BlockShapeSlot::EMPTY; 3];
    let mut order = [0xeeee; 5];
    let result = observe_closed_file(checked, &mut slots[..2], &mut order);
    assert!(matches!(
        result,
        Err(ShapeError {
            kind: ShapeErrorKind::Capacity,
            ..
        })
    ));
    assert_eq!(order, [0xeeee; 5]);
    let checked = preflight_get_located_file_info(
        NnLogicalLength::check(logical.len() as u32).unwrap(),
        &logical,
        7,
    )
    .unwrap();
    assert!(matches!(
        observe_closed_file(checked, &mut slots, &mut order[..2]),
        Err(ShapeError {
            kind: ShapeErrorKind::Capacity,
            ..
        })
    ));
    let _shape = closed(&logical, &mut slots, &mut order[..3]);
    assert_eq!(&order[3..], &[0xeeee; 2]);
}
#[test]
fn conservative_wire_occurrence_cap_includes_the_required_tail_copy() {
    fn many(n: usize) -> std::vec::Vec<u8> {
        let mut s = status_fixture("two");
        s.set(3, V::N(n as u64));
        s.nested(12, 0, |l| {
            let template = match &l.0.iter().find(|(f, _)| *f == 2).unwrap().1 {
                V::B(b) => M::read(b),
                _ => panic!("block"),
            };
            l.remove(2);
            l.remove(4);
            l.set(1, V::N(n as u64));
            let mut tail = None;
            for i in 0..n {
                let mut block = template.clone();
                block.set(2, V::N(i as u64));
                block.nested(1, 0, |e| {
                    e.set(2, V::N(i as u64 + 1));
                    e.set(4, V::N(1));
                });
                let b = block.write();
                tail = Some(b.clone());
                l.0.push((2, V::B(b)));
            }
            l.0.push((4, V::B(tail.unwrap())));
        });
        wrap(&s)
    }
    let max = many(4095);
    assert!(admission(&max).is_ok());
    let over = many(4096);
    let result = preflight_get_located_file_info(
        NnLogicalLength::check(over.len() as u32).unwrap(),
        &over,
        7,
    );
    assert!(matches!(
        result,
        Err(WireError {
            kind: WireErrorKind::Limit,
            message: "block occurrences",
            ..
        })
    ));
}

#[test]
fn valid_replica_order_changes_preserve_content_and_per_replica_access() {
    let original = wrap(&status_fixture("two"));
    let logical = edited(|s| {
        block_edit(s, 0, |b| {
            let mut node = b.0.iter().find(|(f, _)| *f == 3).unwrap().clone();
            let V::B(n) = &mut node.1 else { panic!("node") };
            let mut nm = M::read(n);
            nm.nested(1, 0, |id| {
                id.set(3, V::B(b"dn-2".to_vec()));
                id.set(1, V::B(b"127.0.0.2".to_vec()));
            });
            *n = nm.write();
            b.0.insert(0, node);
            b.set(6, V::B(std::vec![1, 0]));
            b.remove(7);
            b.0.push((7, V::B(std::vec![2, 1])));
            b.remove(8);
            b.0.push((8, V::B(b"s-2".to_vec())));
            b.0.push((8, V::B(b"s-1".to_vec())));
        })
    });
    let (mut a, mut b) = ([BlockShapeSlot::EMPTY; 3], [BlockShapeSlot::EMPTY; 3]);
    let (mut ao, mut bo) = ([0; 3], [0; 3]);
    let a = closed(&original, &mut a, &mut ao);
    let b = closed(&logical, &mut b, &mut bo);
    assert!(a.same_file_content(&b));
    let access = b.access(0).unwrap();
    assert_eq!(access.replica_count(), 2);
    assert_eq!(
        access.replica(0),
        Some(ReplicaView {
            ip: "127.0.0.2",
            host: "localhost",
            uuid: "dn-2",
            transfer_port: 9866,
            cached: true,
            storage_type: Some(2),
            storage_id: Some("s-2")
        })
    );
    assert_eq!(access.replica(1).unwrap().uuid, "dn-1");
}
#[test]
fn duplicate_identity_uses_pool_and_id_but_never_generation_as_a_discriminator() {
    let logical = edited(|s| {
        block_edit(s, 1, |b| {
            b.nested(1, 0, |e| {
                e.set(1, V::B(b"BP-other".to_vec()));
                e.set(2, V::N(1));
            })
        });
        tail_edit(s, |b| {
            b.nested(1, 0, |e| {
                e.set(1, V::B(b"BP-other".to_vec()));
                e.set(2, V::N(1));
            })
        });
    });
    assert!(admission(&logical).is_ok());
}

#[test]
fn detached_empty_content_uses_no_destination_elements() {
    let logical = bytes(include_str!("../fixtures/semantic-empty.hex"));
    let shape = closed(&logical, &mut [], &mut []);
    let plan = plan_content_copy(&shape).unwrap();
    assert_eq!(
        (
            plan.requirements().block_slots,
            plan.requirements().pool_bytes
        ),
        (0, 0)
    );
    let witness = plan.copy_into(&mut [], &mut []).unwrap();
    assert_eq!(
        (
            witness.file_id(),
            witness.length(),
            witness.modification_time(),
            witness.block_count()
        ),
        (42, 0, 1, 0)
    );
    assert_eq!(witness.block(0), None);
}

#[test]
fn detached_two_block_content_preserves_literal_complete_identity() {
    let logical = bytes(include_str!("../fixtures/semantic-two-block.hex"));
    let mut scratch = [BlockShapeSlot::EMPTY; 3];
    let mut order = [0; 3];
    let shape = closed(&logical, &mut scratch, &mut order);
    let plan = plan_content_copy(&shape).unwrap();
    let req = plan.requirements();
    assert_eq!((req.block_slots, req.pool_bytes), (2, 4));
    let mut blocks = [ContentBlockSlot::EMPTY; 2];
    let mut pools = [0; 4];
    let witness = plan.copy_into(&mut blocks, &mut pools).unwrap();
    assert_eq!(
        (
            witness.file_id(),
            witness.length(),
            witness.modification_time(),
            witness.block_count()
        ),
        (42, 10, 1, 2)
    );
    assert_eq!(
        witness.block(0),
        Some(BlockContentView {
            pool_id: "BP",
            block_id: 1,
            generation_stamp: 1,
            offset: 0,
            length: 4
        })
    );
    assert_eq!(
        witness.block(1),
        Some(BlockContentView {
            pool_id: "BP",
            block_id: 2,
            generation_stamp: 2,
            offset: 4,
            length: 6
        })
    );
    assert_eq!(witness.block(2), None);
}

#[test]
fn detached_comparison_ignores_fresh_private_access_and_uses_content_values() {
    let logical = bytes(include_str!("../fixtures/semantic-two-block.hex"));
    let changed = edited(|s| {
        s.set(5, V::B(b"another-owner".to_vec()));
        s.set(8, V::N(900));
        s.set(10, V::N(9));
        block_edit(s, 0, |b| {
            b.nested(5, 0, |t| {
                t.set(1, V::B(b"new-public-dummy".to_vec()));
                t.set(2, V::B(std::vec![9;32]));
            });
            b.nested(3, 0, |n| {
                n.nested(1, 0, |id| {
                    id.set(1, V::B(b"127.0.0.2".to_vec()));
                    id.set(2, V::B(b"another-host".to_vec()));
                    id.set(3, V::B(b"dn-2".to_vec()));
                })
            });
            b.set(6, V::B(std::vec![1]));
            b.set(7, V::N(2));
            b.set(8, V::B(b"another-storage".to_vec()));
        });
    });
    let (mut a, mut b) = ([BlockShapeSlot::EMPTY; 3], [BlockShapeSlot::EMPTY; 3]);
    let (mut ao, mut bo) = ([0; 3], [0; 3]);
    let original = closed(&logical, &mut a, &mut ao);
    let fresh = closed(&changed, &mut b, &mut bo);
    let (mut destination, mut pools) = ([ContentBlockSlot::EMPTY; 2], [0; 4]);
    let witness = plan_content_copy(&original)
        .unwrap()
        .copy_into(&mut destination, &mut pools)
        .unwrap();
    assert!(witness.same_file_content(&fresh));
    let (mut second_destination, mut second_pools) = ([ContentBlockSlot::EMPTY; 2], [0; 4]);
    let other = plan_content_copy(&fresh)
        .unwrap()
        .copy_into(&mut second_destination, &mut second_pools)
        .unwrap();
    assert!(witness.same_stored_content(&other));
}

#[test]
fn detached_copy_survives_original_wire_and_scratch_reuse_and_release() {
    let mut destination = [ContentBlockSlot::EMPTY; 2];
    let mut pools = [0; 4];
    let witness = {
        let mut logical = bytes(include_str!("../fixtures/semantic-two-block.hex"));
        let mut scratch = std::vec![BlockShapeSlot::EMPTY; 3];
        let mut order = std::vec![0; 3];
        let shape = closed(&logical, &mut scratch, &mut order);
        let witness = plan_content_copy(&shape)
            .unwrap()
            .copy_into(&mut destination, &mut pools)
            .unwrap();
        // The shape's borrow ends here; all original storage is really overwritten
        // and freed before the retained copied content is first read.
        logical.fill(0xa5);
        scratch.fill(BlockShapeSlot::EMPTY);
        order.fill(0xffff);
        drop(logical);
        drop(scratch);
        drop(order);
        witness
    };
    assert_eq!(witness.file_id(), 42);
    assert_eq!(
        witness.block(1),
        Some(BlockContentView {
            pool_id: "BP",
            block_id: 2,
            generation_stamp: 2,
            offset: 4,
            length: 6
        })
    );
}

#[test]
fn detached_destination_shortage_changes_neither_slots_nor_arena() {
    let logical = bytes(include_str!("../fixtures/semantic-two-block.hex"));
    let (mut scratch, mut order) = ([BlockShapeSlot::EMPTY; 3], [0; 3]);
    let shape = closed(&logical, &mut scratch, &mut order);
    let mut blocks = [ContentBlockSlot::EMPTY; 4];
    let before_blocks = blocks;
    let mut pools = [0xee; 12];
    let before_pools = pools;
    for (block_len, pool_len) in [(1, 12), (4, 3), (0, 0)] {
        let result = plan_content_copy(&shape)
            .unwrap()
            .copy_into(&mut blocks[..block_len], &mut pools[..pool_len]);
        assert!(matches!(
            result,
            Err(ContentCopyError {
                kind: ContentCopyErrorKind::Capacity,
                message: "caller content storage"
            })
        ));
        assert!(blocks == before_blocks);
        assert_eq!(pools, before_pools);
    }
}

#[test]
fn detached_copy_touches_only_used_prefixes_of_exclusive_subset_destinations() {
    let logical = bytes(include_str!("../fixtures/semantic-two-block.hex"));
    let (mut scratch, mut order) = ([BlockShapeSlot::EMPTY; 3], [0; 3]);
    let shape = closed(&logical, &mut scratch, &mut order);
    let mut blocks = [ContentBlockSlot::EMPTY; 5];
    let mut pools = [0xee; 12];
    {
        let witness = plan_content_copy(&shape)
            .unwrap()
            .copy_into(&mut blocks[1..4], &mut pools[3..10])
            .unwrap();
        assert_eq!(witness.block_count(), 2);
        assert_eq!(witness.block(1).unwrap().pool_id, "BP");
    }
    assert!(blocks[0] == ContentBlockSlot::EMPTY);
    assert!(
        blocks[3..]
            .iter()
            .all(|slot| *slot == ContentBlockSlot::EMPTY)
    );
    assert_eq!(&pools[..3], &[0xee; 3]);
    assert_eq!(&pools[3..7], b"BPBP");
    assert_eq!(&pools[7..], &[0xee; 5]);
    // The exclusive borrow ends with the witness; the same storage is reusable.
    pools.fill(0xcc);
    let witness = plan_content_copy(&shape)
        .unwrap()
        .copy_into(&mut blocks[..2], &mut pools[..4])
        .unwrap();
    assert_eq!(witness.block(0).unwrap().length, 4);
}

fn content_variant(change: usize) -> std::vec::Vec<u8> {
    edited(|s| match change {
        0 => s.set(13, V::N(43)),
        1 => s.set(7, V::N(2)),
        2 => {
            s.set(3, V::N(11));
            s.nested(12, 0, |l| l.set(1, V::N(11)));
            block_edit(s, 1, |b| b.nested(1, 0, |e| e.set(4, V::N(7))));
            tail_edit(s, |b| b.nested(1, 0, |e| e.set(4, V::N(7))));
        }
        3 => block_edit(s, 0, |b| {
            b.nested(1, 0, |e| e.set(1, V::B(b"BP-other".to_vec())))
        }),
        4 => block_edit(s, 0, |b| b.nested(1, 0, |e| e.set(2, V::N(3)))),
        5 => block_edit(s, 0, |b| b.nested(1, 0, |e| e.set(3, V::N(3)))),
        6 => {
            block_edit(s, 0, |b| b.nested(1, 0, |e| e.set(4, V::N(5))));
            block_edit(s, 1, |b| {
                b.set(2, V::N(5));
                b.nested(1, 0, |e| e.set(4, V::N(5)));
            });
            tail_edit(s, |b| {
                b.set(2, V::N(5));
                b.nested(1, 0, |e| e.set(4, V::N(5)));
            });
        }
        7 => {
            block_edit(s, 0, |b| {
                b.nested(1, 0, |e| {
                    e.set(2, V::N(2));
                    e.set(3, V::N(2));
                })
            });
            block_edit(s, 1, |b| {
                b.nested(1, 0, |e| {
                    e.set(2, V::N(1));
                    e.set(3, V::N(1));
                })
            });
            tail_edit(s, |b| {
                b.nested(1, 0, |e| {
                    e.set(2, V::N(1));
                    e.set(3, V::N(1));
                })
            });
        }
        8 => s.nested(12, 0, |l| {
            let V::B(b) = &l.0.iter().find(|(f, _)| *f == 2).unwrap().1 else {
                panic!("block")
            };
            let mut only = M::read(b);
            only.nested(1, 0, |e| e.set(4, V::N(10)));
            let only = only.write();
            l.remove(2);
            l.remove(4);
            l.0.push((2, V::B(only.clone())));
            l.0.push((4, V::B(only)));
        }),
        _ => panic!("fixture variant"),
    })
}

#[test]
fn detached_original_remains_baseline_after_every_selected_content_mismatch() {
    let logical = bytes(include_str!("../fixtures/semantic-two-block.hex"));
    let (mut scratch, mut order) = ([BlockShapeSlot::EMPTY; 3], [0; 3]);
    let original = closed(&logical, &mut scratch, &mut order);
    let (mut destination, mut pools) = ([ContentBlockSlot::EMPTY; 2], [0; 4]);
    let witness = plan_content_copy(&original)
        .unwrap()
        .copy_into(&mut destination, &mut pools)
        .unwrap();
    for change in 0..9 {
        let changed = content_variant(change);
        let (mut changed_scratch, mut changed_order) = ([BlockShapeSlot::EMPTY; 3], [0; 3]);
        let fresh = closed(&changed, &mut changed_scratch, &mut changed_order);
        assert!(!witness.same_file_content(&fresh), "variant {change}");
        let req = plan_content_copy(&fresh).unwrap().requirements();
        let mut destination = std::vec![ContentBlockSlot::EMPTY; req.block_slots];
        let mut pools = std::vec![0;req.pool_bytes];
        let other = plan_content_copy(&fresh)
            .unwrap()
            .copy_into(&mut destination, &mut pools)
            .unwrap();
        assert!(
            !witness.same_stored_content(&other),
            "stored variant {change}"
        );
        assert!(witness.same_file_content(&original));
        assert_eq!(witness.block(1).unwrap().offset, 4);
    }
}

#[test]
fn detached_copy_preserves_opaque_high_bits_and_exact_utf8_pool_bytes() {
    let logical = edited(|s| {
        block_edit(s, 0, |b| {
            b.nested(1, 0, |e| {
                e.set(1, V::B("池".as_bytes().to_vec()));
                e.set(2, V::N(0x8000_0000_0000_0001));
                e.set(3, V::N(u64::MAX));
            })
        })
    });
    let (mut scratch, mut order) = ([BlockShapeSlot::EMPTY; 3], [0; 3]);
    let shape = closed(&logical, &mut scratch, &mut order);
    let plan = plan_content_copy(&shape).unwrap();
    assert_eq!(plan.requirements().pool_bytes, 5);
    let (mut destination, mut pools) = ([ContentBlockSlot::EMPTY; 2], [0; 5]);
    let witness = plan.copy_into(&mut destination, &mut pools).unwrap();
    assert_eq!(
        witness.block(0),
        Some(BlockContentView {
            pool_id: "池",
            block_id: 0x8000_0000_0000_0001,
            generation_stamp: u64::MAX,
            offset: 0,
            length: 4
        })
    );
    assert!(witness.same_file_content(&shape));
}

fn many_detached_blocks(n: usize) -> std::vec::Vec<u8> {
    let mut s = status_fixture("two");
    s.set(3, V::N(n as u64));
    s.nested(12, 0, |l| {
        let V::B(b) = &l.0.iter().find(|(f, _)| *f == 2).unwrap().1 else {
            panic!("block")
        };
        let template = M::read(b);
        l.remove(2);
        l.remove(4);
        l.set(1, V::N(n as u64));
        let mut tail = None;
        for i in 0..n {
            let mut block = template.clone();
            block.set(2, V::N(i as u64));
            block.nested(1, 0, |e| {
                e.set(2, V::N(i as u64 + 1));
                e.set(4, V::N(1));
            });
            let block = block.write();
            tail = Some(block.clone());
            l.0.push((2, V::B(block)));
        }
        l.0.push((4, V::B(tail.unwrap())));
    });
    wrap(&s)
}

#[test]
fn detached_maximum_main_vector_is_copied_without_the_redundant_tail() {
    let logical = many_detached_blocks(4095);
    let mut scratch = std::vec![BlockShapeSlot::EMPTY;4096];
    let mut order = std::vec![0;4096];
    let shape = closed(&logical, &mut scratch, &mut order);
    let plan = plan_content_copy(&shape).unwrap();
    let req = plan.requirements();
    assert_eq!((req.block_slots, req.pool_bytes), (4095, 8190));
    let mut destination = std::vec![ContentBlockSlot::EMPTY;4095];
    let mut pools = std::vec![0;8190];
    let before_destination = destination.clone();
    let before_pools = pools.clone();
    let short = plan_content_copy(&shape)
        .unwrap()
        .copy_into(&mut destination[..4094], &mut pools);
    assert!(matches!(
        short,
        Err(ContentCopyError {
            kind: ContentCopyErrorKind::Capacity,
            ..
        })
    ));
    assert!(destination == before_destination);
    assert_eq!(pools, before_pools);
    let witness = plan.copy_into(&mut destination, &mut pools).unwrap();
    assert_eq!(
        witness.block(4094),
        Some(BlockContentView {
            pool_id: "BP",
            block_id: 4095,
            generation_stamp: 1,
            offset: 4094,
            length: 1
        })
    );
    assert_eq!(witness.block(4095), None);
    assert!(witness.same_file_content(&shape));
    let over = many_detached_blocks(4096);
    assert!(matches!(
        preflight_get_located_file_info(
            NnLogicalLength::check(over.len() as u32).unwrap(),
            &over,
            7
        ),
        Err(WireError {
            kind: WireErrorKind::Limit,
            message: "block occurrences",
            ..
        })
    ));
}

#[test]
fn detached_quote_reports_current_compiled_elements_and_fixed_wrapper() {
    let logical = bytes(include_str!("../fixtures/semantic-two-block.hex"));
    let (mut scratch, mut order) = ([BlockShapeSlot::EMPTY; 3], [0; 3]);
    let shape = closed(&logical, &mut scratch, &mut order);
    let req = plan_content_copy(&shape).unwrap().requirements();
    // Exact selected macOS arm64/Rust 1.98.1 layout, not a wire ABI or allocator quote.
    assert_eq!(
        (
            core::mem::size_of::<ContentBlockSlot>(),
            req.block_slot_alignment
        ),
        (40, 8)
    );
    assert_eq!((req.wrapper_bytes, req.wrapper_alignment), (56, 8));
    assert_eq!((req.element_bytes, req.component_bytes), (84, 140));
    assert!(req.component_bytes <= MAX_CONTENT_COMPONENT_BYTES);
    std::println!(
        "detached layout: slot=40 align=8 wrapper=56 align=8 two-block-elements=84 component=140 max-4095-two-byte-pools-component=172046"
    );
}
