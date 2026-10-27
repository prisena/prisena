//! UNWIRED hosted contract bodies: invoke ONLY from an actual Open callback
//! using its existing capture/runtime/Job gate. No source/Job/runtime ctor exists
//! here. These are not registered/passed unit or native tests.
use super::mor::{CapturedMor, capture};
use super::*;
use prisena_hudi::commit::mor::WrittenMemberKind;
use std::path::PathBuf;

pub(super) struct ActualOpen<'a> {
    pub input: &'a mut TableInputCapture,
    pub properties: TableMemberId,
    pub timeline: &'a ActiveTimeline,
    pub runtime: &'a CaptureRuntime,
    pub gate: &'a mut dyn FnMut() -> Result<(), AdapterFailure>,
    /// Disposable test fixture path only. Never a source grant to capture().
    pub fixture_root: &'a Path,
}
/// Capture must not read even one log/base payload byte on Open C. IDs have no
/// metadata body, all source lengths remain actual original namespace witnesses.
pub(super) fn no_log_body_or_parquet_read(a: ActualOpen<'_>) {
    let before = a.runtime.progress();
    let captured = capture(
        a.input,
        a.properties,
        a.timeline,
        a.runtime,
        a.gate,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(
        a.runtime.progress().metadata_source_read_bytes,
        before.metadata_source_read_bytes
    );
    for member in &captured.candidate.held {
        assert!(a.input.metadata_bytes(member.member).is_err());
        assert_eq!(
            a.input.member_witness(member.member).unwrap(),
            member.observed
        );
        assert_eq!(
            member.observed,
            captured.candidate.physical[member.physical_ordinal].witness
        );
    }
    drop(captured);
    assert_eq!(a.runtime.progress().working_bytes, before.working_bytes);
}
/// A real namespace append race must fail finish; caller must never publish a
/// partial input/candidate on Err. This consumes that actual Open capture.
pub(super) fn namespace_change_before_finish(
    input: TableInputCapture,
    captured: CapturedMor,
    root: &Path,
    gate: &mut dyn FnMut() -> Result<(), AdapterFailure>,
) {
    std::fs::write(root.join("unexplained-finish-member"), b"changed").unwrap();
    assert!(input.finish(gate).is_err());
    drop(captured);
}
/// Actual mutable log append has different observed length/witness; it fails
/// the publication Required fence even though its declared append size is old.
pub(super) fn required_log_append_after_finish(
    input: TableInputCapture,
    captured: CapturedMor,
    runtime: &CaptureRuntime,
    root: &Path,
    gate: &mut dyn FnMut() -> Result<(), AdapterFailure>,
) {
    let log = captured
        .candidate
        .held
        .iter()
        .find(|m| m.kind == WrittenMemberKind::Log)
        .unwrap();
    let path = root.join(&captured.candidate.physical[log.physical_ordinal].relative);
    let frozen = input.finish(gate).unwrap();
    use std::io::Write;
    std::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(b"append-race")
        .unwrap();
    assert!(frozen.verify(runtime, gate).is_err());
}
/// Mutation is injected at the actual SDK held-member boundary, not a fabricated
/// source witness. The original failure must abort the ordinary Open attempt.
pub(super) fn held_member_race(a: ActualOpen<'_>, relative: PathBuf) {
    let changed = std::cell::Cell::new(false);
    let root = a.fixture_root;
    let result = capture(
        a.input,
        a.properties,
        a.timeline,
        a.runtime,
        a.gate,
        &mut |stage| {
            if matches!(stage, CaptureStage::BeforeSelected(_)) && !changed.replace(true) {
                std::fs::write(root.join(&relative), b"changed-before-hold").unwrap();
            }
        },
    );
    assert!(result.is_err());
    assert!(changed.get());
}
/// Run once per reached checkpoint in a FRESH real Host Open, not by resetting
/// an account/capture per file. The harness supplies the selected failure index.
pub(super) fn cancel_prefix(a: ActualOpen<'_>, prefix: usize) {
    let before = a.runtime.progress().working_bytes;
    let mut calls = 0;
    let result = capture(
        a.input,
        a.properties,
        a.timeline,
        a.runtime,
        &mut || {
            a.gate()?;
            calls += 1;
            if calls == prefix {
                Err(AdapterFailure::canceled())
            } else {
                Ok(())
            }
        },
        &mut |_| {},
    );
    assert!(result.is_err());
    assert_eq!(calls, prefix);
    assert_eq!(a.runtime.progress().working_bytes, before);
    // Actual source FD-zero and same-Worker recovery need the hosted/supervised
    // terminal harness; C progress is not used as an FD or process-reap oracle.
}
/// Source-only opaque membership remains possible when the actual log extent
/// exceeds old append-write metadata. This DOES NOT qualify the modified body.
pub(super) fn append_write_size_is_not_observed_extent(a: ActualOpen<'_>, relative: &Path) {
    use std::io::Write;
    let path = a.fixture_root.join(relative);
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(b"opaque-extra-bytes")
        .unwrap();
    let actual = std::fs::metadata(&path).unwrap().len();
    let captured = capture(
        a.input,
        a.properties,
        a.timeline,
        a.runtime,
        a.gate,
        &mut |_| {},
    )
    .unwrap();
    let log = captured
        .candidate
        .held
        .iter()
        .find(|h| {
            captured.candidate.physical[h.physical_ordinal].relative == relative.to_str().unwrap()
        })
        .unwrap();
    assert_eq!(log.kind, WrittenMemberKind::Log);
    assert_eq!(log.observed.length, actual);
    // Later full framing/physical/semantic P/W admission must reject malformed
    // extra bytes; an opaque candidate here is deliberately not a row table.
}
/// Harness prepares an additional REAL log member before Host selection (exact
/// bounded bytes, not sparse/zero fabrication) while leaving metadata logFiles
/// unchanged. The complete namespace must hold that potential member too.
pub(super) fn complete_candidate_member_set(a: ActualOpen<'_>, expected: &[&str]) {
    let captured = capture(
        a.input,
        a.properties,
        a.timeline,
        a.runtime,
        a.gate,
        &mut |_| {},
    )
    .unwrap();
    let mut actual = captured
        .candidate
        .held
        .iter()
        .map(|h| {
            captured.candidate.physical[h.physical_ordinal]
                .relative
                .as_str()
        })
        .collect::<Vec<_>>();
    let mut expected = expected.to_vec();
    actual.sort_unstable();
    expected.sort_unstable();
    assert_eq!(actual, expected);
    // Sorting here is caller-owned TEST observation only; native capture kept
    // actual physical ordinals. It neither selected a latest list nor rows.
}
