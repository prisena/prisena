//! Executable Phase-0 adoption probe for Apache Hudi.
//!
//! This crate is deliberately excluded from Prisena's Cargo workspace. It is
//! evidence about an upstream route, not an application integration.

use std::any::TypeId;
use std::collections::BTreeSet;
use std::fmt::{Display, Formatter};
use std::fs;
use std::path::{Path, PathBuf};

use arrow_array_release::{Int64Array, RecordBatch};
use arrow_schema_release::{DataType, Field, Schema};
use hudi::file_group::file_slice::FileSlice;
use hudi::table::Table;
use parquet_release::arrow::ArrowWriter;
use tempfile::TempDir;

pub const HUDI_RELEASE: DependencyCohort = DependencyCohort {
    source: "crates.io hudi 0.4.0",
    revision: "5314388 (release tag observation)",
    datafusion: "46.0.x",
    arrow: "54.2.x",
    object_store: "0.11.2",
};

pub const HUDI_MAIN: DependencyCohort = DependencyCohort {
    source: "apache/hudi-rs main",
    revision: "75b188ef2fbf7e3622c4424ff0d061c89be803b1",
    datafusion: "52.x",
    arrow: "57.x",
    object_store: "0.12.x",
};

pub const PRISENA_WORKSPACE: DependencyCohort = DependencyCohort {
    source: "Prisena workspace",
    revision: "Cargo.toml policy observed 2026-08-30",
    datafusion: "54.1.0",
    arrow: "58.4.0",
    object_store: "0.13.2",
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DependencyCohort {
    pub source: &'static str,
    pub revision: &'static str,
    pub datafusion: &'static str,
    pub arrow: &'static str,
    pub object_store: &'static str,
}

impl DependencyCohort {
    pub fn is_engine_compatible_with(self, other: Self) -> bool {
        self.datafusion == other.datafusion
            && self.arrow == other.arrow
            && self.object_store == other.object_store
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceKind {
    LocalDirectory,
    CallerOwnedObjectStore,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvidenceDepth {
    CowData,
    MorTopologyOnly,
    MorPayload,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdmissionRequest<'a> {
    pub source: SourceKind,
    pub table_version: u8,
    pub timeline_layout_version: u8,
    pub table_type: &'a str,
    pub base_file_format: &'a str,
    pub evidence_depth: EvidenceDepth,
    /// Phase-0 only admits the one log-container version exercised by the
    /// upstream 0.4.0 fixtures when MOR topology is present.
    pub log_container_version: Option<u8>,
    /// Block kinds are caller-observed header facts, never inferred from a
    /// filename. Unknown kinds make admission fail closed.
    pub log_block_kinds: &'a [&'a str],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AdoptedSubset {
    LocalCowParquetV5V6,
    LocalMorTopologyV5V6,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GateError(pub String);

impl Display for GateError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for GateError {}

/// Phase-0 admission is intentionally smaller than everything hudi-rs can
/// parse. Every unknown or unproved dimension is rejected.
pub fn admit_release_0_4(request: AdmissionRequest<'_>) -> Result<AdoptedSubset, GateError> {
    if request.source != SourceKind::LocalDirectory {
        return Err(GateError(
            "remote Hudi is blocked: hudi-rs exposes storage options but no caller-owned ObjectStore/Storage injection seam"
                .to_string(),
        ));
    }
    if !matches!(request.table_version, 5 | 6) {
        return Err(GateError(format!(
            "unsupported Hudi table version {}",
            request.table_version
        )));
    }
    if request.timeline_layout_version != 1 {
        return Err(GateError(format!(
            "unsupported Hudi timeline layout version {}",
            request.timeline_layout_version
        )));
    }
    if request.base_file_format != "parquet" {
        return Err(GateError(format!(
            "unsupported Hudi base-file format {:?}",
            request.base_file_format
        )));
    }

    match (request.table_type, request.evidence_depth) {
        ("COPY_ON_WRITE", EvidenceDepth::CowData) => {
            if request.log_container_version.is_some() || !request.log_block_kinds.is_empty() {
                return Err(GateError(
                    "COW admission rejects unexpected log-format evidence".to_string(),
                ));
            }
            Ok(AdoptedSubset::LocalCowParquetV5V6)
        }
        ("MERGE_ON_READ", EvidenceDepth::MorTopologyOnly) => {
            if request.log_container_version != Some(1) {
                return Err(GateError(format!(
                    "unproved Hudi log-container version {:?}",
                    request.log_container_version
                )));
            }
            const ADMITTED_BLOCK_KINDS: [&str; 4] = ["avro", "parquet", "delete", "rollback"];
            if let Some(kind) = request
                .log_block_kinds
                .iter()
                .find(|kind| !ADMITTED_BLOCK_KINDS.contains(kind))
            {
                return Err(GateError(format!(
                    "unsupported Hudi log-block kind {kind:?}"
                )));
            }
            Ok(AdoptedSubset::LocalMorTopologyV5V6)
        }
        ("MERGE_ON_READ", EvidenceDepth::MorPayload) => Err(GateError(
            "MOR payload/query is not proved by this topology-only spike".to_string(),
        )),
        (known, _) if matches!(known, "COPY_ON_WRITE" | "MERGE_ON_READ") => Err(GateError(
            "table type and requested evidence depth do not form an admitted subset".to_string(),
        )),
        (unknown, _) => Err(GateError(format!(
            "unsupported Hudi table type {unknown:?}"
        ))),
    }
}

/// Prove that the two public Arrow schema types and ObjectStore trait objects
/// are distinct Rust types. Cargo may resolve both cohorts, but callers cannot
/// pass one through an interface compiled against the other.
pub fn release_types_are_distinct_from_workspace() -> bool {
    TypeId::of::<arrow_schema_release::Schema>() != TypeId::of::<arrow_schema_workspace::Schema>()
        && TypeId::of::<std::sync::Arc<dyn object_store_release::ObjectStore>>()
            != TypeId::of::<std::sync::Arc<dyn object_store_workspace::ObjectStore>>()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TopologyEvidence {
    pub table_type: String,
    pub anchor: String,
    pub file_slices: usize,
    pub log_files: usize,
}

/// Ask hudi-rs for a file-slice view and independently require every returned
/// slice creation instant to belong to the table's completed-instant set.
/// hudi-rs 0.4.0 does not perform this membership check during storage listing.
pub async fn exact_completed_topology(table: &Table) -> Result<TopologyEvidence, GateError> {
    if table.base_url().scheme() != "file" {
        return Err(GateError(
            "only local file:// tables are admitted".to_string(),
        ));
    }

    let timeline = table.get_timeline();
    let completed: BTreeSet<String> = timeline
        .completed_commits
        .iter()
        .map(|instant| instant.timestamp.clone())
        .collect();
    let anchor = timeline
        .get_latest_commit_timestamp()
        .map_err(|error| GateError(format!("no completed revision anchor: {error}")))?;
    if !completed.contains(&anchor) {
        return Err(GateError(
            "selected revision anchor is absent from the completed set".to_string(),
        ));
    }

    let slices = table
        .get_file_slices_as_of(&anchor, std::iter::empty::<(&str, &str, &str)>())
        .await
        .map_err(|error| GateError(format!("file-slice projection failed: {error}")))?;
    require_completed_slice_membership(&slices, &completed)?;

    Ok(TopologyEvidence {
        table_type: table.table_type(),
        anchor,
        file_slices: slices.len(),
        log_files: slices.iter().map(|slice| slice.log_files.len()).sum(),
    })
}

fn require_completed_slice_membership(
    slices: &[FileSlice],
    completed: &BTreeSet<String>,
) -> Result<(), GateError> {
    for slice in slices {
        let instant = slice.creation_instant_time();
        if !completed.contains(instant) {
            return Err(GateError(format!(
                "file slice {} was created by non-completed instant {instant}",
                slice.file_id()
            )));
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FixtureProbe {
    pub cow: TopologyEvidence,
    pub mor: TopologyEvidence,
}

/// Build two tiny local fixtures and exercise hudi-rs itself. The MOR fixture
/// proves only base/log topology; its empty log file is deliberately never read.
pub async fn probe_local_fixtures() -> Result<FixtureProbe, GateError> {
    let temp = TempDir::new().map_err(io_gate)?;
    let cow_path = temp.path().join("cow");
    let mor_path = temp.path().join("mor");
    create_fixture(&cow_path, "COPY_ON_WRITE", "commit", false)?;
    create_fixture(&mor_path, "MERGE_ON_READ", "deltacommit", true)?;

    let cow = Table::new(path_as_str(&cow_path)?)
        .await
        .map_err(|error| GateError(format!("COW fixture open failed: {error}")))?;
    let mor = Table::new(path_as_str(&mor_path)?)
        .await
        .map_err(|error| GateError(format!("MOR fixture open failed: {error}")))?;

    let cow = exact_completed_topology(&cow).await?;
    let mor = exact_completed_topology(&mor).await?;
    if cow.file_slices != 1 || cow.log_files != 0 {
        return Err(GateError(format!("unexpected COW topology: {cow:?}")));
    }
    if mor.file_slices != 1 || mor.log_files != 1 {
        return Err(GateError(format!("unexpected MOR topology: {mor:?}")));
    }
    Ok(FixtureProbe { cow, mor })
}

fn create_fixture(
    root: &Path,
    table_type: &str,
    action: &str,
    with_log: bool,
) -> Result<(), GateError> {
    const INSTANT: &str = "20250101000000000";
    const FILE_ID: &str = "00000000-0000-0000-0000-000000000001-0";
    const AVRO_SCHEMA: &str =
        r#"{"type":"record","name":"spike","fields":[{"name":"id","type":"long"}]}"#;

    let metadata_dir = root.join(".hoodie");
    fs::create_dir_all(&metadata_dir).map_err(io_gate)?;
    let properties = format!(
        "hoodie.table.name=phase0_spike\n\
         hoodie.table.type={table_type}\n\
         hoodie.table.version=6\n\
         hoodie.timeline.layout.version=1\n\
         hoodie.table.base.file.format=parquet\n\
         hoodie.datasource.write.hive_style_partitioning=false\n\
         hoodie.datasource.write.partitionpath.urlencode=false\n\
         hoodie.datasource.write.drop.partition.columns=false\n"
    );
    fs::write(metadata_dir.join("hoodie.properties"), properties).map_err(io_gate)?;

    let commit = serde_json_string_with_schema(AVRO_SCHEMA);
    fs::write(metadata_dir.join(format!("{INSTANT}.{action}")), commit).map_err(io_gate)?;
    // A later inflight instant must not become the selected revision anchor.
    fs::write(
        metadata_dir.join("20250102000000000.commit.inflight"),
        b"{}",
    )
    .map_err(io_gate)?;

    let base_name = format!("{FILE_ID}_0-0-0_{INSTANT}.parquet");
    write_one_row_parquet(&root.join(base_name))?;
    if with_log {
        let log_name = format!(".{FILE_ID}_{INSTANT}.log.1_0-0-0");
        fs::write(root.join(log_name), []).map_err(io_gate)?;
    }
    Ok(())
}

fn serde_json_string_with_schema(schema: &str) -> String {
    // The fixture string is constant and contains no control characters other
    // than JSON quotes, so this small escape keeps serde_json out of the spike.
    let escaped = schema.replace('\\', "\\\\").replace('"', "\\\"");
    format!(r#"{{"extraMetadata":{{"schema":"{escaped}"}}}}"#)
}

fn write_one_row_parquet(path: &Path) -> Result<(), GateError> {
    let schema = std::sync::Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, false)]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![std::sync::Arc::new(Int64Array::from(vec![1]))],
    )
    .map_err(|error| GateError(format!("fixture RecordBatch failed: {error}")))?;
    let file = fs::File::create(path).map_err(io_gate)?;
    let mut writer = ArrowWriter::try_new(file, schema, None)
        .map_err(|error| GateError(format!("fixture Parquet writer failed: {error}")))?;
    writer
        .write(&batch)
        .map_err(|error| GateError(format!("fixture Parquet write failed: {error}")))?;
    writer
        .close()
        .map_err(|error| GateError(format!("fixture Parquet close failed: {error}")))?;
    Ok(())
}

fn path_as_str(path: &Path) -> Result<&str, GateError> {
    path.to_str()
        .ok_or_else(|| GateError(format!("fixture path is not UTF-8: {path:?}")))
}

fn io_gate(error: std::io::Error) -> GateError {
    GateError(format!("fixture I/O failed: {error}"))
}

pub fn fixture_path_for_diagnostic(root: &Path, name: &str) -> PathBuf {
    root.join(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cow_request<'a>() -> AdmissionRequest<'a> {
        AdmissionRequest {
            source: SourceKind::LocalDirectory,
            table_version: 6,
            timeline_layout_version: 1,
            table_type: "COPY_ON_WRITE",
            base_file_format: "parquet",
            evidence_depth: EvidenceDepth::CowData,
            log_container_version: None,
            log_block_kinds: &[],
        }
    }

    fn mor_request<'a>() -> AdmissionRequest<'a> {
        AdmissionRequest {
            source: SourceKind::LocalDirectory,
            table_version: 6,
            timeline_layout_version: 1,
            table_type: "MERGE_ON_READ",
            base_file_format: "parquet",
            evidence_depth: EvidenceDepth::MorTopologyOnly,
            log_container_version: Some(1),
            log_block_kinds: &["avro", "delete", "rollback"],
        }
    }

    #[test]
    fn release_and_main_do_not_match_the_workspace_engine_cohort() {
        assert!(!HUDI_RELEASE.is_engine_compatible_with(PRISENA_WORKSPACE));
        assert!(!HUDI_MAIN.is_engine_compatible_with(PRISENA_WORKSPACE));
        assert!(release_types_are_distinct_from_workspace());
    }

    #[test]
    fn only_the_proved_local_subsets_are_admitted() {
        assert_eq!(
            admit_release_0_4(cow_request()).unwrap(),
            AdoptedSubset::LocalCowParquetV5V6
        );
        assert_eq!(
            admit_release_0_4(mor_request()).unwrap(),
            AdoptedSubset::LocalMorTopologyV5V6
        );
    }

    #[test]
    fn caller_owned_remote_storage_is_a_hard_gate() {
        let mut request = cow_request();
        request.source = SourceKind::CallerOwnedObjectStore;
        assert!(admit_release_0_4(request)
            .unwrap_err()
            .to_string()
            .contains("no caller-owned ObjectStore/Storage injection seam"));
    }

    #[test]
    fn unknown_table_timeline_base_and_log_formats_fail_closed() {
        let mut request = cow_request();
        request.table_version = 9;
        assert!(admit_release_0_4(request).is_err());

        let mut request = cow_request();
        request.timeline_layout_version = 2;
        assert!(admit_release_0_4(request).is_err());

        let mut request = cow_request();
        request.table_type = "UNKNOWN_TABLE";
        assert!(admit_release_0_4(request).is_err());

        let mut request = cow_request();
        request.base_file_format = "orc";
        assert!(admit_release_0_4(request).is_err());

        let mut request = mor_request();
        request.log_container_version = Some(4);
        assert!(admit_release_0_4(request).is_err());

        let mut request = mor_request();
        request.log_block_kinds = &["cdc"];
        assert!(admit_release_0_4(request).is_err());

        let mut request = mor_request();
        request.evidence_depth = EvidenceDepth::MorPayload;
        assert!(admit_release_0_4(request).is_err());
    }

    #[tokio::test]
    async fn official_release_api_projects_local_cow_and_mor_topology() {
        let probe = probe_local_fixtures().await.unwrap();
        assert_eq!(probe.cow.table_type, "COPY_ON_WRITE");
        assert_eq!(probe.cow.anchor, "20250101000000000");
        assert_eq!(probe.cow.file_slices, 1);
        assert_eq!(probe.cow.log_files, 0);
        assert_eq!(probe.mor.table_type, "MERGE_ON_READ");
        assert_eq!(probe.mor.anchor, "20250101000000000");
        assert_eq!(probe.mor.file_slices, 1);
        assert_eq!(probe.mor.log_files, 1);
    }

    #[tokio::test]
    async fn storage_listing_slice_from_a_non_completed_instant_is_rejected() {
        let temp = TempDir::new().unwrap();
        create_fixture(temp.path(), "COPY_ON_WRITE", "commit", false).unwrap();
        write_one_row_parquet(
            &temp
                .path()
                .join("00000000-0000-0000-0000-000000000099-0_0-0-0_20240101000000000.parquet"),
        )
        .unwrap();

        let table = Table::new(path_as_str(temp.path()).unwrap()).await.unwrap();
        // hudi-rs 0.4.0 returns this earlier file group's slice because it is
        // before the selected anchor, despite its instant not being completed.
        // The Phase-0 wrapper must turn that ambiguity into an error.
        let error = exact_completed_topology(&table).await.unwrap_err();
        assert!(error.to_string().contains("non-completed instant"));
    }
}
