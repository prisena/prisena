use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;

use prisena_format_plugin_contract::{
    ArtifactIdentity, CoarseBuildGroup, CoarseBuildGroupKind, PlatformIdentity, Sha256Digest,
    WorkerStartupHelloV1, WorkerStartupRequestV1, WorkerStartupShutdownV1, WorkerStartupStoppedV1,
    managed_function_catalog_sha256, managed_startup_contract_identity_v1,
};
use serde::{Serialize, de::DeserializeOwned};

const STARTUP_FD: i32 = 198;
const OPERATION_CONTROL_FD: i32 = 199;
const OPERATION_DATA_FD: i32 = 200;

#[test]
fn lifecycle_binary_sends_exact_hello_and_confirms_clean_stop() {
    let (mut startup, child_startup) = UnixStream::pair().unwrap();
    let (operation_control, child_operation_control) = UnixStream::pair().unwrap();
    let (operation_data, child_operation_data) = UnixStream::pair().unwrap();
    startup
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    startup
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let inherited = [
        (child_startup.as_raw_fd(), STARTUP_FD),
        (child_operation_control.as_raw_fd(), OPERATION_CONTROL_FD),
        (child_operation_data.as_raw_fd(), OPERATION_DATA_FD),
    ];
    let mut command = Command::new(env!("CARGO_BIN_EXE_prisena-default-worker"));
    command
        .args([
            "--startup-fd",
            &STARTUP_FD.to_string(),
            "--operation-control-fd",
            &OPERATION_CONTROL_FD.to_string(),
            "--operation-data-fd",
            &OPERATION_DATA_FD.to_string(),
            "--connection-epoch",
            "1",
        ])
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        command.pre_exec(move || {
            for (source, target) in inherited {
                if source == target {
                    let flags = libc::fcntl(source, libc::F_GETFD);
                    if flags < 0
                        || libc::fcntl(source, libc::F_SETFD, flags & !libc::FD_CLOEXEC) < 0
                    {
                        return Err(std::io::Error::last_os_error());
                    }
                } else if libc::dup2(source, target) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let mut child = command.spawn().unwrap();
    drop(child_startup);
    drop(child_operation_control);
    drop(child_operation_data);

    let platform = PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    };
    let request = WorkerStartupRequestV1 {
        startup_contract: managed_startup_contract_identity_v1(&platform),
        function_catalog_sha256: managed_function_catalog_sha256(),
        artifact: ArtifactIdentity {
            manifest_sha256: Sha256Digest("a".repeat(64)),
            content_sha256: Sha256Digest("b".repeat(64)),
        },
        worker_group_id: "prisena.default-worker.v1".into(),
        format_ids: vec!["parquet".into()],
        provided_functions: vec!["parquet.recognize".into()],
        selected_function_ids: vec!["parquet.recognize".into()],
        compiled_private_roles: vec![
            "adapter.parquet.lifecycle-test.v1".into(),
            "private-catalog.21f4b9253645b403da480eb982ef2017e14657e402a78d1ed77aee82e9f0475e"
                .into(),
        ],
        build_groups: vec![
            CoarseBuildGroup {
                format_id: "parquet".into(),
                kind: CoarseBuildGroupKind::Inspect,
            },
            CoarseBuildGroup {
                format_id: "parquet".into(),
                kind: CoarseBuildGroupKind::Query,
            },
        ],
        launch_nonce: "c".repeat(64),
        process_epoch: "epoch-1".into(),
    };
    write_frame(&mut startup, &request);
    let hello: WorkerStartupHelloV1 = read_frame(&mut startup);
    assert_eq!(hello, hello_for(&request));

    drop(operation_control);
    drop(operation_data);
    let shutdown = WorkerStartupShutdownV1 {
        launch_nonce: request.launch_nonce.clone(),
        process_epoch: request.process_epoch.clone(),
        shutdown_nonce: "d".repeat(64),
    };
    write_frame(&mut startup, &shutdown);
    let stopped: WorkerStartupStoppedV1 = read_frame(&mut startup);
    assert_eq!(stopped.launch_nonce, shutdown.launch_nonce);
    assert_eq!(stopped.process_epoch, shutdown.process_epoch);
    assert_eq!(stopped.shutdown_nonce, shutdown.shutdown_nonce);
    assert!(stopped.clean);
    assert!(child.wait().unwrap().success());
}

fn hello_for(request: &WorkerStartupRequestV1) -> WorkerStartupHelloV1 {
    WorkerStartupHelloV1 {
        startup_contract: request.startup_contract.clone(),
        function_catalog_sha256: request.function_catalog_sha256.clone(),
        artifact: request.artifact.clone(),
        worker_group_id: request.worker_group_id.clone(),
        format_ids: request.format_ids.clone(),
        provided_functions: request.provided_functions.clone(),
        selected_function_ids: request.selected_function_ids.clone(),
        compiled_private_roles: request.compiled_private_roles.clone(),
        build_groups: request.build_groups.clone(),
        launch_nonce: request.launch_nonce.clone(),
        process_epoch: request.process_epoch.clone(),
    }
}

fn write_frame(stream: &mut UnixStream, value: &impl Serialize) {
    let payload = serde_json::to_vec(value).unwrap();
    stream
        .write_all(&(payload.len() as u32).to_be_bytes())
        .unwrap();
    stream.write_all(&payload).unwrap();
    stream.flush().unwrap();
}

fn read_frame<T: DeserializeOwned>(stream: &mut UnixStream) -> T {
    let mut header = [0; 4];
    stream.read_exact(&mut header).unwrap();
    let mut payload = vec![0; u32::from_be_bytes(header) as usize];
    stream.read_exact(&mut payload).unwrap();
    serde_json::from_slice(&payload).unwrap()
}
