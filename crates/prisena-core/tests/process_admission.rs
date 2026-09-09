use std::future::{Future, poll_fn};
use std::path::PathBuf;
use std::task::Poll;

use prisena_core::{
    ProcessWorkbenchRuntime, Workbench, cancel_open_attempt, close_inspection_session,
    get_open_attempt, open_parquet_file, open_parquet_file_with_request,
};
use prisena_model::OpenBudgetPolicy;

fn parquet_fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet")
}

fn single_session_windows() -> (Workbench, Workbench) {
    let runtime = ProcessWorkbenchRuntime::default();
    let mut policy = OpenBudgetPolicy::default();
    policy.process.sessions = 1;
    (
        runtime
            .new_window_workbench_with_policy(policy.clone())
            .expect("first Window policy is valid"),
        runtime
            .new_window_workbench_with_policy(policy)
            .expect("second Window policy is valid"),
    )
}

#[tokio::test]
async fn session_limit_is_shared_across_windows_and_close_releases_capacity() {
    let (first_window, second_window) = single_session_windows();

    let first = open_parquet_file(&first_window, parquet_fixture())
        .await
        .expect("first Window consumes the one process Session slot");
    let error = open_parquet_file(&second_window, parquet_fixture())
        .await
        .err()
        .expect("another Window cannot consume a second process Session slot");
    assert!(error.contains("Session count"), "{error}");

    assert!(close_inspection_session(&first_window, first.session_id()).await);
    let second = open_parquet_file(&second_window, parquet_fixture())
        .await
        .expect("closing the first Window's Session frees the shared slot");
    assert!(close_inspection_session(&second_window, second.session_id()).await);
}

#[tokio::test]
async fn retained_byte_limit_is_shared_across_windows_and_close_releases_capacity() {
    let retained_bytes = measured_parquet_retained_bytes().await;
    let policy = one_parquet_retention_policy(retained_bytes);
    let runtime = ProcessWorkbenchRuntime::default();
    let first_window = runtime
        .new_window_workbench_with_policy(policy.clone())
        .expect("first Window retention policy is valid");
    let second_window = runtime
        .new_window_workbench_with_policy(policy)
        .expect("second Window retention policy is valid");
    let first = open_parquet_file(&first_window, parquet_fixture())
        .await
        .expect("one Parquet account fits the process byte limit");
    let error = open_parquet_file(&second_window, parquet_fixture())
        .await
        .err()
        .expect("two Windows cannot each consume the same process byte allowance");
    assert!(error.contains("retained bytes"), "{error}");

    assert!(close_inspection_session(&first_window, first.session_id()).await);
    let second = open_parquet_file(&second_window, parquet_fixture())
        .await
        .expect("closing a Session releases its process retained bytes");
    assert!(close_inspection_session(&second_window, second.session_id()).await);
}

async fn measured_parquet_retained_bytes() -> u64 {
    // Measure the fixture through the public Open progress contract instead of
    // coupling this test to the representation size or a private ledger.
    let calibration = Workbench::default();
    let measured = open_parquet_file_with_request(
        &calibration,
        parquet_fixture(),
        "measure-retention".to_owned(),
    )
    .await
    .expect("measure a real Parquet Session");
    let progress = serde_json::to_value(
        get_open_attempt(&calibration, "measure-retention".to_owned())
            .await
            .expect("completed Open retains its public progress"),
    )
    .expect("Open progress serializes");
    let retained_bytes = progress["progress"]["retainedBytes"]
        .as_u64()
        .expect("Open reports its retained bytes");
    assert!(retained_bytes > 0);
    assert!(close_inspection_session(&calibration, measured.session_id()).await);

    retained_bytes
}

