use super::*;
use std::sync::Barrier;
use std::time::{Duration, Instant};

fn spec() -> GenerationSpec {
    GenerationSpec {
        scale_factor: ScaleFactor::Tiny,
        tables: vec![TpchTable::Region],
        formats: vec![OutputFormat::Parquet],
        format_options: crate::FormatOptions::default(),
    }
}

fn fake_output(staging: &Path) -> Result<Vec<WrittenTarget>> {
    fs::create_dir(staging.join("parquet")).map_err(directory_error)?;
    fs::write(staging.join("parquet/region.parquet"), b"owned test output")
        .map_err(directory_error)?;
    Ok(vec![WrittenTarget {
        table: TpchTable::Region,
        format: OutputFormat::Parquet,
        relative_path: "parquet/region.parquet".into(),
        open_relative_path: "parquet/region.parquet".into(),
        row_count: 5,
        byte_count: 17,
    }])
}

fn with_executor(
    execute: impl Fn(
        &GenerationSpec,
        &Path,
        &Path,
        Option<&JavaRuntime>,
        &dyn GenerationObserver,
    ) -> Result<Vec<WrittenTarget>>
    + Send
    + Sync
    + 'static,
) -> GeneratorRuntime {
    GeneratorRuntime {
        registry: Arc::new(Mutex::new(Registry::default())),
        execute: Arc::new(move |spec, stage, published, java, _orc, observer| {
            execute(spec, stage, published, java, observer)
        }),
    }
}

