"""Offline checks for the prepared-resource authority and build-cache contract."""

import copy
import importlib.util
import json
import os
from pathlib import Path
import shutil
import sys
import tarfile
import tempfile
import unittest
from unittest import mock
import zipfile

sys.dont_write_bytecode = True
SCRIPT = Path(__file__).resolve().parents[3] / "scripts/prepare-generator-runtime.py"
SPEC = importlib.util.spec_from_file_location("prepare_generator_runtime", SCRIPT)
PREPARE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PREPARE)


class PreparedResourcesTest(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name) / "runtime-resources"
        self.root.mkdir()
        for name in PREPARE.REQUIRED_FILES | {"licenses/component/NOTICE", "runtime/legal/base/LICENSE"}:
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("fixture " + name)
        (self.root / "runtime/bin/java").chmod(0o755)
        (self.root / "runtime/legal/other").mkdir()
        (self.root / "runtime/legal/other/LICENSE").symlink_to("../base/LICENSE")
        files, directories = PREPARE.resource_inventory(self.root)
        self.manifest = {**PREPARE.expected_identity("arm64", "fixture-fingerprint"),
                         "files": files, "directories": directories}
        self.write(self.manifest)

    def write(self, manifest):
        (self.root / "manifest.json").write_text(json.dumps(manifest))

    def verify(self):
        PREPARE.verify_resources(self.root, "arm64", "fixture-fingerprint")

    def rejected(self, manifest):
        self.write(manifest)
        with self.assertRaises(PREPARE.InvalidResources):
            self.verify()

    def test_complete_inventory_accepts_contained_legal_links(self):
        self.verify()

    def test_prepared_legal_resources_can_be_copied_over_twice(self):
        source = self.root / "runtime/legal/base/LICENSE"
        source.chmod(0o444)
        PREPARE.finalize_prepared_resources(self.root, "arm64", "fixture-fingerprint")
        destination = self.root.parent / "copied-license"
        link = self.root / "runtime/legal/other/LICENSE"
        shutil.copy2(link, destination)
        shutil.copy2(link, destination)
        self.assertEqual(source.read_bytes(), destination.read_bytes())
        self.assertEqual((self.root / "runtime/bin/java").stat().st_mode & 0o111, 0o111)

    def test_readonly_cached_resources_are_not_accepted(self):
        (self.root / "runtime/legal/base/LICENSE").chmod(0o444)
        with self.assertRaises(PREPARE.InvalidResources): self.verify()

    def test_tauri_materialized_legal_links_preserve_the_content_contract(self):
        destination = self.root.parent / "tauri-copy"
        shutil.copytree(self.root, destination, symlinks=False)
        with self.assertRaises(PREPARE.InvalidResources):
            PREPARE.verify_resources(destination, "arm64", "fixture-fingerprint")
        PREPARE.verify_resources(destination, "arm64", "fixture-fingerprint", materialized_links=True)
        (destination / "runtime/legal/other/LICENSE").write_text("changed legal text")
        with self.assertRaises(PREPARE.InvalidResources):
            PREPARE.verify_resources(destination, "arm64", "fixture-fingerprint", materialized_links=True)

    def test_missing_empty_duplicate_and_ill_typed_inventories_fail(self):
        for field in ("files", "directories"):
            for value in ([], None, {}, "files"):
                with self.subTest(field=field, value=value):
                    manifest = copy.deepcopy(self.manifest)
                    manifest[field] = value
                    self.rejected(manifest)
            manifest = copy.deepcopy(self.manifest)
            del manifest[field]
            self.rejected(manifest)
            manifest = copy.deepcopy(self.manifest)
            manifest[field].append(copy.deepcopy(manifest[field][0]))
            self.rejected(manifest)

    def test_paths_cannot_escape_or_use_alternate_spellings(self):
        for value in ("", ".", "..", "../outside", "/outside", "runtime/../outside",
                      "runtime//bin/java", "runtime/./bin/java", "runtime\\bin\\java", "a\x00b"):
            with self.subTest(path=value):
                manifest = copy.deepcopy(self.manifest)
                manifest["files"][0]["path"] = value
                self.rejected(manifest)

    def test_required_files_cannot_be_removed_even_with_matching_inventory(self):
        manifest = copy.deepcopy(self.manifest)
        manifest["files"] = [item for item in manifest["files"] if item["path"] != "generator-writers.jar"]
        (self.root / "generator-writers.jar").unlink()
        self.rejected(manifest)

    def test_identity_and_exact_entry_shapes_are_required(self):
        for field, value in (("inputFingerprint", "stale"), ("architecture", "x86_64"),
                             ("version", True), ("protocolVersion", 3), ("javaSourceSha256", "0" * 64)):
            with self.subTest(field=field):
                manifest = copy.deepcopy(self.manifest)
                manifest[field] = value
                self.rejected(manifest)
        for field, value in (("sha256", "not-a-hash"), ("kind", []), ("kind", "socket"), ("unexpected", True)):
            manifest = copy.deepcopy(self.manifest)
            manifest["files"][0][field] = value
            self.rejected(manifest)

    def test_unlisted_files_and_even_empty_directories_fail(self):
        extra = self.root / "unlisted"
        extra.write_text("not inventoried")
        with self.assertRaises(PREPARE.InvalidResources): self.verify()
        extra.unlink()
        extra.mkdir()
        with self.assertRaises(PREPARE.InvalidResources): self.verify()

    def test_changed_missing_and_nonexecutable_files_fail(self):
        jar = self.root / "generator-writers.jar"
        original = jar.read_bytes()
        jar.write_bytes(b"changed")
        with self.assertRaises(PREPARE.InvalidResources): self.verify()
        jar.unlink()
        with self.assertRaises(PREPARE.InvalidResources): self.verify()
        jar.write_bytes(original)
        (self.root / "runtime/bin/java").chmod(0o644)
        with self.assertRaises(PREPARE.InvalidResources): self.verify()

    def test_links_cannot_redirect_outside_or_to_directories(self):
        link = self.root / "runtime/legal/other/LICENSE"
        link.unlink()
        outside = self.root.parent / "outside"
        outside.write_text("fixture runtime/legal/base/LICENSE")
        link.symlink_to(outside)
        with self.assertRaises(PREPARE.InvalidResources): self.verify()
        link.unlink()
        link.symlink_to("../base")
        with self.assertRaises(PREPARE.InvalidResources): self.verify()

    def test_duplicate_json_keys_and_manifest_links_fail(self):
        path = self.root / "manifest.json"
        text = json.dumps(self.manifest)
        path.write_text('{"files": [],' + text[1:])
        with self.assertRaises(PREPARE.InvalidResources): self.verify()
        path.unlink()
        outside = self.root.parent / "manifest-copy.json"
        outside.write_text(text)
        path.symlink_to(outside)
        with self.assertRaises(PREPARE.InvalidResources): self.verify()


