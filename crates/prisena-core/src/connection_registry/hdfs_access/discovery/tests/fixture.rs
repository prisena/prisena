//! Coordinator-only HD-8 protocol-library proof. No application/vault/UI claim.
#![cfg(all(target_os = "macos", target_arch = "aarch64"))]
use super::*;
use crate::workspace_browser::driver::hdfs::{ListInput, leaf_pages::Listing};

#[test]
#[ignore = "coordinator only: start HD-8 browse fixture outside sandbox; set PRISENA_HDFS_HD5_FIXTURE=1"]
fn hdfs_hd5_owned_fixture_mixed_directory() {
    assert_eq!(
        std::env::var("PRISENA_HDFS_HD5_FIXTURE").ok().as_deref(),
        Some("1"),
        "explicit owned-fixture opt-in required"
    );
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let _serial = TEST_LOCK.lock().await;
        let mut fixture = Fixture::with_kdc_ports(&[18088]);
        fixture.authority.credential_now = Arc::new(SystemTime::now);
        fixture.authority.native_credential_store =
            Some(crate::connection_registry::hdfs_access::tests::fixture::fixture_store("alice"));
        let mut request = runtime::tests::request(binding(&fixture));
        request.directory.locator = b"/acceptance/alice/mixed".to_vec();
        let registry = Arc::new(Mutex::new(fixture.authority));
        let runtime = NativeRuntime::new(
            runtime::tests::clock(),
            registry,
            request.binding.clone().unwrap(),
            request.directory.clone(),
            prisena_hdfs_nn::ScopeId {
                root_generation: 1,
                authorization_nonce: [5; 16],
            },
            &host,
        )
        .unwrap();
        let stop = runtime::tests::stop();
        let reservation = runtime.reserve(&request, &stop).await.unwrap_or_else(|e| {
            panic!(
                "owned-fixture reservation: {:?}/{:?}",
                e.failure.code, e.failure.limiting_axis
            )
        });
        let original = reservation.account.original_account_for_test();
        let mut acquired = runtime
            .acquire(
                &request,
                Tick(15_000),
                Duration::from_secs(5),
                &reservation.account,
                &stop,
            )
            .await
            .unwrap_or_else(|e| panic!("owned-fixture acquisition: {:?}", e.error));
        let attempt = || crate::workspace_browser::driver::hdfs::Attempt {
            deadline: Tick(15_000),
            remaining_socket_bytes: 32 * 1024 * 1024,
            remaining_attempts: 64,
        };
        let opened = acquired
            .nn
            .open_directory(
                &HdfsAbsolutePath::new("/acceptance/alice/mixed").unwrap(),
                attempt(),
                &stop,
            )
            .await
            .unwrap_or_else(|e| panic!("owned-fixture getFileInfo: {e:?}"));
        let mut input = ListInput::First(opened.directory);
        let mut names = Vec::new();
        let mut batches = 0;
        loop {
            let mut listing = acquired
                .nn
                .list(input, attempt(), &stop)
                .await
                .unwrap_or_else(|e| panic!("owned-fixture listing: {e:?}"));
            batches += 1;
            loop {
                names.extend(
                    listing
                        .entries()
                        .iter()
                        .map(|entry| entry.name.as_bytes().to_vec()),
                );
                if !listing.next_page() {
                    break;
                }
            }
            let Some(cursor) = listing.take_server_cursor() else {
                break;
            };
            input = ListInput::Continue(cursor);
        }
        assert_eq!(batches, 3, "fixture dfs.ls.limit=7");
        assert_eq!(names.len(), 21, "fixture mixed-name count");
        assert!(
            names.windows(2).all(|pair| pair[0]
                .iter()
                .map(|b| *b as i8)
                .cmp(pair[1].iter().map(|b| *b as i8))
                .is_lt()),
            "Java signed-byte order across batches"
        );
        assert!(names.iter().any(|name| name.iter().any(|b| *b >= 128)));
        assert!(names.iter().any(|name| name.is_ascii()));
        let report = acquired
            .nn
            .close()
            .unwrap()
            .retire(CleanupAllowance {
                calls: 0,
                bytes: 0,
                tasks: 1,
                deadline: Tick(20_000),
            })
            .await;
        assert!(
            report.remaining.is_none(),
            "actual owned-fixture actor join required"
        );
        drop((reservation, runtime));
        assert_retired(&original);
    })
    .unwrap();
}

