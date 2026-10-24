#!/usr/bin/env python3
"""Check exact published pins and the probe's shared application cohort."""

import json
from pathlib import Path
import tomllib


ROOT = Path(__file__).resolve().parents[2]
PROBE = Path(__file__).resolve().parent
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
NEW_ENGINE_HELPERS = {
    "datafusion-proto", "datafusion-proto-common", "datafusion-proto-models"
}


def engine(name: str) -> bool:
    return (
        name == "datafusion" or name.startswith("datafusion-")
        or name == "arrow" or name.startswith("arrow-")
        or name in {"parquet", "object_store"}
    )


def identity(package: dict) -> tuple:
    return tuple(package.get(key) for key in ("version", "source", "checksum"))


def check_cohort(application: list[dict], proof: list[dict], expected: dict) -> tuple[int, int]:
    """Validate exact published proof identities before/after application adoption."""
    current = {}
    for package in application:
        if engine(package["name"]):
            if package["name"] in current:
                raise SystemExit(f"duplicate application engine: {package['name']}")
            current[package["name"]] = identity(package)
    seen = set()
    new_helpers = set()
    for package in proof:
        name = package["name"]
        if package.get("source", REGISTRY) != REGISTRY:
            raise SystemExit(f"non-registry package in published proof: {name}")
        if not engine(name):
            continue
        if name in seen:
            raise SystemExit(f"duplicate engine package: {name}")
        seen.add(name)
        version = "55.1.0" if name.startswith("datafusion") else "0.13.2" if name == "object_store" else "59.3.0"
        if package["version"] != version or package.get("source") != REGISTRY:
            raise SystemExit(f"engine version/source mismatch: {name}")
        if name in current:
            if identity(package) != current[name]:
                raise SystemExit(f"application engine checksum/source differs: {name}")
        elif name in NEW_ENGINE_HELPERS:
            new_helpers.add(name)
        else:
            raise SystemExit(f"unexpected new engine package: {name}")
    # Adoption may make these helpers shared; they must still all exist in
    # the proof and match both published pins and any application identities.
    if (seen & NEW_ENGINE_HELPERS) != NEW_ENGINE_HELPERS or not {
        "datafusion", "arrow", "arrow-array", "arrow-schema", "parquet", "object_store"
    }.issubset(seen):
        raise SystemExit("missing required engine anchor/helper package")
    if set(expected) != NEW_ENGINE_HELPERS | {
        "deltalake", "deltalake-core", "deltalake-derive", "buoyant_kernel",
        "buoyant_kernel_engine", "buoyant_kernel_derive"
    }:
        raise SystemExit("published dependency identity set differs")
    for name, pin in expected.items():
        found = [package for package in proof if package["name"] == name]
        if len(found) != 1 or identity(found[0]) != identity(pin):
            raise SystemExit(f"published dependency identity differs: {name}")
    return len(seen - new_helpers), len(new_helpers)


def main() -> None:
    application = tomllib.loads((ROOT / "Cargo.lock").read_text())["package"]
    proof = tomllib.loads((PROBE / "Cargo.lock").read_text())["package"]
    expected = json.loads((PROBE / "dependency-identity.json").read_text())
    shared, proof_only = check_cohort(application, proof, expected)
    print(f"Delta proof: {shared} shared packages retain application source/checksum; "
          f"3 exact helpers ({proof_only} proof-only); published pins exact")



def self_test() -> None:
    """Small stdlib unit regressions; synthetic identities grant no cohort proof."""
    import copy
    import unittest

    class CohortTests(unittest.TestCase):
        def setUp(self):
            anchors = {"datafusion", "arrow", "arrow-array", "arrow-schema", "parquet", "object_store"}
            providers = {"deltalake", "deltalake-core", "deltalake-derive", "buoyant_kernel",
                         "buoyant_kernel_engine", "buoyant_kernel_derive"}
            names = anchors | NEW_ENGINE_HELPERS | providers
            self.packages = [{"name": name, "version": "55.1.0" if name.startswith("datafusion")
                              else "0.13.2" if name == "object_store" else "59.3.0",
                              "source": REGISTRY, "checksum": "fixture-" + name}
                             for name in sorted(names)]
            self.expected = {p["name"]: copy.deepcopy(p) for p in self.packages
                             if p["name"] in NEW_ENGINE_HELPERS | providers}
            self.application = [copy.deepcopy(p) for p in self.packages if engine(p["name"])]

        def test_all_helpers_shared(self):
            self.assertEqual(check_cohort(self.application, self.packages, self.expected), (9, 0))

        def test_original_helpers_absent(self):
            application = [p for p in self.application if p["name"] not in NEW_ENGINE_HELPERS]
            self.assertEqual(check_cohort(application, self.packages, self.expected), (6, 3))

        def test_mixed_shared_and_proof_only_helpers(self):
            application = [p for p in self.application if p["name"] != "datafusion-proto"]
            self.assertEqual(check_cohort(application, self.packages, self.expected), (8, 1))

        def test_shared_helper_identity_mismatch_refuses(self):
            for key, value in [("version", "55.2.0"), ("source", "git+fixture"), ("checksum", "changed")]:
                with self.subTest(key=key):
                    application = copy.deepcopy(self.application)
                    next(p for p in application if p["name"] == "datafusion-proto")[key] = value
                    with self.assertRaisesRegex(SystemExit, "application engine checksum/source differs"):
                        check_cohort(application, self.packages, self.expected)

        def test_missing_and_duplicate_helpers_refuse(self):
            for name in sorted(NEW_ENGINE_HELPERS):
                with self.subTest(name=name):
                    with self.assertRaisesRegex(SystemExit, "missing required engine anchor/helper"):
                        check_cohort(self.application, [p for p in self.packages if p["name"] != name], self.expected)
                    duplicate = self.packages + [next(p for p in self.packages if p["name"] == name)]
                    with self.assertRaisesRegex(SystemExit, "duplicate engine package"):
                        check_cohort(self.application, duplicate, self.expected)

        def test_expected_pin_and_name_set_remain_exact(self):
            for name in sorted(NEW_ENGINE_HELPERS):
                with self.subTest(name=name):
                    expected = copy.deepcopy(self.expected)
                    expected[name]["checksum"] = "changed"
                    with self.assertRaisesRegex(SystemExit, "published dependency identity differs"):
                        check_cohort(self.application, self.packages, expected)
                    expected.pop(name)
                    with self.assertRaisesRegex(SystemExit, "published dependency identity set differs"):
                        check_cohort(self.application, self.packages, expected)
            expected = {**self.expected, "unreviewed-helper": self.expected["datafusion-proto"]}
            with self.assertRaisesRegex(SystemExit, "published dependency identity set differs"):
                check_cohort(self.application, self.packages, expected)

    result = unittest.TextTestRunner(verbosity=2).run(unittest.defaultTestLoader.loadTestsFromTestCase(CohortTests))
    if not result.wasSuccessful():
        raise SystemExit(1)

if __name__ == "__main__":
    import sys
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    else:
        main()