fn settled(runtime: &GeneratorRuntime, owner: &str) -> GenerationSnapshot {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let snapshot = runtime.state(owner).expect("retained job");
        if snapshot.phase.is_terminal() && lock(&runtime.registry).active.is_none() {
            return snapshot;
        }
        assert!(
            Instant::now() < deadline,
            "generation did not settle: {snapshot:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn start(
    runtime: &GeneratorRuntime,
    owner: &str,
    directory: &Path,
    name: &str,
) -> Result<GenerationSnapshot> {
    runtime.start(
        owner,
        spec(),
        name.into(),
        OutputDirectoryAuthorization::new(directory.into())?,
    )
}

#[test]
fn strict_request_validation_precedes_output_creation() {
    for name in [
        "",
        ".",
        "..",
        "../escape",
        "/absolute",
        "a/b",
        "a\\b",
        " a",
        "a ",
        "-bad",
        "é",
    ] {
        assert_eq!(
            validate_directory_name(name).unwrap_err().code,
            "invalidRequest"
        );
    }
    assert!(validate_directory_name("tpch-0.01-20260903_1800").is_ok());
    assert!(validate_directory_name(&"a".repeat(81)).is_err());
    let mut selection = spec();
    selection.tables.push(TpchTable::Region);
    assert!(selection.validate().is_err());
    selection.tables.clear();
    assert!(selection.validate().is_err());
    assert!(serde_json::from_str::<ScaleFactor>("\"0.02\"").is_err());
    assert!(serde_json::from_str::<StartGenerationRequest>(r#"{"destination":{"kind":"selected","directoryId":"x","path":"/tmp"},"directoryName":"test","scaleFactor":"0.001","tables":["region"],"formats":["parquet"]}"#).is_err());
}

#[test]
fn publication_is_complete_owner_scoped_and_never_overwrites() {
    let directory = tempfile::tempdir().unwrap();
    let runtime = with_executor(|_, stage, _, _, _| fake_output(stage));
    start(&runtime, "window-a", directory.path(), "result").unwrap();
    let snapshot = settled(&runtime, "window-a");
    assert_eq!(snapshot.phase, GenerationPhase::Completed);
    assert_eq!(snapshot.completed_outputs, 1);
    assert_eq!(snapshot.outputs.len(), 1);
    let output = runtime
        .target("window-a", &snapshot.job_id, &snapshot.outputs[0].output_id)
        .unwrap();
    assert!(
        output
            .path
            .starts_with(directory.path().canonicalize().unwrap().join("result"))
    );
    assert!(
        runtime
            .target("window-b", &snapshot.job_id, &snapshot.outputs[0].output_id)
            .is_err()
    );
    assert!(
        runtime
            .target("window-a", &snapshot.job_id, "invented")
            .is_err()
    );
    assert_eq!(
        start(&runtime, "window-a", directory.path(), "result")
            .unwrap_err()
            .code,
        "nameConflict"
    );
    assert_eq!(fs::read(output.path).unwrap(), b"owned test output");
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    let json = serde_json::to_value(snapshot).unwrap();
    assert!(json.get("currentTable").unwrap().is_null());
    assert!(json.get("error").unwrap().is_null());
}

#[test]
fn accepted_cancel_waits_for_worker_then_removes_only_staging() {
    let directory = tempfile::tempdir().unwrap();
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));
    let enter_worker = entered.clone();
    let release_worker = release.clone();
    let runtime = with_executor(move |_, stage, _, _, observer| {
        let written = fake_output(stage)?;
        enter_worker.wait();
        release_worker.wait();
        observer.checkpoint()?;
        Ok(written)
    });
    let initial = start(&runtime, "window-a", directory.path(), "result").unwrap();
    entered.wait();
    assert!(!directory.path().join("result").exists());
    assert!(runtime.state("window-a").unwrap().outputs.is_empty());
    assert_eq!(
        runtime.cancel("window-a", &initial.job_id).unwrap().phase,
        GenerationPhase::Canceling
    );
    assert_eq!(
        start(&runtime, "window-b", directory.path(), "other")
            .unwrap_err()
            .code,
        "busy"
    );
    release.wait();
    assert_eq!(
        settled(&runtime, "window-a").phase,
        GenerationPhase::Canceled
    );
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn name_created_during_generation_wins_without_being_replaced() {
    let directory = tempfile::tempdir().unwrap();
    let runtime = with_executor(|_, stage, published, _, _| {
        let written = fake_output(stage)?;
        fs::create_dir(published).map_err(directory_error)?;
        fs::write(published.join("existing"), b"keep me").map_err(directory_error)?;
        Ok(written)
    });
    start(&runtime, "window-a", directory.path(), "result").unwrap();
    let snapshot = settled(&runtime, "window-a");
    assert_eq!(snapshot.phase, GenerationPhase::Failed);
    assert_eq!(snapshot.error.unwrap().code, "nameConflict");
    assert_eq!(
        fs::read(directory.path().join("result/existing")).unwrap(),
        b"keep me"
    );
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn directory_replacement_and_cross_window_tokens_are_rejected() {
    let parent = tempfile::tempdir().unwrap();
    let path = parent.path().join("chosen");
    fs::create_dir(&path).unwrap();
    let runtime = GeneratorRuntime::default();
    let token = runtime.select_directory("window-a", path.clone()).unwrap();
    assert!(
        runtime
            .selected_directory("window-b", &token.directory_id)
            .is_err()
    );
    let authorization = runtime
        .selected_directory("window-a", &token.directory_id)
        .unwrap();
    fs::rename(&path, parent.path().join("moved")).unwrap();
    fs::create_dir(&path).unwrap();
    assert_eq!(
        runtime
            .start("window-a", spec(), "result".into(), authorization)
            .unwrap_err()
            .code,
        "destinationChanged"
    );
    assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
}

#[test]
fn window_close_cancels_and_cannot_publish_a_late_result() {
    let directory = tempfile::tempdir().unwrap();
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));
    let enter_worker = entered.clone();
    let release_worker = release.clone();
    let runtime = with_executor(move |_, stage, _, _, _| {
        let outputs = fake_output(stage)?;
        enter_worker.wait();
        release_worker.wait();
        Ok(outputs)
    });
    start(&runtime, "window-a", directory.path(), "result").unwrap();
    entered.wait();
    runtime.close_window("window-a");
    assert!(runtime.state("window-a").is_none());
    release.wait();
    let deadline = Instant::now() + Duration::from_secs(5);
    while lock(&runtime.registry).active.is_some() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn failure_or_panicking_writer_cleans_unpublished_output() {
    for panics in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let runtime = with_executor(move |_, stage, _, _, _| {
            let _ = fake_output(stage)?;
            assert!(!panics, "simulated writer panic");
            Err(GenerationError::new(
                "writeFailed",
                "simulated writer failure",
            ))
        });
        start(&runtime, "window-a", directory.path(), "result").unwrap();
        let snapshot = settled(&runtime, "window-a");
        assert_eq!(snapshot.phase, GenerationPhase::Failed);
        assert!(snapshot.outputs.is_empty());
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
    }
}

#[test]
fn cleanup_refuses_replaced_staging_symlink() {
    use std::os::unix::fs::symlink;
    let parent = tempfile::tempdir().unwrap();
    let directory = parent.path().join("destination");
    let outside = parent.path().join("outside");
    fs::create_dir(&directory).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("existing"), b"keep me").unwrap();
    let runtime = with_executor(move |_, stage, _, _, _| {
        fs::rename(stage, stage.with_extension("moved")).map_err(directory_error)?;
        symlink(&outside, stage).map_err(directory_error)?;
        Err(GenerationError::new("writeFailed", "simulated replacement"))
    });
    start(&runtime, "window-a", &directory, "result").unwrap();
    let snapshot = settled(&runtime, "window-a");
    assert_eq!(snapshot.error.unwrap().code, "cleanupFailed");
    assert_eq!(
        fs::read(parent.path().join("outside/existing")).unwrap(),
        b"keep me"
    );
    assert!(!directory.join("result").exists());
}