class BuildIsolationTest(unittest.TestCase):
    def test_orc_class_shadowing_is_rejected_before_packaging(self):
        with tempfile.TemporaryDirectory() as directory:
            dependencies = []
            for index in (1, 2):
                jar = Path(directory) / f"orc-{index}.jar"
                with zipfile.ZipFile(jar, "w") as archive:
                    archive.writestr("org/apache/orc/impl/ReaderImpl.class", f"version {index}")
                dependencies.append({"path": str(jar), "bundled": True, "coordinates": f"orc:{index}"})
            with self.assertRaisesRegex(RuntimeError, "Duplicate ORC class"):
                PREPARE.validate_orc_class_owners(dependencies)

    def test_packaged_orc_classes_must_come_from_the_selected_artifact(self):
        with tempfile.TemporaryDirectory() as directory:
            selected, bundled = Path(directory) / "selected.jar", Path(directory) / "bundled.jar"
            name = "org/apache/orc/impl/ReaderImpl.class"
            with zipfile.ZipFile(selected, "w") as archive:
                archive.writestr(name, "selected implementation")
            dependencies = [{"path": str(selected), "bundled": True, "coordinates": "orc:selected"}]
            with zipfile.ZipFile(bundled, "w") as archive:
                archive.writestr(name, "shadowed implementation")
            with self.assertRaisesRegex(RuntimeError, "does not come from"):
                PREPARE.verify_orc_class_provenance(bundled, dependencies)
            shutil.copyfile(selected, bundled)
            PREPARE.verify_orc_class_provenance(bundled, dependencies)

    def test_test_only_edits_do_not_invalidate_runtime_inputs(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            source = root / "tools/generator-runtime"
            script = root / "scripts/prepare-generator-runtime.py"
            script.parent.mkdir(parents=True)
            script.write_text("preparation script")
            for relative in ("pom.xml", "dependencies.lock.json", "THIRD_PARTY_NOTICES.md", "src/main/Writer.java", "src/test/Smoke.java"):
                path = source / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(relative)
            with mock.patch.object(PREPARE, "ROOT", root), mock.patch.object(PREPARE, "SOURCE", source), mock.patch.object(PREPARE, "__file__", str(script)):
                before = PREPARE.input_fingerprint()
                (source / "src/test/Smoke.java").write_text("new test")
                self.assertEqual(before, PREPARE.input_fingerprint())
                (source / "src/main/Writer.java").write_text("new implementation")
                self.assertNotEqual(before, PREPARE.input_fingerprint())

    def test_maven_uses_only_the_project_cache_and_explicit_settings(self):
        with tempfile.TemporaryDirectory() as directory, mock.patch.object(PREPARE, "CACHE", Path(directory)):
            command = PREPARE.maven_command(Path(directory) / "maven")
            self.assertIn("-Dmaven.repo.local=" + directory + "/maven-repository", command)
            self.assertIn(str(Path(directory) / "maven-settings.xml"), command)
            self.assertIn(str(Path(directory) / "maven-global-settings.xml"), command)
            settings = (Path(directory) / "maven-settings.xml").read_text()
            self.assertIn("https://repo.maven.apache.org/maven2/", settings)
            self.assertIn("<mirrorOf>*</mirrorOf>", settings)
        with mock.patch.dict(os.environ, {"JAVA_TOOL_OPTIONS": "injected", "MAVEN_ARGS": "injected", "MAVEN_OPTS": "injected"}):
            environment = PREPARE.build_environment(Path("/verified/jdk"))
            self.assertEqual(environment["JAVA_HOME"], "/verified/jdk")
            self.assertEqual(environment["MAVEN_SKIP_RC"], "1")
            for key in ("JAVA_TOOL_OPTIONS", "MAVEN_ARGS", "MAVEN_OPTS"):
                self.assertNotIn(key, environment)

    def test_data_filter_rejects_archive_links_outside_destination(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            archive = root / "source.tar"
            with tarfile.open(archive, "w") as target:
                member = tarfile.TarInfo("escape")
                member.type = tarfile.SYMTYPE
                member.linkname = "../outside"
                target.addfile(member)
            with self.assertRaises(tarfile.FilterError):
                PREPARE.extract(archive, root / "destination")
            self.assertFalse((root / "outside").exists())

    def test_failed_replacement_restores_the_previous_runtime(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            output, prepared = root / "runtime", root / "prepared"
            output.mkdir(); prepared.mkdir()
            (output / "sentinel").write_text("previous runtime")
            original = Path.rename

            def fail_install(path, target):
                if path == prepared:
                    raise OSError("simulated replacement failure")
                return original(path, target)

            with mock.patch.object(Path, "rename", fail_install), self.assertRaises(OSError):
                PREPARE.replace_resources(prepared, output)
            self.assertEqual((output / "sentinel").read_text(), "previous runtime")
            self.assertFalse((root / "runtime-previous").exists())


if __name__ == "__main__":
    unittest.main()
