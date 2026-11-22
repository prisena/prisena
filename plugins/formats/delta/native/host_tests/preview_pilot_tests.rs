use super::*;
use prisena_format_plugin_contract::{WorkerJobSettingsV1, WorkerOpenReadPolicyV1};
use prisena_format_plugin_host::FrozenHostJobPolicy;

const PREVIEW: &str = "delta.preview.v1";
const FIRST: &[u8] = br#"{"request":{},"offset":0,"limit":100}"#;

fn payload_usage(h: &HostedPlugin, o: &Observations, session: &str) -> PayloadMemoryUsage {
    let (send, receive) = mpsc::channel();
    *o.payload_usage.lock().unwrap() = Some(send);
    h.project_json("delta.schema.v1", session, b"{}").unwrap();
    receive.recv_timeout(Duration::from_secs(5)).unwrap()
}

fn compare_bytes(directory: &Path, name: &str, bytes: &[u8]) {
    let file = directory.join(name);
    if file.exists() {
        assert_eq!(std::fs::read(file).unwrap(), bytes, "{name}");
    } else {
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .open(file)
            .unwrap();
        file.write_all(bytes).unwrap();
    }
}

#[test]
fn delta_preview_pilot_preserves_frames_local_slot_and_result_aliases() {
    let Some(root) = parent(
        concat!(
            module_path!(),
            "::delta_preview_pilot_preserves_frames_local_slot_and_result_aliases"
        ),
        "preview-pilot",
    ) else {
        return;
    };
    super::super::actions_tests::cdf_pilot::arm_fixture_ceiling();
    let (h, o) = hosted();
    let (session, _) = open_normal(&h, &root, "preview-pilot");
    let evidence = std::env::var_os("PRISENA_DELTA_PREVIEW_FRAME_EVIDENCE").map(PathBuf::from);
    let initial = payload_usage(&h, &o, &session);
    assert_eq!((initial.reserved, initial.leases), (0, 0));

    let (payload_tx, payload_rx) = mpsc::channel();
    *o.preview_payload.lock().unwrap() = Some(payload_tx);
    let first = preview(&h, &session, 0, 100);
    let owner = payload_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let alias = owner.clone();
    assert_eq!(owner.as_ptr(), alias.as_ptr());
    assert_eq!(alias.as_slice(), first);
    zero(&o);
    let paid = payload_usage(&h, &o, &session);
    assert_eq!(paid.leases, 1);
    assert!(paid.reserved >= first.len() as u64);
    drop(owner);
    assert_eq!(payload_usage(&h, &o, &session).reserved, paid.reserved);
    drop(alias);
    let drained = payload_usage(&h, &o, &session);
    assert_eq!((drained.reserved, drained.leases), (0, 0));
    assert!(!drained.fault);

    let (header, _, batches) = decode_frame(&first);
    assert_eq!(values(&batches, 0), (0..100).collect::<Vec<_>>());
    assert_eq!(header["truncatedCells"], 86);
    let mut frames = vec![("0-100", first)];
    for (name, offset, limit, expected) in [
        ("99-3", 99, 3, &[99, 100, 101][..]),
        ("600-100", 600, 100, &[600][..]),
        ("601-1", 601, 1, &[][..]),
    ] {
        let frame = preview(&h, &session, offset, limit);
        assert_eq!(values(&decode_frame(&frame).2, 0), expected);
        frames.push((name, frame));
    }
    let mut recorded = Vec::new();
    for (name, frame) in &frames {
        if let Some(directory) = &evidence {
            compare_bytes(directory, name, frame);
        }
    }
    for request in [
        json!({"request":{"extra":true},"offset":0,"limit":1}),
        json!({"request":{},"offset":0,"limit":101}),
        json!({"request":{"extra":true},"offset":0,"limit":101}),
    ] {
        let failed = h.live_read(PREVIEW, &session, request).unwrap_err();
        assert_eq!(state(&failed), JobState::Failed);
        assert!(failed.result.is_none());
        let failure = failed.failure.unwrap();
        writeln!(recorded, "{:?} {:?}", failure.code, failure.subject).unwrap();
    }
    if let Some(directory) = &evidence {
        compare_bytes(directory, "refusals", &recorded);
    }

    let launched = o.local.lock().unwrap().len();
    let (entered, wait) = mpsc::channel();
    let (resume, released) = mpsc::channel();
    *o.pause.lock().unwrap() = Some((entered, released));
    let mut jobs = vec![h.submit_live_read(PREVIEW, &session, FIRST).unwrap()];
    wait.recv_timeout(Duration::from_secs(30)).unwrap();
    jobs.extend((0..3).map(|_| h.submit_live_read(PREVIEW, &session, FIRST).unwrap()));
    assert_eq!(o.local.lock().unwrap().len(), launched + 1);
    resume.send(()).unwrap();
    for job in jobs {
        let result = h.claim(&job, |result| Ok(result.private_result)).unwrap();
        assert_eq!(result.payload, frames[0].1);
    }
    zero(&o);
    let local = o.local.lock().unwrap();
    assert_eq!(local.len(), launched + 4);
    if let Some(file) = std::env::var_os("PRISENA_DELTA_PREVIEW_ACCOUNT_EVIDENCE") {
        let peaks = local
            .iter()
            .map(|(handle, _)| handle.usage().peak)
            .collect::<Vec<_>>();
        std::fs::write(file, format!("{peaks:?}\nencoded paid {}\n", paid.reserved)).unwrap();
    }
    drop(local);

    let settings = WorkerJobSettingsV1 {
        result_payload_mib: 1,
        ..WorkerJobSettingsV1::default()
    };
    h.connection.apply_worker_job_settings(1, settings).unwrap();
    let policy = FrozenHostJobPolicy::new(1, settings, WorkerOpenReadPolicyV1::default()).unwrap();
    let job = h
        .workbench
        .submit_job(
            PREVIEW,
            &FormatJobTarget::Session {
                session_handle: session.clone(),
            },
            PrivateFormatPayload::new(FIRST.to_vec()).unwrap(),
            policy,
        )
        .unwrap();
    let limited = h
        .claim(&job, |result| Ok(result.private_result))
        .unwrap()
        .payload;
    let (header, _, batches) = decode_frame(&limited);
    let retained = rows(&batches);
    assert!((1..100).contains(&retained));
    assert_eq!(
        values(&batches, 0),
        (0..retained as i64).collect::<Vec<_>>()
    );
    assert_eq!(header["byteLimited"], true);
    assert!(limited.len() <= 1024 * 1024);
    if let Some(directory) = &evidence {
        compare_bytes(directory, "byte-limited", &limited);
    }
    zero(&o);
    release(&h, &session, &root);
}