fn one_parquet_retention_policy(retained_bytes: u64) -> OpenBudgetPolicy {
    let mut policy = OpenBudgetPolicy::default();
    let limit = retained_bytes
        .checked_add(retained_bytes / 2)
        .expect("the fixture fits a one-and-a-half-Session allowance");
    policy.process.retained_bytes = limit;
    policy.process.sessions = 3;
    policy.common.session_retained_bytes = limit;

    // Every format's retained allowance must fit the common Session envelope,
    // even though these Windows only open the Parquet fixture.
    policy.parquet.subject_retained_bytes = limit;
    policy.parquet.footer_bytes = policy.parquet.footer_bytes.min(limit);
    policy.orc.subject_retained_bytes = limit;
    policy.avro.subject_retained_bytes = limit;
    policy.csv.subject_retained_bytes = limit;
    policy.iceberg.remote_closure_retained_bytes = limit;
    policy.delta.remote_closure_retained_bytes = limit;
    policy.hudi.retained_bytes = limit;
    policy.hudi.remote_closure_retained_bytes = limit;
    policy.paimon.current_revision.incremental_retained_bytes = limit;
    policy.paimon.history.incremental_retained_bytes = limit;
    policy.paimon.remote_closure.retained_bytes = limit;
    policy.paimon.physical_structure.retained_bytes = limit;
    policy.validate().expect("small process policy is valid");
    policy
}

#[tokio::test]
async fn full_process_rejects_before_opening_the_selected_source() {
    let (first_window, second_window) = single_session_windows();
    let first = open_parquet_file(&first_window, parquet_fixture())
        .await
        .expect("first Window fills the process Session allowance");
    let missing = tempfile::tempdir().expect("isolated missing target");
    for format in [
        "parquet", "orc", "avro", "csv", "paimon", "iceberg", "delta", "hudi",
    ] {
        let request_id = format!("count-full-before-{format}-source-read");
        let path = missing.path().join(format!("missing.{format}"));
        let result = match format {
            "parquet" => {
                open_parquet_file_with_request(&second_window, path, request_id.clone()).await
            }
            "orc" => {
                prisena_core::open_orc_file_with_request(&second_window, path, request_id.clone())
                    .await
            }
            "avro" => {
                prisena_core::open_avro_file_with_request(&second_window, path, request_id.clone())
                    .await
            }
            "csv" => {
                prisena_core::open_csv_file_with_request(&second_window, path, request_id.clone())
                    .await
            }
            "paimon" => {
                prisena_core::open_paimon_table_directory_with_request(
                    &second_window,
                    path,
                    request_id.clone(),
                )
                .await
            }
            "iceberg" => {
                prisena_core::open_iceberg_metadata_json_with_request(
                    &second_window,
                    path.clone(),
                    path.join("metadata.json"),
                    request_id.clone(),
                )
                .await
            }
            "delta" => {
                prisena_core::open_delta_table_directory_with_request(
                    &second_window,
                    path,
                    request_id.clone(),
                )
                .await
            }
            "hudi" => {
                prisena_core::open_hudi_table_directory_with_request(
                    &second_window,
                    path,
                    request_id.clone(),
                )
                .await
            }
            _ => unreachable!("the fixture matrix names every supported local target"),
        };
        let error = result
            .err()
            .unwrap_or_else(|| panic!("a full process must refuse {format} before source capture"));
        assert!(error.contains("Session count"), "{format}: {error}");
        let request = serde_json::to_value(
            get_open_attempt(&second_window, request_id)
                .await
                .expect("the rejected request remains addressable"),
        )
        .unwrap();
        assert!(
            request["progress"].is_null(),
            "a rejected {format} Open creates no capture readings"
        );
    }
    assert!(close_inspection_session(&first_window, first.session_id()).await);
}

fn hold_blocking_worker() -> (std::sync::mpsc::Sender<()>, tokio::task::JoinHandle<()>) {
    let (release, wait_for_release) = std::sync::mpsc::channel();
    let (started, wait_for_start) = std::sync::mpsc::channel();
    let blocker = tokio::task::spawn_blocking(move || {
        started.send(()).expect("signal occupied blocking worker");
        let _ = wait_for_release.recv();
    });
    wait_for_start.recv().expect("blocking worker has started");
    (release, blocker)
}