#[test]
fn closing_an_idle_window_rejects_already_authorized_late_start_and_picker() {
    let directory = tempfile::tempdir().unwrap();
    let runtime = with_executor(|_, stage, _, _, _| fake_output(stage));
    let selected = runtime
        .select_directory("window-a", directory.path().into())
        .unwrap();
    let authorized = runtime
        .selected_directory("window-a", &selected.directory_id)
        .unwrap();
    let release = Arc::new(Barrier::new(3));
    let start_runtime = runtime.clone();
    let start_release = release.clone();
    let late_start = std::thread::spawn(move || {
        start_release.wait();
        start_runtime.start("window-a", spec(), "late-result".into(), authorized)
    });
    let picker_runtime = runtime.clone();
    let picker_release = release.clone();
    let picked_path = directory.path().to_path_buf();
    let late_picker = std::thread::spawn(move || {
        picker_release.wait();
        picker_runtime.select_directory("window-a", picked_path)
    });

    // Mirrors native CloseRequested before either queued completion reaches
    // the registry. No registered job does not mean admission is still valid.
    assert!(!runtime.begin_close_window("window-a"));
    runtime.drain_window("window-a");
    release.wait();
    assert_eq!(late_start.join().unwrap().unwrap_err().code, "notFound");
    assert_eq!(late_picker.join().unwrap().unwrap_err().code, "notFound");
    assert!(runtime.state("window-a").is_none());
    assert!(
        runtime
            .selected_directory("window-a", &selected.directory_id)
            .is_err()
    );
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
    // The revoked native label never revives, while another Window may work.
    assert_eq!(
        start(&runtime, "window-a", directory.path(), "still-closed")
            .unwrap_err()
            .code,
        "notFound"
    );
    start(&runtime, "window-b", directory.path(), "other-window").unwrap();
    assert_eq!(
        settled(&runtime, "window-b").phase,
        GenerationPhase::Completed
    );
}

#[test]
fn close_requested_keeps_canceling_snapshot_until_the_worker_drains() {
    let directory = tempfile::tempdir().unwrap();
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));
    let enter_worker = entered.clone();
    let release_worker = release.clone();
    let runtime = with_executor(move |_, stage, _, _, _| {
        let outputs = fake_output(stage)?;
        enter_worker.wait();
        release_worker.wait();
        Ok(outputs)
    });
    start(&runtime, "window-a", directory.path(), "result").unwrap();
    entered.wait();
    assert!(runtime.begin_close_window("window-a"));
    assert_eq!(
        runtime.state("window-a").unwrap().phase,
        GenerationPhase::Canceling
    );
    assert!(runtime.state("window-a").unwrap().outputs.is_empty());
    assert_eq!(
        start(&runtime, "window-a", directory.path(), "late")
            .unwrap_err()
            .code,
        "notFound"
    );

    let (drained_tx, drained_rx) = std::sync::mpsc::channel();
    let draining = runtime.clone();
    let drainer = std::thread::spawn(move || {
        draining.drain_window("window-a");
        drained_tx.send(()).unwrap();
    });
    assert_eq!(
        drained_rx.recv_timeout(Duration::from_millis(30)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    );
    assert_eq!(
        runtime.state("window-a").unwrap().phase,
        GenerationPhase::Canceling
    );
    release.wait();
    drained_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    drainer.join().unwrap();
    assert!(runtime.state("window-a").is_none());
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
    assert!(!runtime.begin_close_window("window-a"));
}

