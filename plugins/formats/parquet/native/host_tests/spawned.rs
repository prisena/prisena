use std::path::{Path, PathBuf};

use prisena_format_plugin_contract::{PlatformIdentity, plugin_provider_id};
use prisena_model::document::OpenDocumentResultV1;
use prisena_plugin_harness::{HarnessError, HostedWorker};

#[test]
#[ignore = "requires PRISENA_SMOKE_WORKER naming the built Parquet Worker"]
fn open_through_confined_worker() {
    let binary =
        PathBuf::from(std::env::var_os("PRISENA_SMOKE_WORKER").expect("built Worker path"));
    let platform = PlatformIdentity {
        operating_system: std::env::consts::OS.into(),
        architecture: std::env::consts::ARCH.into(),
    };
    let hosted = HostedWorker::spawn(&binary, &platform, "parquet", false).unwrap();
    let worker = hosted.spawned().unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../test-data/prisena-demo.parquet")
        .canonicalize()
        .unwrap();
    let rejected = hosted.open_file(
        &worker.open_operation,
        "parquet-reject-document",
        &source,
        b"{}",
        |_| {
            Err::<(), _>(HarnessError::InvalidReply(
                "test decoder refused the document",
            ))
        },
    );
    assert!(matches!(rejected, Err(HarnessError::InvalidReply(_))));

    let (session, document): (String, OpenDocumentResultV1) = hosted
        .open_file(
            &worker.open_operation,
            "parquet-accept-document",
            &source,
            b"{}",
            |body| Ok(serde_json::from_slice(&body)?),
        )
        .unwrap();
    assert_eq!(document.overview.source_name, "prisena-demo.parquet");
    assert!(!document.overview.source_revision.is_empty());
    assert_eq!(
        hosted.workbench.session_open_operation(&session).unwrap(),
        (plugin_provider_id("parquet"), worker.open_operation.clone()),
    );
    assert!(hosted.release_file(&session).unwrap());
    assert!(hosted.workbench.session_open_operation(&session).is_err());
}
