mod arguments;
mod control;
#[cfg(all(test, target_os = "macos"))]
mod native_tests;
mod payload;
mod report;
mod source;
mod timing;

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use prisena_core::{LocalSourceSelection, PrivateFormatPayload, WorkerPresentationBinding};
use prisena_format_plugin_contract::{
    CapabilityDirectoryRootStatusV1, FormatCapabilityDirectoryV1, OperationClassV1,
    PlatformIdentity, QualifiedFunctionImplementationV1, WORKER_EXECUTABLE_NAME,
    WorkerAvailabilityStatusV1,
};
use prisena_format_plugin_host::{
    FormatCapabilitySupervisor, describe_worker_binary_cancellable, worker_executable_beside,
};
use prisena_plugin_harness::{HarnessError, HostedWorker, consume_evidence, submit_open};
use serde_json::Value;

use self::arguments::{Action, Arguments, USAGE};
use self::control::Control;
use self::report::{CliError, Report, Scope, Step, attach_log, log_sequence};
use self::timing::StepTiming;

fn main() -> ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let json = args.iter().any(|arg| arg == "--json");
    let (report, timeline) = match arguments::parse(args) {
        Ok(options) => (run(&options), options.timeline),
        Err(message) => {
            let mut report = Report::default();
            report.fail(
                Scope {
                    stage: "arguments",
                    ..Default::default()
                },
                CliError::usage(message),
            );
            (report, false)
        }
    };
    if let Err(error) = report.write(json, timeline) {
        // A pipe closed by the caller still lets the Session finish cleanup
        // before the CLI returns.
        let _ = writeln!(
            io::stderr().lock(),
            "prisena-plugin could not write its report: {error}"
        );
        return ExitCode::FAILURE;
    }
    ExitCode::from(report.exit_code)
}

fn run(options: &Arguments) -> Report {
    let mut report = Report::default();
    let mut scope = Scope {
        stage: "arguments",
        ..Default::default()
    };
    let result = run_with_report(options, &mut report, &mut scope);
    if let Err(error) = result {
        report.fail(scope, error);
    }
    report
}

fn run_with_report(
    options: &Arguments,
    report: &mut Report,
    scope: &mut Scope,
) -> Result<(), CliError> {
    let control = Control::new(options.timeout)?;
    scope.stage = "describe";
    let worker = worker_path(options.worker.as_deref())?;
    control.check()?;
    let platform = PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    };
    let description =
        describe_worker_binary_cancellable(&worker, &platform, control.cancellation());
    control.check()?;
    let supervisor = if options.inherit_stderr {
        FormatCapabilitySupervisor::with_harness_stderr(description, options.developer_detail)
            .map_err(|error| {
                scope.stage = "startup";
                CliError::message("workerLaunchFailed", "worker-stderr", error.to_string())
            })?
    } else {
        FormatCapabilitySupervisor::with_developer_detail(description, options.developer_detail)
    };
    let directory = supervisor.read_directory().map_err(|error| {
        CliError::message("workerUnavailable", "directory", format!("{error:?}"))
    })?;
    if directory.root.status != CapabilityDirectoryRootStatusV1::Ready {
        return Err(directory
            .root
            .diagnostics
            .first()
            .map(CliError::from_startup)
            .unwrap_or_else(|| CliError::code("workerUnavailable", "describe")));
    }
    scope.stage = "selection";
    scope.timing = StepTiming::start();
    let (source, open) = source::select(options, &supervisor, &directory)?;
    control.check()?;
    scope.stage = "startup";
    scope.operation_key = Some(open.operation_key().into());
    let hosted =
        match HostedWorker::spawn_selected(supervisor.clone(), &open, Some(control.cancellation()))
        {
            Ok(hosted) => hosted,
            Err(error) => {
                let error = control
                    .check()
                    .err()
                    .or_else(|| startup_failure(&supervisor, open.entry_reference()))
                    .unwrap_or_else(|| error.into());
                report.fail(scope.clone(), error);
                attach_log(
                    report.failure.as_mut().unwrap(),
                    &supervisor,
                    open.entry_reference(),
                    None,
                    None,
                    false,
                );
                return Ok(());
            }
        };
    let spawned = hosted.spawned().expect("supervised Worker");
    report.worker = Some(WorkerPresentationBinding {
        worker_group_id: open.worker_group_id().into(),
        entry_reference: spawned.entry_reference.clone(),
        epoch_reference: spawned.epoch_reference.clone(),
    });
    let result = run_session(
        &hosted,
        &directory,
        &control,
        options,
        (source, open.function_id()),
        scope,
        report,
    );
    if let Err(error) = result {
        report.fail(scope.clone(), error);
        attach_log(
            report.failure.as_mut().unwrap(),
            &supervisor,
            &spawned.entry_reference,
            Some(&spawned.epoch_reference),
            Some(&hosted.workbench),
            !hosted.connection.is_live(),
        );
        if options.developer_detail {
            report.development_log = report::development_log(
                &supervisor,
                report.worker.as_ref().expect("supervised Worker binding"),
                &hosted.workbench,
                report
                    .failure
                    .as_ref()
                    .and_then(|failure| failure.worker_log.as_ref()),
            );
        }
    }
    // Drop fences the Workbench and drains/reaps the selected Worker before
    // the caller can observe the report or use its exit code.
    drop(hosted);
    Ok(())
}