#[test]
fn closing_another_window_does_not_enlarge_an_already_started_capture() {
    let executor = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .expect("build a runtime with controllable blocking work");
    executor.block_on(async {
        let retained_bytes = measured_parquet_retained_bytes().await;
        let policy = one_parquet_retention_policy(retained_bytes);
        let runtime = ProcessWorkbenchRuntime::default();
        let first_window = runtime
            .new_window_workbench_with_policy(policy.clone())
            .expect("first Window retention policy is valid");
        let second_window = runtime
            .new_window_workbench_with_policy(policy)
            .expect("second Window retention policy is valid");
        let first = open_parquet_file(&first_window, parquet_fixture())
            .await
            .expect("one Session leaves less than another fixture's retention");

        let (release, blocker) = hold_blocking_worker();
        let open = open_parquet_file(&second_window, parquet_fixture());
        tokio::pin!(open);
        poll_fn(|context| {
            assert!(open.as_mut().poll(context).is_pending());
            Poll::Ready(())
        })
        .await;
        assert!(close_inspection_session(&first_window, first.session_id()).await);
        release.send(()).expect("allow the frozen capture to run");
        blocker.await.expect("the blocking worker drains");

        let error = open
            .await
            .err()
            .expect("the in-progress Open keeps its smaller starting allowance");
        assert!(error.contains("retained bytes"), "{error}");
        let retry = open_parquet_file(&second_window, parquet_fixture())
            .await
            .expect("a new Open observes the capacity released by the other Window");
        assert!(close_inspection_session(&second_window, retry.session_id()).await);
    });
}

#[tokio::test]
async fn dropping_a_window_releases_its_published_process_capacity() {
    let (first_window, second_window) = single_session_windows();
    let _first = open_parquet_file(&first_window, parquet_fixture())
        .await
        .expect("first Window owns the process Session slot");
    assert!(
        open_parquet_file(&second_window, parquet_fixture())
            .await
            .is_err()
    );

    drop(first_window);
    let second = open_parquet_file(&second_window, parquet_fixture())
        .await
        .expect("dropping a Window releases its Session without an explicit close command");
    assert!(close_inspection_session(&second_window, second.session_id()).await);
}

#[tokio::test]
async fn concurrent_window_opens_have_only_one_process_admission_winner() {
    let (first_window, second_window) = single_session_windows();
    let (first, second) = tokio::join!(
        open_parquet_file(&first_window, parquet_fixture()),
        open_parquet_file(&second_window, parquet_fixture()),
    );
    let (winner_window, winner, loser_window, error) = match (first, second) {
        (Ok(first), Err(error)) => (&first_window, first, &second_window, error),
        (Err(error), Ok(second)) => (&second_window, second, &first_window, error),
        (Ok(_), Ok(_)) => panic!("two concurrent Opens exceeded one process Session slot"),
        (Err(first), Err(second)) => panic!("both independent Opens failed: {first}; {second}"),
    };
    assert!(error.contains("Session count"), "{error}");
    assert!(close_inspection_session(winner_window, winner.session_id()).await);
    let retry = open_parquet_file(loser_window, parquet_fixture())
        .await
        .expect("a rejected concurrent Open leaves no leaked admission slot");
    assert!(close_inspection_session(loser_window, retry.session_id()).await);
}

#[test]
fn failed_and_canceled_opens_do_not_consume_process_capacity() {
    let executor = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .expect("build a runtime with controllable blocking work");
    executor.block_on(async {
        let (first_window, second_window) = single_session_windows();
        let missing = tempfile::tempdir().expect("isolated missing-file parent");
        assert!(
            open_parquet_file(&first_window, missing.path().join("missing.parquet"))
                .await
                .is_err()
        );

        // Occupy the sole blocking worker so the actual Parquet Open is
        // definitely pending when its public cancellation command runs.
        let (release, blocker) = hold_blocking_worker();
        let open = open_parquet_file_with_request(
            &first_window,
            parquet_fixture(),
            "cancel-before-publication".to_owned(),
        );
        tokio::pin!(open);
        poll_fn(|context| {
            assert!(open.as_mut().poll(context).is_pending());
            Poll::Ready(())
        })
        .await;
        let accepted = cancel_open_attempt(&first_window, "cancel-before-publication".to_owned())
            .await
            .expect("cancel command routes to the pending Open");
        release.send(()).expect("release the blocking worker");
        blocker.await.expect("the blocking worker drains");
        assert!(accepted, "the queued Open must accept cancellation");
        let error = open
            .await
            .err()
            .expect("an accepted cancellation publishes no Session");
        assert!(error.contains("canceled"), "{error}");

        let second = open_parquet_file(&second_window, parquet_fixture())
            .await
            .expect("failed and canceled Opens leave the process slot available");
        assert!(close_inspection_session(&second_window, second.session_id()).await);
    });
}
