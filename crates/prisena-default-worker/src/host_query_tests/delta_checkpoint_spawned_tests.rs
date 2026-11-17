//! The shared process Supervisor with a real Delta checkpoint.

use super::{HostedPlugin, checkpoint_fixtures};
use crate::plugin_host_tests::plugin_delta::{
    checkpoint_fixtures::{Topology, source},
    checkpoint_tests::{byte_window, open, release},
    fixtures::linked_figure,
};

#[test]
#[ignore = "needs a built delta-development Worker; exercises actual confined process supervision"]
fn delta_checkpoint_spawned_worker_captures_sidecars_retains_bytes_and_releases_owner() {
    let _serialized = super::super::spawned_worker::one_spawned_worker_at_a_time();
    let source = source(Topology::JsonSidecar, true);
    let hosted = HostedPlugin::spawn("delta");
    let (session, result) = open(&source, &hosted, "spawned-checkpoint");
    assert_eq!(linked_figure(&result.document.pages[0], "Version"), "9");
    let before = byte_window(&hosted, &session, 1, 0);
    std::fs::remove_dir_all(source.root.join("_delta_log")).unwrap();
    assert_eq!(byte_window(&hosted, &session, 1, 0), before);
    release(&hosted, &session);
    let valid = checkpoint_fixtures::source(Topology::ParquetSidecar, true);
    let (session, _) = open(&valid, &hosted, "spawned-after-release");
    release(&hosted, &session);
}
