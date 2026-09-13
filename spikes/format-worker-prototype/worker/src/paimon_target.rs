//! Native Paimon composition for this throwaway worker; no core or shell graph.
use crate::open_runner::OpenContext;
use crate::source::{InputSource, Source};
use crate::table::Target;
use crate::table_operator::TableSource;
use async_trait::async_trait;
use bytes::Bytes;
use format_worker_protocol::{
    ExperimentLimits, HostMessage, PaimonChildView, PaimonQuickLookSubject, QuickLookDetail,
    Result, WorkerMessage,
};
use prisena_capture::{
    CaptureLimits, CaptureRuntime, PaimonCaptureLimits, ResourceDelta, RetainedAudit,
};
use prisena_model::{OpenBudgetPolicy, PaimonResourceVector};
use prisena_paimon::{
    PaimonExternalDataFormat, PaimonOperatorProvenance, PaimonOperatorSource,
    PaimonParquetChildFile, PaimonSession, open_paimon_table_from_operator_with_capture,
};
use prisena_parquet::ParquetRandomAccess;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::os::unix::net::UnixStream;
use std::sync::Arc;

pub struct PaimonTarget {
    pub session: PaimonSession,
    orc: BTreeMap<String, prisena_orc::OrcSubject>,
    avro: BTreeMap<String, prisena_avro::AvroSubject>,
}

fn capture_runtime(policy: &OpenBudgetPolicy) -> Result<CaptureRuntime> {
    Ok(CaptureRuntime::new_with_paimon(
        policy.policy_version.clone(),
        CaptureLimits {
            retained_bytes: policy.common.session_retained_bytes,
            accounted_high_water_bytes: policy.common.attempt_accounted_high_water_bytes,
            metadata_source_read_bytes: policy.common.metadata_source_read_bytes,
            witnessed_subjects: policy.common.witnessed_subjects,
            provider_paths: policy.common.provider_paths,
            opaque_handles: policy.common.opaque_handles,
            deadline_millis: policy.common.deadline_millis,
            max_blocking_tasks: policy.common.max_blocking_tasks,
            max_open_subjects: policy.common.max_open_subjects,
        },
        PaimonCaptureLimits::from_open_policy(policy),
    )?)
}

