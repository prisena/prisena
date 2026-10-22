//! Actual JSON checkpoint roots verify format/protocol gates before sidecar I/O.
use super::*;
use serde_json::json;

const ROOT: &str =
    "_delta_log/00000000000000000008.checkpoint.00000000-0000-0000-0000-000000000001.json";

struct Memory {
    root: Arc<[u8]>,
    captures: Vec<String>,
}
impl DeltaInput for Memory {
    type Error = &'static str;
    fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
        Ok(vec![DeltaLogEntry {
            name: ROOT.strip_prefix("_delta_log/").unwrap().to_owned(),
            kind: DeltaLogEntryKind::File,
            bytes: self.root.len() as u64,
        }])
    }
    fn capture(&mut self, _: &str, _: usize) -> Result<Arc<[u8]>, Self::Error> {
        Err("unexpected JSON-tail capture")
    }
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}
impl DeltaCheckpointInput for Memory {
    fn capture_checkpoint_member(
        &mut self,
        request: &DeltaCheckpointMemberRequest,
    ) -> Result<Arc<[u8]>, Self::Error> {
        self.captures.push(request.relative_path.clone());
        if request.relative_path != ROOT {
            return Err("sidecar must not be read before format validation");
        }
        if self.root.len() > request.max_bytes {
            return Err("input byte bound");
        }
        Ok(Arc::clone(&self.root))
    }
}
fn protocol(reader: u32, writer: u32, reader_feature: bool, writer_feature: bool) -> Value {
    json!({"protocol":{
        "minReaderVersion":reader,
        "minWriterVersion":writer,
        "readerFeatures":if reader_feature {vec!["v2Checkpoint"]}else{vec![]},
        "writerFeatures":if writer_feature {vec!["v2Checkpoint"]}else{vec![]},
    }})
}
fn fixture(protocol: Value, actions: &[Value]) -> Memory {
    let mut rows = vec![
        json!({"metaData":{
            "id":"checkpoint-protocol-test",
            "format":{"provider":"parquet","options":{}},
            "schemaString":json!({"type":"struct","fields":[{"name":"id","type":"integer","nullable":true,"metadata":{}}]}).to_string(),
            "partitionColumns":[],"configuration":{},
        }}),
        json!({"checkpointMetadata":{"version":8}}),
    ];
    rows.extend_from_slice(actions);
    // Permission must be established independent of source row order.
    rows.push(protocol);
    let mut bytes = Vec::new();
    for row in rows {
        serde_json::to_writer(&mut bytes, &row).unwrap();
        bytes.push(b'\n');
    }
    Memory {
        root: Arc::from(bytes),
        captures: Vec::new(),
    }
}
fn sidecar() -> Value {
    json!({"sidecar":{"path":"file.parquet","sizeInBytes":1,"modificationTime":0}})
}
fn add() -> Value {
    json!({"add":{"path":"data.parquet","size":0,"modificationTime":0,"dataChange":false,"partitionValues":{}}})
}
fn remove() -> Value {
    json!({"remove":{"path":"data.parquet","deletionTimestamp":0,"dataChange":false}})
}
fn run(memory: &mut Memory) -> Result<DeltaInspection, DeltaError<&'static str>> {
    inspect(memory, &DeltaOpenBudget::default(), None)
}

#[test]
fn v2_missing_either_feature_or_minimum_version_refuses_before_sidecar_capture() {
    for declaration in [
        protocol(3, 7, false, true),
        protocol(3, 7, true, false),
        protocol(3, 7, false, false),
        protocol(2, 7, true, true),
        protocol(3, 6, true, true),
    ] {
        let mut memory = fixture(declaration, &[sidecar()]);
        let error = run(&mut memory).unwrap_err();
        assert!(
            matches!(
                error,
                DeltaError::Invalid {
                    subject: "protocol" | "checkpoint protocol",
                    ..
                }
            ),
            "{error:?}"
        );
        assert_eq!(memory.captures, [ROOT.to_owned()]);
    }
}

#[test]
fn v2_inline_add_or_remove_cannot_mix_with_sidecars_in_either_row_order() {
    for actions in [
        vec![add(), sidecar()],
        vec![sidecar(), add()],
        vec![remove(), sidecar()],
        vec![sidecar(), remove()],
    ] {
        let mut memory = fixture(protocol(3, 7, true, true), &actions);
        let error = run(&mut memory).unwrap_err();
        assert!(
            matches!(
                error,
                DeltaError::Invalid {
                    subject: "checkpoint",
                    reason: "inline file actions and sidecar references cannot be mixed"
                }
            ),
            "{error:?}"
        );
        assert_eq!(memory.captures, [ROOT.to_owned()]);
    }
}

#[test]
fn a_valid_inline_v2_root_uses_the_actual_state_without_a_sidecar() {
    let mut memory = fixture(protocol(3, 7, true, true), &[add()]);
    let inspection = run(&mut memory).unwrap();
    assert_eq!(inspection.active_files.len(), 1);
    assert_eq!(inspection.active_files[0].added_version, None);
    let base = inspection.recipe.base.unwrap();
    assert_eq!(base.format, DeltaCheckpointFormat::V2Json);
    assert!(base.sidecars.is_empty());
    assert_eq!(memory.captures, [ROOT.to_owned()]);
}

#[test]
fn future_protocol_versions_remain_metadata_evidence_when_the_known_feature_gate_is_met() {
    let mut memory = fixture(protocol(4, 8, true, true), &[add()]);
    let inspection = run(&mut memory).unwrap();
    assert_eq!(inspection.protocol.min_reader_version, 4);
    assert_eq!(inspection.protocol.min_writer_version, 8);
    assert!(
        inspection
            .rows_unadmitted
            .contains(&DeltaRowUnadmitted::ReaderVersion(4))
    );
    assert_eq!(memory.captures, [ROOT.to_owned()]);
}

#[test]
fn sidecar_modification_time_is_required_before_any_sidecar_capture() {
    for declaration in [
        json!({"sidecar":{"path":"file.parquet","sizeInBytes":1}}),
        json!({"sidecar":{"path":"file.parquet","sizeInBytes":1,"modificationTime":null}}),
        json!({"sidecar":{"path":"file.parquet","sizeInBytes":1,"modificationTime":true}}),
    ] {
        let mut memory = fixture(protocol(3, 7, true, true), &[declaration]);
        let error = run(&mut memory).unwrap_err();
        assert!(
            matches!(
                error,
                DeltaError::Invalid {
                    subject: "sidecar",
                    ..
                }
            ),
            "{error:?}"
        );
        assert_eq!(memory.captures, [ROOT.to_owned()]);
    }
}