fn worker_path(worker: Option<&Path>) -> Result<PathBuf, CliError> {
    if let Some(path) = worker {
        return std::path::absolute(path).map_err(|error| {
            CliError::message(
                "missingWorkerArtifact",
                WORKER_EXECUTABLE_NAME,
                error.to_string(),
            )
        });
    }
    std::env::current_exe()
        .ok()
        .as_deref()
        .and_then(worker_executable_beside)
        .ok_or_else(|| CliError::code("missingWorkerArtifact", WORKER_EXECUTABLE_NAME))
}

fn startup_failure(supervisor: &FormatCapabilitySupervisor, entry: &str) -> Option<CliError> {
    supervisor
        .read_directory()
        .ok()?
        .workers
        .iter()
        .find(|worker| {
            worker.entry_reference == entry && worker.status == WorkerAvailabilityStatusV1::Failed
        })?
        .diagnostics
        .first()
        .map(CliError::from_startup)
}

struct Session<'a> {
    hosted: &'a HostedWorker,
    control: &'a Control,
    directory: &'a FormatCapabilityDirectoryV1,
    worker: &'a WorkerPresentationBinding,
    handle: String,
    source_revision: String,
}

fn run_session(
    hosted: &HostedWorker,
    directory: &FormatCapabilityDirectoryV1,
    control: &Control,
    options: &Arguments,
    opening: (LocalSourceSelection<'_>, &str),
    scope: &mut Scope,
    report: &mut Report,
) -> Result<(), CliError> {
    let (source, open_function) = opening;
    let worker = report.worker.clone().expect("supervised Worker binding");
    let spawned = hosted.spawned().expect("supervised Worker");
    let supervisor = &spawned.supervisor;
    let operation = &spawned.open_operation;
    scope.stage = "open";
    let job = control.rpc(supervisor, || {
        let bytes = serde_json::to_vec(&options.request)?;
        submit_open(&hosted.workbench, operation, "open-cli", source, &bytes)
    })?;
    scope.job_id = Some(job.clone());
    control.await_job(&hosted.workbench, &job, &mut scope.timing)?;
    let opened = control.claim(hosted, &job, &mut scope.timing, |result| {
        payload::open(&result)
    })?;
    let attachment = opened
        .receipt
        .attachment
        .ok_or(HarnessError::InvalidReply("Open Session attachment"))?;
    if attachment.worker != worker {
        return Err(HarnessError::InvalidReply("Open Worker binding").into());
    }
    scope.timing.finish();
    report.steps.push(Step {
        kind: "open",
        function_id: open_function.into(),
        operation_key: operation.to_owned(),
        job_id: scope.job_id.take(),
        result: opened.payload.summary,
        timing: std::mem::take(&mut scope.timing),
    });
    let session = Session {
        hosted,
        control,
        directory,
        worker: &worker,
        handle: attachment.session_handle.clone(),
        source_revision: opened.payload.source_revision,
    };
    report.session = Some(attachment);
    for action in &options.steps {
        *scope = Scope::default();
        report.steps.push(session.step(action, scope)?);
    }
    if options.developer_detail {
        report.development_log =
            report::development_log(supervisor, &worker, &hosted.workbench, None);
    }
    *scope = Scope {
        stage: "release",
        ..Default::default()
    };
    control.rpc(supervisor, || hosted.release_file(&session.handle))?;
    Ok(())
}

impl Session<'_> {
    fn step(&self, action: &Action, scope: &mut Scope) -> Result<Step, CliError> {
        scope.stage = "selection";
        scope.timing = StepTiming::start();
        self.control.check()?;
        let selected = self
            .directory
            .implementations
            .iter()
            .filter(|implementation| implementation.worker_group_id == self.worker.worker_group_id);
        let (kind, implementation, result) = match action {
            Action::Page(selector, request) => {
                let operation = find_document(selected, selector)?;
                let result = self.document(
                    operation,
                    serde_json::to_vec(request),
                    scope,
                    payload::document,
                )?;
                ("page", operation, result)
            }
            Action::Rows(selector, request) => {
                let operation = find_document(selected, selector)?;
                let result =
                    self.document(operation, serde_json::to_vec(request), scope, |bytes| {
                        payload::rows(bytes, request)
                    })?;
                ("rows", operation, result)
            }
            Action::Sql(sql) => {
                let mut query = selected.filter(|implementation| {
                    implementation.class == OperationClassV1::EngineExecution
                });
                let operation = query
                    .next()
                    .ok_or_else(|| CliError::code("queryUnavailable", "session"))?;
                if query.next().is_some() {
                    return Err(CliError::code("ambiguousOperation", "query"));
                }
                ("query", operation, self.query(operation, sql, scope)?)
            }
        };
        scope.timing.finish();
        Ok(Step {
            kind,
            function_id: implementation.function_id.clone(),
            operation_key: implementation.operation_key.clone(),
            job_id: scope.job_id.take(),
            result,
            timing: std::mem::take(&mut scope.timing),
        })
    }

    fn document(
        &self,
        operation: &QualifiedFunctionImplementationV1,
        payload: serde_json::Result<Vec<u8>>,
        scope: &mut Scope,
        decode: impl FnOnce(Vec<u8>) -> Result<Value, HarnessError>,
    ) -> Result<Value, CliError> {
        let bytes = payload.map_err(HarnessError::from)?;
        let supervisor = &self.hosted.spawned().expect("supervised Worker").supervisor;
        scope.operation_key = Some(operation.operation_key.clone());
        if operation.class == OperationClassV1::LiveRead {
            scope.stage = "liveRead";
            let job = self.control.rpc(supervisor, || {
                self.hosted
                    .submit_live_read(&operation.operation_key, &self.handle, &bytes)
            })?;
            scope.job_id = Some(job.clone());
            self.control
                .await_job(&self.hosted.workbench, &job, &mut scope.timing)?;
            let result = self
                .control
                .claim(self.hosted, &job, &mut scope.timing, |result| {
                    decode(result.private_result)
                })?;
            Ok(result.payload)
        } else {
            scope.stage = "projection";
            scope.after_sequence = log_sequence(supervisor, self.worker);
            self.control.rpc(supervisor, || {
                let payload = PrivateFormatPayload::new(bytes)?;
                let reply = self.hosted.workbench.project_retained(
                    &operation.operation_key,
                    &self.handle,
                    payload,
                )?;
                let bytes = reply.into_bytes();
                scope.timing.record_result_bytes(bytes.len());
                decode(bytes)
            })
        }
    }

    fn query(
        &self,
        operation: &QualifiedFunctionImplementationV1,
        sql: &str,
        scope: &mut Scope,
    ) -> Result<Value, CliError> {
        scope.stage = "query";
        scope.operation_key = Some(operation.operation_key.clone());
        let supervisor = &self.hosted.spawned().expect("supervised Worker").supervisor;
        let job = self.control.rpc(supervisor, || {
            self.hosted
                .submit_query(&operation.function_id, &self.handle, sql, "collect")
        })?;
        scope.job_id = Some(job.clone());
        self.control
            .await_job(&self.hosted.workbench, &job, &mut scope.timing)?;
        let result = self
            .control
            .claim(self.hosted, &job, &mut scope.timing, |result| {
                let summary = payload::query(&result, sql, &self.source_revision)?;
                let segment = &result
                    .query_run
                    .as_ref()
                    .ok_or(HarnessError::InvalidReply("Run envelope"))?
                    .evidence_segment;
                consume_evidence(&self.hosted.workbench, &job, segment, |_| {
                    if self.control.cancellation().is_cancelled() {
                        return Err(HarnessError::InvalidReply("Run Evidence canceled"));
                    }
                    Ok(())
                })?;
                Ok(summary)
            })?;
        Ok(result.payload)
    }
}

fn find_document<'a>(
    implementations: impl Iterator<Item = &'a QualifiedFunctionImplementationV1>,
    selector: &str,
) -> Result<&'a QualifiedFunctionImplementationV1, CliError> {
    implementations
        .filter(|operation| {
            matches!(
                operation.class,
                OperationClassV1::RetainedProjection | OperationClassV1::LiveRead
            )
        })
        .find(|operation| operation.operation_key == selector || operation.function_id == selector)
        .ok_or_else(|| CliError::message("unknownOperation", "document-function", selector))
}