pub fn open(
    ranges: UnixStream,
    limits: ExperimentLimits,
    context: OpenContext,
) -> Result<(crate::Opened, WorkerMessage)> {
    let source = TableSource::new(ranges, limits, context.clone());
    let mut policy = OpenBudgetPolicy::default();
    policy.common.deadline_millis = limits.operation_timeout_secs * 1000;
    policy.common.metadata_source_read_bytes = policy
        .common
        .metadata_source_read_bytes
        .min(limits.max_read_bytes);
    let runtime = capture_runtime(&policy)?;
    let executor = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let target = executor.block_on(async {
        let latest = source.require_latest().await?;
        runtime.charge_metadata_source_read(source.reads()?.bytes)?;
        let child_source = source.clone();
        let input = PaimonOperatorSource::new(
            source.operator(),
            PaimonOperatorProvenance::brokered_local("bound-table", "capability://table/1"),
        )
        .with_parquet_file_resolver(Arc::new(move |key: &str| {
            let source = child_source.parquet_file(key).map_err(|e| e.to_string())?;
            Ok(Some(PaimonParquetChildFile::new(
                source.file_for_capture().map_err(|e| e.to_string())?,
                format!("capability://table/1/{key}"),
                source.local_control(),
            )))
        }));
        let session =
            open_paimon_table_from_operator_with_capture(input, 1, &policy, &runtime).await?;
        if session.is_remote() {
            return Err("brokered local Paimon must retain local provenance".into());
        }
        if session.overview().snapshot_id != Some(latest) {
            return Err("selected Snapshot disagrees with bound LATEST".into());
        }
        let mut target = PaimonTarget {
            session,
            orc: BTreeMap::new(),
            avro: BTreeMap::new(),
        };
        let mut family = FamilyAdmission::default();
        for (ordinal, (reference, child)) in
            target.session.external_data_files().into_iter().enumerate()
        {
            context.check_live()?;
            let key = target.session.operator_file_path(&reference)?;
            let input = ChildInput(source.source(&key)?);
            let arena = format!("prototype-child-{ordinal}");
            match child.format {
                PaimonExternalDataFormat::Orc => {
                    let staged = prisena_orc::stage_orc_open(
                        input,
                        &arena,
                        prisena_orc::OrcOpenPolicy::from_budget(&policy.orc)?,
                        &runtime,
                    )
                    .await?;
                    family.orc(&staged.subject, &policy.paimon.physical_structure)?;
                    target.orc.insert(reference, staged.subject);
                }
                PaimonExternalDataFormat::Avro => {
                    let staged =
                        prisena_avro::stage_avro_open(input, &arena, &policy.avro, &runtime)
                            .await?;
                    family.avro(&staged.subject, &policy.paimon.physical_structure)?;
                    target.avro.insert(reference, staged.subject);
                }
            }
        }
        runtime.charge_metadata_source_read(target.session.metadata_source_read_bytes())?;
        // Construct the exact frozen provider during Open too. Missing paths or
        // fallback listing cannot be deferred into a publishable partial table.
        let provider_before = source.reads()?.bytes;
        let _ = target
            .session
            .queryable_with_operator(source.operator())
            .await?;
        let provider_delta = source
            .reads()?
            .bytes
            .checked_sub(provider_before)
            .ok_or("provider read counter regressed")?;
        runtime.charge_metadata_source_read(provider_delta)?;
        if runtime.progress().metadata_source_read_bytes != source.reads()?.bytes {
            return Err("capture runtime and actual table reads disagree".into());
        }
        source.freeze()?;
        let admission = target.audit(&source, &policy)?;
        let current = current_resources(admission.1);
        let remaining = admission
            .1
            .checked_sub(current)
            .map_err(|axis| format!("Paimon resource subtraction failed: {axis:?}"))?;
        runtime
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(
                        admission
                            .0
                            .retained_bytes
                            .checked_sub(current.current_revision_retained_bytes)
                            .ok_or("current retained overflow")?,
                    )
                    .witnessed_subjects(admission.0.witnessed_subjects)
                    .provider_paths(admission.0.provider_paths)
                    .opaque_handles(admission.0.opaque_handles)
                    .paimon(remaining),
            )?
            .commit()?;
        let sealed = target.audit(&source, &policy)?;
        if admission != sealed {
            return Err("Paimon composition changed before seal".into());
        }
        runtime.seal_with_paimon(sealed.0, sealed.1)?;
        context.check_live()?;
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(target)
    });
    drop(executor); // Open owner then joins this whole runtime boundary.
    let target = target?;
    let audit = target.audit(&source, &policy)?;
    let source_audit = source.retained_audit()?;
    let mut local_io = source.local_io()?;
    local_io["captureMetadataBytes"] = runtime.progress().metadata_source_read_bytes.into();
    let response = WorkerMessage::Opened {
        algorithm: "paimon-exact-snapshot; parquet-local-file-seek-prefix64; orc-avro-broker-range"
            .into(),
        read_unit: "actual-file-read plus object-range-delivery".into(),
        local_io,
        overview: serde_json::to_value(target.session.overview())?,
        counts: json!({"retainedBytes":audit.0.retained_bytes,"witnessedSubjects":audit.0.witnessed_subjects,"providerPaths":audit.0.provider_paths,"opaqueHandles":audit.0.opaque_handles,"sourceOwner":{"retainedBytes":source_audit.retained_bytes,"opaqueHandles":source_audit.opaque_handles},"orcChildren":target.orc.len(),"avroChildren":target.avro.len(),"closure":source_audit.closure,"paimonResources":audit.1}),
        reads: source.reads()?,
        elapsed_micros: 0,
    };
    Ok((
        crate::Opened {
            source: InputSource::Table(source.after_open()),
            subject: Target::Paimon(Arc::new(target)),
            limits,
        },
        response,
    ))
}

