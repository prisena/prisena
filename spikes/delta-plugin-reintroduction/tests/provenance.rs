use prisena_delta_plugin_route_spike::fixtures::verified_official_fixtures;
use serde_json::Value;

#[test]
fn immutable_official_fixture_inventory_matches_every_byte() {
    let inventory: Value =
        serde_json::from_str(include_str!("../fixtures/inventory.json")).unwrap();
    assert_eq!(
        inventory["upstreamCommit"],
        "20bdf3c2c62416923fe327bd0e41976627f143ec"
    );
    let verified = verified_official_fixtures().unwrap();
    assert_eq!(verified.len(), 66);
    assert_eq!(verified.values().map(Vec::len).sum::<usize>(), 133_757);
}

#[test]
fn locked_engine_cohort_is_singular_and_unchanged() {
    let lock = include_str!("../Cargo.lock");
    let mut checked = 0;
    for package in lock.split("\n[[package]]\n").skip(1) {
        let name = package
            .lines()
            .find_map(|line| {
                line.strip_prefix("name = \"")
                    .and_then(|value| value.strip_suffix('"'))
            })
            .unwrap();
        let version = package
            .lines()
            .find_map(|line| {
                line.strip_prefix("version = \"")
                    .and_then(|value| value.strip_suffix('"'))
            })
            .unwrap();
        if name == "datafusion" || name.starts_with("datafusion-") {
            assert_eq!(version, "55.1.0", "{name}");
            checked += 1;
        } else if name == "parquet" || name == "arrow" || name.starts_with("arrow-") {
            assert_eq!(version, "59.3.0", "{name}");
            checked += 1;
        } else if name == "object_store" {
            assert_eq!(version, "0.13.2");
            checked += 1;
        } else if name.starts_with("deltalake") && name != "deltalake-derive" {
            assert_eq!(version, "1.1.2", "{name}");
        }
    }
    assert!(checked >= 40);
    assert!(
        !lock.contains("git+"),
        "published route must not depend on a Git revision"
    );
}