#[test]
#[ignore = "coordinator only: start HD-8 browse outside sandbox; set PRISENA_HDFS_HD5_FIXTURE=1"]
fn hdfs_hd5_owned_fixture_mixed_directory_through_driver() {
    assert_eq!(
        std::env::var("PRISENA_HDFS_HD5_FIXTURE").ok().as_deref(),
        Some("1"),
        "explicit owned-fixture opt-in required"
    );
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let _serial = TEST_LOCK.lock().await;
        let mut fixture = Fixture::with_kdc_ports(&[18088]);
        fixture.authority.credential_now = Arc::new(SystemTime::now);
        fixture.authority.native_credential_store =
            Some(crate::connection_registry::hdfs_access::tests::fixture::fixture_store("alice"));
        let mut request = runtime::tests::request(binding(&fixture));
        request.directory.locator = b"/acceptance/alice/mixed".to_vec();
        let runtime = Arc::new(
            NativeRuntime::new(
                runtime::tests::clock(),
                Arc::new(Mutex::new(fixture.authority)),
                request.binding.clone().unwrap(),
                request.directory.clone(),
                prisena_hdfs_nn::ScopeId {
                    root_generation: 1,
                    authorization_nonce: [6; 16],
                },
                &host,
            )
            .unwrap_or_else(|e| panic!("owned-fixture runtime: {e:?}")),
        );
        let driver = native_driver(runtime.clone(), &request);
        let stop = driver.new_stop_handle(request.id);
        let prepared = driver
            .prepare(request, stop.clone())
            .await
            .unwrap_or_else(|e| {
                panic!(
                    "owned-fixture Driver prepare: {:?}/{:?}",
                    e.failure.code, e.failure.limiting_axis
                )
            });
        let original = runtime::test_authority::original_account(&prepared);
        let mut operation = driver
            .begin(
                prepared
                    .into_operation()
                    .unwrap_or_else(|e| panic!("owned-fixture freeze: {:?}", e.failure.code)),
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
                stop,
                runtime::test_authority::TestAuthority::new(runtime),
            )
            .unwrap_or_else(|e| panic!("owned-fixture begin: {:?}", e.failure.code));
        let mut names = Vec::new();
        let mut projections = Vec::new();
        loop {
            match operation
                .next(BatchDemand {
                    entries: 500,
                    retained_bytes: 1024 * 1024,
                    backpressure_budget: Duration::from_secs(1),
                })
                .await
            {
                DriverStep::Batch(batch) => {
                    assert_eq!(batch.basis, CompletenessBasis::ServerReported);
                    names.extend(
                        batch
                            .entries
                            .iter()
                            .map(|entry| entry.key.name.bytes().to_vec()),
                    );
                    projections.push(batch);
                }
                DriverStep::End(end) => {
                    assert!(end.legal_protocol_end);
                    break;
                }
                DriverStep::Failed(e) => {
                    panic!("owned-fixture next: {:?}/{:?}", e.code, e.limiting_axis)
                }
                _ => panic!("owned-fixture traversal stopped before End"),
            }
        }
        assert_eq!(names.len(), 21);
        assert_eq!(projections.len(), 3);
        assert!(
            names
                .windows(2)
                .all(|pair| BrowserComparator::JavaSignedBytes.strictly_after(&pair[0], &pair[1]))
        );
        let settlement = operation.finish(FinishReason::End).await.settlement;
        let owner = settlement
            .remaining
            .expect("retained native projection owner");
        assert!(owner.live_resources().bytes > 0);
        drop(projections);
        assert_eq!(owner.live_resources(), LiveResources::default());
        drop((owner, driver));
        assert_retired(&original);
    })
    .unwrap();
}