impl PaimonTarget {
    fn audit(
        &self,
        source: &TableSource,
        policy: &OpenBudgetPolicy,
    ) -> Result<(RetainedAudit, PaimonResourceVector)> {
        let format = self.session.remeasure_retained_audit()?;
        let source_audit = source.retained_audit()?;
        let closure_bytes = source_audit.retained_bytes;
        let closure = source_audit.closure;
        let family = remeasure_family(&self.orc, &self.avro, &policy.paimon.physical_structure)?;
        let mut children = 0u64;
        let mut owned = std::mem::size_of::<Self>() as u64;
        for (reference, retained, value_size) in self
            .orc
            .iter()
            .map(|(r, s)| {
                (
                    r,
                    s.retained_bytes(),
                    std::mem::size_of::<(String, prisena_orc::OrcSubject)>(),
                )
            })
            .chain(self.avro.iter().map(|(r, s)| {
                (
                    r,
                    s.retained_bytes(),
                    std::mem::size_of::<(String, prisena_avro::AvroSubject)>(),
                )
            }))
        {
            children = children
                .checked_add(retained)
                .ok_or("child retained overflow")?;
            owned = owned
                // Charge a whole possible BTree node per entry: 12 value
                // slots plus 16 pointer words, key capacity separately. This
                // intentionally overcounts shared nodes and private handles.
                .checked_add(
                    reference.capacity() as u64
                        + (12 * value_size + 16 * std::mem::size_of::<usize>()) as u64,
                )
                .ok_or("child owner overflow")?;
        }
        if children > policy.paimon.physical_structure.retained_bytes {
            return Err("Paimon child family retained cap exceeded".into());
        }
        if children != family.retained {
            return Err("child retained remeasurements disagree".into());
        }
        let retained = format
            .retained_bytes
            .checked_add(children)
            .and_then(|n| n.checked_add(owned))
            .and_then(|n| n.checked_add(closure_bytes))
            .ok_or("Paimon composed retained overflow")?;
        let mut resources = format.paimon_resources;
        resources = resources
            .checked_add(family.resources())
            .map_err(|axis| format!("physical resource overflow: {axis:?}"))?;
        // Reuse the existing conservative object-closure capacity vector;
        // its historic field name does not describe this source as remote.
        if self.session.is_remote() {
            return Err("local source provenance changed".into());
        }
        resources.remote_closure_retained_bytes = closure_bytes;
        resources.positive_object_revisions = closure.present_objects;
        resources.negative_observations = closure.missing_observations;
        resources.closure_members = closure.present_objects + closure.missing_observations;
        Ok((
            RetainedAudit {
                retained_bytes: retained,
                witnessed_subjects: resources.closure_members,
                provider_paths: format.provider_paths
                    + self.orc.len() as u64
                    + self.avro.len() as u64,
                opaque_handles: format
                    .opaque_handles
                    .checked_add(source_audit.opaque_handles)
                    .ok_or("source handle audit overflow")?,
            },
            resources,
        ))
    }
    pub fn project(&self, message: HostMessage) -> Result<(String, Value)> {
        match message {
            HostMessage::PaimonCurrent {} => Ok((
                "current".into(),
                serde_json::to_value(self.session.current_revision_root())?,
            )),
            HostMessage::PaimonManifests { offset, limit } => {
                page_limit(limit)?;
                Ok((
                    "manifests".into(),
                    serde_json::to_value(self.session.manifests_page(offset, limit))?,
                ))
            }
            HostMessage::PaimonEntries {
                manifest,
                offset,
                limit,
            } => {
                page_limit(limit)?;
                Ok((
                    "entries".into(),
                    serde_json::to_value(
                        self.session
                            .manifest_entries_page(&manifest, offset, limit)?,
                    )?,
                ))
            }
            HostMessage::PaimonQuickLook { subject, detail } => {
                use prisena_model::quick_look::{
                    QuickLookDetail as Detail, QuickLookRequest, QuickLookSubject,
                };
                let subject = match subject {
                    PaimonQuickLookSubject::Target { row_filter } => {
                        QuickLookSubject::Target { row_filter }
                    }
                    PaimonQuickLookSubject::Partition {
                        partition_reference,
                    } => QuickLookSubject::PaimonPartition {
                        partition_reference,
                    },
                    PaimonQuickLookSubject::Bucket {
                        bucket_coordinate_reference,
                    } => QuickLookSubject::PaimonBucket {
                        bucket_coordinate_reference,
                    },
                };
                let detail = match detail {
                    QuickLookDetail::Folded => Detail::Folded,
                    QuickLookDetail::All => Detail::All,
                };
                Ok((
                    "quick_look".into(),
                    serde_json::to_value(
                        self.session
                            .quick_look_account(&QuickLookRequest::new(subject, detail))?,
                    )?,
                ))
            }
            HostMessage::PaimonChild {
                file_reference,
                view,
                offset,
                limit,
            } => {
                page_limit(limit)?;
                let evidence = match view {
                    PaimonChildView::ParquetRowGroups => {
                        serde_json::to_value(prisena_parquet::get_row_groups(
                            &self.session.parquet_subject(&file_reference)?,
                            offset,
                            limit,
                        )?)?
                    }
                    PaimonChildView::OrcStripes => serde_json::to_value(
                        self.orc
                            .get(&file_reference)
                            .ok_or("unknown ORC File Reference")?
                            .stripes_page(offset, limit),
                    )?,
                    PaimonChildView::AvroBlocks => serde_json::to_value(
                        self.avro
                            .get(&file_reference)
                            .ok_or("unknown Avro File Reference")?
                            .blocks_page(offset, limit),
                    )?,
                };
                let name = match view {
                    PaimonChildView::ParquetRowGroups => "parquet_row_groups",
                    PaimonChildView::OrcStripes => "orc_stripes",
                    PaimonChildView::AvroBlocks => "avro_blocks",
                };
                Ok((name.into(), evidence))
            }
            _ => Err("not a Paimon projection".into()),
        }
    }
}
fn page_limit(limit: usize) -> Result<()> {
    if limit == 0 || limit > 64 {
        Err("projection limit must be 1..64".into())
    } else {
        Ok(())
    }
}
fn current_resources(r: PaimonResourceVector) -> PaimonResourceVector {
    PaimonResourceVector {
        current_revision_retained_bytes: r.current_revision_retained_bytes,
        data_file_identity_references: r.data_file_identity_references,
        partition_identities: r.partition_identities,
        bucket_coordinates: r.bucket_coordinates,
        index_entry_occurrences: r.index_entry_occurrences,
        deletion_vector_declarations: r.deletion_vector_declarations,
        artifact_references: r.artifact_references,
        ..PaimonResourceVector::default()
    }
}
struct ChildInput(Source);
#[async_trait]
impl prisena_orc::OrcInput for ChildInput {
    async fn len(&mut self) -> std::io::Result<u64> {
        Ok(self.0.len())
    }
    async fn read_exact(&mut self, offset: u64, length: usize) -> std::io::Result<Bytes> {
        self.0
            .read_range(
                offset
                    ..offset
                        .checked_add(length as u64)
                        .ok_or_else(|| std::io::Error::other("child range overflow"))?,
            )
            .await
            .map_err(std::io::Error::other)
    }
}
#[async_trait]
impl prisena_avro::AvroInput for ChildInput {
    async fn len(&mut self) -> std::io::Result<u64> {
        Ok(self.0.len())
    }
    async fn read_exact(&mut self, offset: u64, length: usize) -> std::io::Result<Bytes> {
        prisena_orc::OrcInput::read_exact(self, offset, length).await
    }
}

