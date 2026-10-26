//! Descriptor retirement is observed through actual OFD/POSIX lock conflict,
//! independently of whether a rejected or terminal Job record is retained.

use super::*;
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::net::UnixStream;

struct LockedDelivery {
    _directory: tempfile::TempDir,
    path: PathBuf,
}

fn lock(file: &File, command: libc::c_int, kind: libc::c_short) -> std::io::Result<()> {
    let mut region: libc::flock = unsafe { std::mem::zeroed() };
    region.l_type = kind;
    region.l_whence = libc::SEEK_SET as _;
    if unsafe { libc::fcntl(file.as_raw_fd(), command, &region) } < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

impl LockedDelivery {
    fn replace(runtime: &JobRuntime, request: &mut SubmitJobRequest) -> Self {
        let Some(source_authority::Scope::Local(local)) = request
            .source_authority
            .as_mut()
            .and_then(|authority| authority.scope.as_mut())
        else {
            panic!("the fixture must carry a local source");
        };
        let ticket = local.descriptor_ticket.as_ref().unwrap();
        // Retire the request helper's ordinary delivery before sending the
        // observed right. The same ticket has no other pending owner.
        drop(runtime.descriptors.claim(ticket).unwrap());
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("source");
        std::fs::write(&path, b"held source").unwrap();
        let file = File::open(&path).unwrap();
        lock(&file, 90, libc::F_RDLCK).unwrap();
        HOST_LANE.with(|lane| {
            crate::descriptor_lane::tests::send(
                lane.borrow().as_ref().unwrap(),
                ticket.as_bytes(),
                &[file.as_fd()],
            );
        });
        local.canonical_path = path.as_os_str().as_bytes().to_vec();
        let observed = Self {
            _directory: directory,
            path,
        };
        observed.assert_held();
        observed
    }

    fn writer(&self) -> std::io::Result<()> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.path)?;
        lock(&file, libc::F_SETLK, libc::F_WRLCK)
    }

    fn assert_held(&self) {
        let error = self.writer().unwrap_err();
        assert!(matches!(
            error.raw_os_error(),
            Some(libc::EACCES | libc::EAGAIN)
        ));
    }

    fn assert_released(&self) {
        self.writer().unwrap();
    }
}

fn opening(catalog: &OperationCatalogV1, sequence: u64, payload: &[u8]) -> SubmitJobRequest {
    request(
        catalog,
        sequence,
        "lifecycle.open",
        owner(OwnerKind::Open, "window-1", &format!("open-{sequence}")),
        None,
        payload,
    )
}

#[tokio::test]
async fn every_admission_exit_retires_the_delivered_source_right() {
    for refusal in [
        "owner",
        "operation",
        "function",
        "policy",
        "shutdown",
        "capacity",
    ] {
        let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
        let mut request = opening(&catalog, 1, b"open");
        let observed = LockedDelivery::replace(&runtime, &mut request);
        let expected = match refusal {
            "owner" => {
                request.owner = None;
                tonic::Code::InvalidArgument
            }
            "operation" => {
                request.operation_key = Some("missing.operation".into());
                tonic::Code::NotFound
            }
            "function" => {
                request.function_id = Some("missing.function".into());
                tonic::Code::FailedPrecondition
            }
            "policy" => {
                request.policy = None;
                tonic::Code::InvalidArgument
            }
            "shutdown" => {
                runtime.lock().unwrap().shutting_down = true;
                tonic::Code::Unavailable
            }
            "capacity" => {
                let mut state = runtime.lock().unwrap();
                state.terminal_reservations = state.policy.unclaimed_results;
                tonic::Code::ResourceExhausted
            }
            _ => unreachable!(),
        };
        assert_eq!(
            submit(&runtime, request).unwrap_err().code(),
            expected,
            "{refusal}"
        );
        observed.assert_released();
        assert!(runtime.lock().unwrap().jobs.is_empty());
    }
}

#[tokio::test]
async fn duplicate_source_refusal_closes_only_the_new_delivery() {
    let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
    let mut first = opening(&catalog, 1, b"open");
    let first_delivery = LockedDelivery::replace(&runtime, &mut first);
    let source_reference = first
        .source_authority
        .as_ref()
        .unwrap()
        .source_reference
        .clone();
    let first_id = submit(&runtime, first).unwrap();
    wait_for_state(&runtime, &first_id, JobState::Succeeded).await;
    let mut duplicate = opening(&catalog, 2, b"open");
    duplicate
        .source_authority
        .as_mut()
        .unwrap()
        .source_reference = source_reference;
    let new_delivery = LockedDelivery::replace(&runtime, &mut duplicate);
    assert_eq!(
        submit(&runtime, duplicate).unwrap_err().code(),
        tonic::Code::AlreadyExists
    );
    new_delivery.assert_released();
    first_delivery.assert_held();
    assert!(runtime.shutdown().await);
    first_delivery.assert_released();
}

#[tokio::test]
async fn terminal_open_records_do_not_keep_the_released_source_descriptor() {
    let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
    let mut request = opening(&catalog, 1, b"timing-failure");
    let observed = LockedDelivery::replace(&runtime, &mut request);
    let id = submit(&runtime, request).unwrap();
    wait_for_state(&runtime, &id, JobState::Failed).await;
    // The channel still reports this terminal record; source release must not
    // depend on a later result acknowledgement or record eviction.
    assert!(runtime.lock().unwrap().jobs.contains_key(&id));
    observed.assert_released();
}

#[tokio::test]
async fn a_replayed_claim_has_no_second_owner_and_rejection_drops_both_authorities() {
    use std::io::Read;

    let (runtime, _, catalog) = runtime(JobRuntimePolicy::default(), TestAdapter::new());
    let mut request = opening(&catalog, 1, b"open");
    let observed = LockedDelivery::replace(&runtime, &mut request);
    let claimed = runtime.claim_submission_descriptors(&request).unwrap();
    assert!(runtime.claim_submission_descriptors(&request).is_err());
    observed.assert_held();
    drop(claimed);
    observed.assert_released();

    let mut request = opening(&catalog, 2, b"open");
    let observed = LockedDelivery::replace(&runtime, &mut request);
    let mut output = generation_output_authority(
        &owner(OwnerKind::Generation, "window-1", "generation-1"),
        "lifecycle.generate",
        "lifecycle.generate",
    );
    let ticket = output.descriptor_ticket.as_ref().unwrap();
    drop(runtime.descriptors.claim(ticket).unwrap());
    let (mut observer, right) = UnixStream::pair().unwrap();
    observer.set_nonblocking(true).unwrap();
    HOST_LANE.with(|lane| {
        crate::descriptor_lane::tests::send(
            lane.borrow().as_ref().unwrap(),
            ticket.as_bytes(),
            &[right.as_fd()],
        )
    });
    drop(right);
    output.owner_window_id = None;
    request.output_authority = Some(output);
    request.owner = None;
    assert_eq!(
        submit(&runtime, request).unwrap_err().code(),
        tonic::Code::InvalidArgument
    );
    observed.assert_released();
    assert_eq!(observer.read(&mut [0]).unwrap(), 0);
}