#[test]
#[ignore = "coordinator only: start HD-8 browse outside sandbox; set PRISENA_HDFS_HD5_FIXTURE=1"]
fn hdfs_hd6_owned_fixture_large_directory_through_driver() {
    assert_eq!(
        std::env::var("PRISENA_HDFS_HD5_FIXTURE").ok().as_deref(),
        Some("1"),
        "explicit owned-fixture opt-in required"
    );
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let _serial = TEST_LOCK.lock().await;
        let mut fixture = Fixture::with_kdc_ports(&[18088]);
        fixture.authority.credential_now = Arc::new(SystemTime::now);
        fixture.authority.native_credential_store =
            Some(crate::connection_registry::hdfs_access::tests::fixture::fixture_store("alice"));
        let mut request = runtime::tests::request(binding(&fixture));
        request.directory.locator = b"/acceptance/alice/large".to_vec();
        let runtime = Arc::new(
            NativeRuntime::new(
                runtime::tests::clock(),
                Arc::new(Mutex::new(fixture.authority)),
                request.binding.clone().unwrap(),
                request.directory.clone(),
                prisena_hdfs_nn::ScopeId {
                    root_generation: 1,
                    authorization_nonce: [6; 16],
                },
                &host,
            )
            .unwrap_or_else(|e| panic!("owned-fixture runtime: {e:?}")),
        );
        let driver = native_driver(runtime.clone(), &request);
        let stop = driver.new_stop_handle(request.id);
        let prepared = driver
            .prepare(request, stop.clone())
            .await
            .unwrap_or_else(|e| {
                panic!(
                    "owned-fixture Driver prepare: {:?}/{:?}",
                    e.failure.code, e.failure.limiting_axis
                )
            });
        let original = runtime::test_authority::original_account(&prepared);
        let mut operation = driver
            .begin(
                prepared
                    .into_operation()
                    .unwrap_or_else(|e| panic!("owned-fixture freeze: {:?}", e.failure.code)),
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
                stop,
                runtime::test_authority::TestAuthority::new(runtime),
            )
            .unwrap_or_else(|e| panic!("owned-fixture begin: {:?}", e.failure.code));
        let mut names = Vec::new();
        let mut projections = Vec::new();
        let terminal = loop {
            match operation
                .next(BatchDemand {
                    entries: 500,
                    retained_bytes: 1024 * 1024,
                    backpressure_budget: Duration::from_secs(1),
                })
                .await
            {
                DriverStep::Batch(batch) => {
                    assert_eq!(batch.basis, CompletenessBasis::ServerReported);
                    names.extend(
                        batch
                            .entries
                            .iter()
                            .map(|entry| entry.key.name.bytes().to_vec()),
                    );
                    projections.push(batch);
                }
                DriverStep::End(_) => panic!("large fixture must stop at the visible-entry limit"),
                DriverStep::Failed(error) => break error,
                _ => panic!("owned-fixture traversal stopped before End"),
            }
        };
        println!(
            "HD6_LARGE entries={} pages={} terminal={:?}/{:?}",
            names.len(),
            projections.len(),
            terminal.code,
            terminal.limiting_axis
        );
        assert!(
            names
                .windows(2)
                .all(|pair| BrowserComparator::JavaSignedBytes.strictly_after(&pair[0], &pair[1]))
        );
        let settlement = operation
            .finish(FinishReason::Failed(terminal.clone()))
            .await
            .settlement;
        let owner = settlement.remaining;
        drop(projections);
        if let Some(owner) = &owner {
            assert_eq!(owner.live_resources(), LiveResources::default());
        }
        drop((owner, driver));
        assert_retired(&original);
        let snapshot = original.snapshot();
        println!("HD6_LARGE_BUDGET kerberos_peak={} job_peak={} permit_layout={} funding_layout={} native_client_layout={}",
            snapshot.peak.kerberos_bytes, snapshot.peak.bytes, std::mem::size_of::<ledger::Permit>(),
            std::mem::size_of::<ledger::NnFunding>(), std::mem::size_of::<NnClient<AuthorityControl, ledger::NnFunding>>());
        assert!(snapshot.peak.kerberos_bytes <= 16 * 1024 * 1024);
        assert!(snapshot.peak.bytes <= 128 * 1024 * 1024);
        assert_eq!(
            names.len(),
            5000,
            "large fixture rows must reach visible coverage limit"
        );
        assert_eq!(terminal.limiting_axis, Some(BrowserLimitReason::Entries));
    })
    .unwrap();
}