#[derive(Default)]
struct FamilyAdmission {
    retained: u64,
    orc_records: u64,
    orc_metadata: u64,
    orc_strings: u64,
    avro_blocks: u64,
    avro_schema: u64,
    avro_metadata: u64,
    avro_strings: u64,
}
impl FamilyAdmission {
    fn resources(&self) -> PaimonResourceVector {
        PaimonResourceVector {
            physical_structure_retained_bytes: self.retained,
            orc_normalized_records: self.orc_records,
            avro_blocks: self.avro_blocks,
            ..PaimonResourceVector::default()
        }
    }
    fn orc(
        &mut self,
        subject: &prisena_orc::OrcSubject,
        policy: &prisena_model::PaimonPhysicalStructureBudget,
    ) -> Result<()> {
        let o = subject.overview();
        let p = &policy.orc;
        add(
            &mut self.retained,
            subject.retained_bytes(),
            policy.retained_bytes,
        )?;
        if o.normalized_records as u64 > p.normalized_records_per_subject
            || o.type_count as u64 > p.logical_type_nodes_per_subject
            || o.user_metadata_entries as u64 > p.user_metadata_entries_per_subject
            || o.owned_string_bytes > p.string_bytes_per_subject
        {
            return Err("Paimon ORC subject physical cap exceeded".into());
        }
        add(
            &mut self.orc_records,
            o.normalized_records as u64,
            p.normalized_records,
        )?;
        add(
            &mut self.orc_metadata,
            o.user_metadata_entries as u64,
            p.user_metadata_entries_per_family,
        )?;
        add(
            &mut self.orc_strings,
            o.owned_string_bytes,
            p.string_bytes_per_family,
        )
    }
    fn avro(
        &mut self,
        subject: &prisena_avro::AvroSubject,
        policy: &prisena_model::PaimonPhysicalStructureBudget,
    ) -> Result<()> {
        let o = subject.overview();
        let p = &policy.avro;
        add(
            &mut self.retained,
            subject.retained_bytes(),
            policy.retained_bytes,
        )?;
        if o.block_count as u64 > p.blocks_per_subject
            || o.schema_node_count as u64 > p.schema_nodes_per_subject
            || o.metadata_entry_count as u64 > p.metadata_entries_per_subject
            || o.owned_string_bytes > p.string_bytes_per_subject
        {
            return Err("Paimon Avro subject physical cap exceeded".into());
        }
        add(&mut self.avro_blocks, o.block_count as u64, p.blocks)?;
        add(
            &mut self.avro_schema,
            o.schema_node_count as u64,
            p.schema_nodes_per_family,
        )?;
        add(
            &mut self.avro_metadata,
            o.metadata_entry_count as u64,
            p.metadata_entries_per_family,
        )?;
        add(
            &mut self.avro_strings,
            o.owned_string_bytes,
            p.string_bytes_per_family,
        )
    }
}
fn remeasure_family(
    orc: &BTreeMap<String, prisena_orc::OrcSubject>,
    avro: &BTreeMap<String, prisena_avro::AvroSubject>,
    policy: &prisena_model::PaimonPhysicalStructureBudget,
) -> Result<FamilyAdmission> {
    let mut measured = FamilyAdmission::default();
    for subject in orc.values() {
        measured.orc(subject, policy)?;
    }
    for subject in avro.values() {
        measured.avro(subject, policy)?;
    }
    Ok(measured)
}
fn add(total: &mut u64, amount: u64, limit: u64) -> Result<()> {
    *total = total
        .checked_add(amount)
        .filter(|n| *n <= limit)
        .ok_or("Paimon child family cap exceeded")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture_child(name: &str, extension: &str) -> std::path::PathBuf {
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../test-data/paimon")
            .join(name)
            .join("bucket-0");
        std::fs::read_dir(directory)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.extension().is_some_and(|v| v == extension))
            .unwrap()
    }
    #[tokio::test]
    async fn actual_child_arenas_remeasure_physical_axes_and_refuse_changed_seal() {
        let policy = OpenBudgetPolicy::default();
        let runtime = capture_runtime(&policy).unwrap();
        let orc_file = tokio::fs::File::open(fixture_child("orc_append", "orc"))
            .await
            .unwrap();
        let orc = prisena_orc::stage_orc_open(
            prisena_orc::LocalOrcInput::new(orc_file),
            "test-orc",
            prisena_orc::OrcOpenPolicy::from_budget(&policy.orc).unwrap(),
            &runtime,
        )
        .await
        .unwrap()
        .subject;
        let avro_file = tokio::fs::File::open(fixture_child("avro_append", "avro"))
            .await
            .unwrap();
        let avro = prisena_avro::stage_avro_open(
            prisena_avro::LocalAvroInput::new(avro_file),
            "test-avro",
            &policy.avro,
            &runtime,
        )
        .await
        .unwrap()
        .subject;
        let orc = BTreeMap::from([("orc-ref".into(), orc)]);
        let avro = BTreeMap::from([("avro-ref".into(), avro)]);
        let actual = remeasure_family(&orc, &avro, &policy.paimon.physical_structure)
            .unwrap()
            .resources();
        assert!(
            actual.physical_structure_retained_bytes > 0
                && actual.orc_normalized_records > 0
                && actual.avro_blocks > 0
        );
        let mut small = policy.paimon.physical_structure.clone();
        small.orc.normalized_records = actual.orc_normalized_records - 1;
        assert!(remeasure_family(&orc, &avro, &small).is_err());
        let mut small = policy.paimon.physical_structure.clone();
        small.avro.blocks = actual.avro_blocks - 1;
        assert!(remeasure_family(&orc, &avro, &small).is_err());
        runtime
            .reserve(
                ResourceDelta::default()
                    .retained_bytes(actual.physical_structure_retained_bytes)
                    .paimon(actual),
            )
            .unwrap()
            .commit()
            .unwrap();
        let mut changed = actual;
        changed.avro_blocks -= 1;
        assert!(
            runtime
                .seal_with_paimon(
                    RetainedAudit {
                        retained_bytes: actual.physical_structure_retained_bytes,
                        ..RetainedAudit::default()
                    },
                    changed
                )
                .is_err()
        );
    }
}
