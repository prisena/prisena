//! Resolve a member's exact source once; never retain its parent arena in the queue.
use super::*;
use prisena_parquet::ParquetSourceWitness;
use remote_access::DeferredS3Object;

pub struct PreparedMemberOpen {
    source: MemberSource,
}
enum MemberSource {
    Parquet(ParquetSourceWitness),
    LocalFormat {
        path: PathBuf,
        stamp: FileStamp,
        format: RemoteStandaloneFormat,
    },
    Remote {
        object: Box<DeferredS3Object>,
        key: String,
        format: Option<RemoteStandaloneFormat>,
    },
}
impl PreparedMemberOpen {
    pub fn startup_format_id(&self) -> Option<&'static str> {
        match &self.source {
            MemberSource::Parquet(_) | MemberSource::Remote { format: None, .. } => Some("parquet"),
            MemberSource::LocalFormat { .. }
            | MemberSource::Remote {
                format: Some(_), ..
            } => None,
        }
    }

    pub fn access_intent(&self) -> Option<SessionAccessIntent> {
        match &self.source {
            MemberSource::Remote { object, .. } => Some(object.access_intent()),
            _ => None,
        }
    }
    pub fn source_name(&self) -> String {
        match &self.source {
            MemberSource::Parquet(w) => w
                .path()
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            MemberSource::LocalFormat { path, .. } => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            MemberSource::Remote { object, .. } => object.source_name(),
        }
    }
}
fn format_source(source: &FormatFileSessionSource, format: RemoteStandaloneFormat) -> MemberSource {
    match source {
        FormatFileSessionSource::Local { path, stamp } => MemberSource::LocalFormat {
            path: path.clone(),
            stamp: *stamp,
            format,
        },
        FormatFileSessionSource::Remote {
            object,
            relative_key,
            ..
        } => MemberSource::Remote {
            object: Box::new(object.defer_open()),
            key: relative_key.clone(),
            format: Some(format),
        },
    }
}
pub async fn prepare_member_open(
    state: &Workbench,
    session_id: &str,
    reference: &str,
) -> CommandResult<PreparedMemberOpen> {
    let parent = inspection_session(state, session_id).await?;
    let source = match &parent {
        InspectionSession::Paimon(s) => {
            if let Some(child) = s.orc_children.get(reference) {
                format_source(&child.source, RemoteStandaloneFormat::Orc)
            } else if let Some(child) = s.avro_children.get(reference) {
                format_source(&child.source, RemoteStandaloneFormat::Avro)
            } else {
                let subject = s.format.parquet_subject(reference)?;
                match &s.source {
                    PaimonSessionSource::Local => MemberSource::Parquet(subject.source_witness()),
                    PaimonSessionSource::Remote {
                        closure,
                        table_relative_prefix,
                        ..
                    } => {
                        let relative = s.format.remote_file_path(reference)?;
                        let object = closure
                            .bound_object(&relative)
                            .map_err(|e| e.to_string())?
                            .defer_open();
                        let key = if table_relative_prefix.is_empty() {
                            relative
                        } else {
                            format!("{table_relative_prefix}/{relative}")
                        };
                        MemberSource::Remote {
                            object: Box::new(object),
                            key,
                            format: None,
                        }
                    }
                }
            }
        }
        InspectionSession::Iceberg(s) => {
            if let Some(child) = s.orc_children.get(reference) {
                format_source(&child.source, RemoteStandaloneFormat::Orc)
            } else if let Some(child) = s.avro_children.get(reference) {
                format_source(&child.source, RemoteStandaloneFormat::Avro)
            } else {
                let child = s
                    .parquet_children
                    .get(reference)
                    .ok_or("No admitted Parquet member for this reference")?;
                match &s.source {
                    IcebergSessionSource::Local { .. } => {
                        MemberSource::Parquet(child.subject.source_witness())
                    }
                    IcebergSessionSource::Remote { closure, .. } => {
                        let member = s
                            .format
                            .resolve_remote_member(reference)
                            .map_err(|e| e.to_string())?;
                        let (key, object) = closure
                            .bound_object_for_location(&member.location)
                            .map_err(|e| e.to_string())?;
                        MemberSource::Remote {
                            object: Box::new(object.defer_open()),
                            key,
                            format: None,
                        }
                    }
                }
            }
        }
        InspectionSession::Delta(s) => {
            let subject = s.parquet_subject(reference)?;
            match &s.source {
                DeltaSessionSource::Local { .. } => MemberSource::Parquet(subject.source_witness()),
                DeltaSessionSource::Remote { closure, .. } => {
                    let relative = s.remote_member_path(reference)?;
                    let object = closure.bound_object(&relative).map_err(|e| e.to_string())?;
                    MemberSource::Remote {
                        object: Box::new(object.defer_open()),
                        key: closure.mount_relative_key(&relative),
                        format: None,
                    }
                }
            }
        }
        InspectionSession::Hudi(s) => {
            let subject = s.parquet_subject(reference)?;
            match &s.source {
                HudiSessionSource::Local { .. } => MemberSource::Parquet(subject.source_witness()),
                HudiSessionSource::Remote { closure, .. } => {
                    let member = s
                        .format
                        .active_base_file(reference)
                        .map_err(|e| e.to_string())?;
                    let object = closure
                        .bound_object(&member.relative_path)
                        .map_err(|e| e.to_string())?;
                    MemberSource::Remote {
                        object: Box::new(object.defer_open()),
                        key: closure.mount_relative_key(&member.relative_path),
                        format: None,
                    }
                }
            }
        }
        _ => return Err("This Session is not a table-format target".into()),
    };
    Ok(PreparedMemberOpen { source })
}
pub async fn open_prepared_member(
    state: &Workbench,
    prepared: PreparedMemberOpen,
    request: OpenRequest,
    lease: Option<AccessLease>,
) -> CommandResult<FileOverview> {
    let policy = request.admit(state).await?;
    let local_attempt = if matches!(prepared.source, MemberSource::Parquet(_)) {
        Some(begin_local_parquet_open_attempt(state, request.clone(), policy.clone()).await?)
    } else {
        None
    };
    let generic_attempt = if local_attempt.is_none() {
        Some(begin_open_attempt(state, request.clone(), policy).await?)
    } else {
        None
    };
    let attempt = local_attempt
        .as_ref()
        .map(|a| &a.attempt)
        .or(generic_attempt.as_ref())
        .ok_or("Missing admitted capture")?;
    let number = state.session_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let result = async {
        let (session, audit) = match prepared.source {
            MemberSource::Parquet(witness) => {
                witness.ensure_unchanged()?;
                let (session, audit) = stage_standalone_parquet_session(
                    witness.path().to_path_buf(),
                    number,
                    local_attempt
                        .as_ref()
                        .ok_or("Missing standalone Parquet admission")?,
                )
                .await?;
                witness.ensure_unchanged()?;
                if !witness.matches(&session.subject) {
                    return Err("The selected member changed while opening".into());
                }
                (InspectionSession::Parquet(Box::new(session)), audit)
            }
            MemberSource::LocalFormat {
                path,
                stamp,
                format,
            } => {
                let check = || -> CommandResult<()> {
                    let meta = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
                    if !meta.is_file()
                        || meta.file_type().is_symlink()
                        || file_stamp(&meta)? != stamp
                    {
                        return Err("The selected member changed while waiting to open".into());
                    }
                    Ok(())
                };
                check()?;
                let result = match format {
                    RemoteStandaloneFormat::Orc => {
                        stage_orc_session(path.clone(), number, &attempt.policy, &attempt.runtime)
                            .await
                            .map(|(s, a)| (InspectionSession::Orc(Arc::new(s)), a))
                    }
                    RemoteStandaloneFormat::Avro => {
                        stage_avro_session(path.clone(), number, &attempt.policy, &attempt.runtime)
                            .await
                            .map(|(s, a)| (InspectionSession::Avro(Arc::new(s)), a))
                    }
                    RemoteStandaloneFormat::Csv => return Err("Table member cannot be CSV".into()),
                }?;
                check()?;
                result
            }
            MemberSource::Remote {
                object,
                key,
                format,
            } => {
                let scope = object
                    .bind(lease.ok_or("Remote member Open requires freshly acquired access")?)
                    .map_err(|e| e.to_string())?;
                if let Some(format) = format {
                    stage_remote_format_session_with_typed_error(RemoteFormatStageRequest {
                        expected: Some(*object),
                        scope,
                        relative_key: key,
                        session_number: number,
                        format,
                        policy: &attempt.policy,
                        runtime: &attempt.runtime,
                        cancellation: attempt.remote_cancellation.clone(),
                        remote_progress: &attempt.remote_progress,
                        error_scope: request.id().to_owned(),
                    })
                    .await
                    .map_err(|e| e.to_string())?
                } else {
                    let (s, a) =
                        stage_remote_parquet_session_with_typed_error(RemoteParquetStageRequest {
                            expected: Some(*object),
                            scope,
                            relative_key: key,
                            session_number: number,
                            policy: &attempt.policy,
                            runtime: &attempt.runtime,
                            cancellation: attempt.remote_cancellation.clone(),
                            remote_progress: &attempt.remote_progress,
                            error_scope: request.id().to_owned(),
                        })
                        .await
                        .map_err(|e| e.to_string())?;
                    (InspectionSession::Parquet(Box::new(s)), a)
                }
            }
        };
        publish_open(state, attempt, session, PublicationAudit::parquet(audit)).await
    }
    .await;
    settle_open_result(state, attempt, result).await
}

/// The prepared member seam, driven the way the shell drives it.
///
/// Tests reached the retired single-attempt member pair because it took one
/// call. This keeps that convenience without keeping a second pipeline that
/// pins the parent arena across an unbounded queue wait. It is deliberately not
/// part of the public surface: a real caller registers its request before
/// selection, and only then can it honour a cancellation that arrives before
/// dispatch.
#[cfg(test)]
pub(crate) async fn open_member_as_target_for_test(
    state: &Workbench,
    session_id: &str,
    reference: &str,
    lease: Option<AccessLease>,
) -> CommandResult<FileOverview> {
    let prepared = prepare_member_open(state, session_id, reference).await?;
    let request = new_open_request(state, None)?;
    let result = open_prepared_member(state, prepared, request.clone(), lease).await;
    request.finish(&result).await;
    result
}