#[test]
#[ignore = "coordinator only: start HD-8 browse fixture outside sandbox; set PRISENA_HDFS_HD5_FIXTURE=1"]
fn hdfs_hd6_owned_fixture_large_first_native_batch() {
    assert_eq!(
        std::env::var("PRISENA_HDFS_HD5_FIXTURE").ok().as_deref(),
        Some("1"),
        "explicit owned-fixture opt-in required"
    );
    let small = std::env::var("PRISENA_HDFS_HD6_SMALL").ok().as_deref() == Some("1");
    let path = if small {
        "/acceptance/alice/mixed"
    } else {
        "/acceptance/alice/large"
    };
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let _serial = TEST_LOCK.lock().await;
        let mut fixture = Fixture::with_kdc_ports(&[18088]);
        fixture.authority.credential_now = Arc::new(SystemTime::now);
        fixture.authority.native_credential_store =
            Some(crate::connection_registry::hdfs_access::tests::fixture::fixture_store("alice"));
        let mut request = runtime::tests::request(binding(&fixture));
        request.directory.locator = path.as_bytes().to_vec();
        let registry = Arc::new(Mutex::new(fixture.authority));
        let runtime = NativeRuntime::new(
            runtime::tests::clock(),
            registry,
            request.binding.clone().unwrap(),
            request.directory.clone(),
            prisena_hdfs_nn::ScopeId {
                root_generation: 1,
                authorization_nonce: [5; 16],
            },
            &host,
        )
        .unwrap();
        let stop = runtime::tests::stop();
        let reservation = runtime.reserve(&request, &stop).await.unwrap_or_else(|e| {
            panic!(
                "owned-fixture reservation: {:?}/{:?}",
                e.failure.code, e.failure.limiting_axis
            )
        });
        let original = reservation.account.original_account_for_test();
        let mut acquired = runtime
            .acquire(
                &request,
                Tick(15_000),
                Duration::from_secs(5),
                &reservation.account,
                &stop,
            )
            .await
            .unwrap_or_else(|e| panic!("owned-fixture acquisition: {:?}", e.error));
        let attempt = || crate::workspace_browser::driver::hdfs::Attempt {
            deadline: Tick(15_000),
            remaining_socket_bytes: 32 * 1024 * 1024,
            remaining_attempts: 64,
        };
        let opened = acquired
            .nn
            .open_directory(&HdfsAbsolutePath::new(path).unwrap(), attempt(), &stop)
            .await
            .unwrap_or_else(|e| panic!("owned-fixture getFileInfo: {e:?}"));
        let result = acquired
            .nn
            .list(ListInput::First(opened.directory), attempt(), &stop)
            .await;
        let (entries, failure) = match result {
            Ok(mut listing) => {
                let mut entries = 0;
                loop {
                    entries += listing.entries().len();
                    if !listing.next_page() {
                        break;
                    }
                }
                (entries, None)
            }
            Err(error) => (0, Some(error)),
        };
        println!("HD6_NATIVE_FIRST entries={entries} failure={failure:?}");
        let report = acquired
            .nn
            .close()
            .unwrap()
            .retire(CleanupAllowance {
                calls: 0,
                bytes: 0,
                tasks: 1,
                deadline: Tick(20_000),
            })
            .await;
        assert!(report.remaining.is_none());
        drop((reservation, runtime));
        assert_retired(&original);
        assert_eq!(
            entries,
            if small { 21 } else { 1000 },
            "first native batch must materialize 1000 statuses"
        );
        assert!(failure.is_none());
    })
    .unwrap();
}