#[test]
fn idle_exit_fences_late_starts_and_picker_completions_for_every_owner() {
    let directory = tempfile::tempdir().unwrap();
    let runtime = with_executor(|_, stage, _, _, _| fake_output(stage));
    let authorization = OutputDirectoryAuthorization::new(directory.path().into()).unwrap();
    assert!(!runtime.begin_shutdown());
    assert!(!runtime.has_active_generation());
    assert_eq!(
        runtime
            .start("not-yet-registered", spec(), "late".into(), authorization)
            .unwrap_err()
            .code,
        "busy"
    );
    assert_eq!(
        runtime
            .select_directory("not-yet-registered", directory.path().into())
            .unwrap_err()
            .code,
        "busy"
    );
    runtime.shutdown();
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn quit_elects_one_drainer_and_waits_for_active_work_to_stop() {
    let directory = tempfile::tempdir().unwrap();
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));
    let enter_worker = entered.clone();
    let release_worker = release.clone();
    let runtime = with_executor(move |_, stage, _, _, _| {
        let outputs = fake_output(stage)?;
        enter_worker.wait();
        release_worker.wait();
        Ok(outputs)
    });
    start(&runtime, "window-a", directory.path(), "result").unwrap();
    entered.wait();
    assert!(runtime.begin_shutdown());
    assert!(!runtime.begin_shutdown());
    assert_eq!(
        runtime.state("window-a").unwrap().phase,
        GenerationPhase::Canceling
    );
    assert_eq!(
        start(&runtime, "window-b", directory.path(), "late")
            .unwrap_err()
            .code,
        "busy"
    );
    let (drained_tx, drained_rx) = std::sync::mpsc::channel();
    let draining = runtime.clone();
    let drainer = std::thread::spawn(move || {
        draining.shutdown();
        drained_tx.send(()).unwrap();
    });
    assert_eq!(
        drained_rx.recv_timeout(Duration::from_millis(30)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    );
    release.wait();
    drained_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    drainer.join().unwrap();
    assert!(!runtime.has_active_generation());
    assert!(runtime.state("window-a").is_none());
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
    assert!(!runtime.begin_shutdown());
}

#[test]
fn completed_results_survive_late_cancel_and_only_closing_revokes_the_owner() {
    let directory = tempfile::tempdir().unwrap();
    let runtime = with_executor(|_, stage, _, _, _| fake_output(stage));
    start(&runtime, "window-a", directory.path(), "first").unwrap();
    let first = settled(&runtime, "window-a");
    assert_eq!(
        runtime.cancel("window-a", &first.job_id).unwrap().phase,
        GenerationPhase::Completed
    );
    assert!(
        runtime
            .target("window-a", &first.job_id, &first.outputs[0].output_id)
            .is_ok()
    );
    start(&runtime, "window-a", directory.path(), "second").unwrap();
    let second = settled(&runtime, "window-a");
    assert_eq!(second.phase, GenerationPhase::Completed);
    assert!(!runtime.begin_close_window("window-a"));
    assert!(
        runtime
            .target("window-a", &second.job_id, &second.outputs[0].output_id)
            .is_err()
    );
    assert!(
        directory
            .path()
            .join("first/parquet/region.parquet")
            .exists()
    );
    assert!(
        directory
            .path()
            .join("second/parquet/region.parquet")
            .exists()
    );
}
