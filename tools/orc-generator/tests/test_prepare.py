"""Resource-boundary checks run without a compiler, JVM, or network."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

REPOSITORY = Path(__file__).resolve().parents[3]
SPEC = importlib.util.spec_from_file_location("orc_prepare", REPOSITORY / "scripts/prepare-orc-generator.py")
PREPARE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PREPARE)


class ResourceBoundaryTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        (self.root / "licenses").mkdir()
        for name in [PREPARE.EXECUTABLE, "sources.lock.json", "THIRD_PARTY_NOTICES.md", "licenses/orc-LICENSE"]:
            (self.root / name).write_text("fixture")
        (self.root / PREPARE.EXECUTABLE).chmod(0o700)
        self.seal()

    def seal(self):
        self.manifest = {**PREPARE.identity(), **PREPARE.inventory(self.root)}
        (self.root / "manifest.json").write_text(json.dumps(self.manifest))

    def test_complete_resources_verify_without_java(self):
        PREPARE.verify(self.root)
        self.assertFalse((self.root / "runtime/bin/java").exists())

    def test_modified_executable_is_rejected(self):
        (self.root / PREPARE.EXECUTABLE).write_text("changed")
        with self.assertRaisesRegex(ValueError, "inventory"):
            PREPARE.verify(self.root)

    def test_unlisted_file_and_empty_directory_are_rejected(self):
        for directory in [False, True]:
            with self.subTest(directory=directory):
                extra = self.root / "unlisted"
                extra.mkdir() if directory else extra.write_text("extra")
                with self.assertRaisesRegex(ValueError, "inventory"):
                    PREPARE.verify(self.root)
                extra.rmdir() if directory else extra.unlink()

    def test_an_empty_build_placeholder_cannot_be_packaged(self):
        (self.root / PREPARE.EXECUTABLE).unlink()
        self.seal()
        with self.assertRaisesRegex(ValueError, "inventory"):
            PREPARE.verify(self.root)

    def test_symlinked_file_or_directory_is_rejected(self):
        for target in [self.root / PREPARE.EXECUTABLE, self.root]:
            with self.subTest(target=target.name):
                link = self.root / "link"
                link.symlink_to(target)
                with self.assertRaises(ValueError):
                    PREPARE.verify(self.root)
                link.unlink()

    def test_duplicate_manifest_fields_and_boolean_version_are_rejected(self):
        path = self.root / "manifest.json"
        path.write_text(path.read_text().replace('"version": 1', '"version": 1, "version": 1'))
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            PREPARE.verify(self.root)
        self.manifest["version"] = True
        path.write_text(json.dumps(self.manifest))
        with self.assertRaisesRegex(ValueError, "version"):
            PREPARE.verify(self.root)

    def test_manifest_size_bound_precedes_parsing(self):
        (self.root / "manifest.json").write_bytes(b" " * (PREPARE.MAX_MANIFEST_BYTES + 1))
        with self.assertRaisesRegex(ValueError, "manifest"):
            PREPARE.verify(self.root)

    def test_non_executable_or_read_only_resource_is_rejected(self):
        executable = self.root / PREPARE.EXECUTABLE
        executable.chmod(0o600)
        with self.assertRaisesRegex(ValueError, "executable"):
            PREPARE.verify(self.root)
        executable.chmod(0o500)
        try:
            with self.assertRaisesRegex(ValueError, "owner-writable"):
                PREPARE.verify(self.root)
        finally:
            executable.chmod(0o700)


if __name__ == "__main__":
    unittest.main()
