#!/usr/bin/env python3
"""Build the pinned upstream SQLCipher lane, using this spike's vendored OpenSSL.

macOS proof helper, not an application build/distribution recipe. Run the normal
Cargo release build first. Downloads and all generated files stay in target/.
Stdout is a JSON receipt including the environment for a second Cargo build;
build logs are in target/upstream/. This script never invokes Cargo itself.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import urllib.request


VERSION = "4.19.0"
TAG = "v" + VERSION
COMMIT = "c4b275a47932888216bade83aff2bbc73df0ff85"
URL = "https://codeload.github.com/sqlcipher/sqlcipher/tar.gz/refs/tags/" + TAG
ARCHIVE_SHA256 = "7075f96cbabe45b4ecfc2e6b1745a625f856f695b0827a5506ce9ed85b906aa0"
SQLITE_VERSION = "3.53.4"
SQLITE_MANIFEST = "bf7c7f30031888f4e796e429ab3978879485813aaca6f641c7b33e4e09459bcc"

# Match libsqlite3-sys 0.38.2's bundled SQLCipher flags, including its defaults
# for temporary storage and API armor. The native vault separately fixes the
# runtime settings and verifies the provider and engine identity.
DEFINES = [
    "SQLITE_CORE", "SQLITE_DEFAULT_FOREIGN_KEYS=1", "SQLITE_ENABLE_API_ARMOR",
    "SQLITE_ENABLE_COLUMN_METADATA", "SQLITE_ENABLE_DBSTAT_VTAB",
    "SQLITE_ENABLE_FTS3", "SQLITE_ENABLE_FTS3_PARENTHESIS", "SQLITE_ENABLE_FTS5",
    "SQLITE_ENABLE_JSON1", "SQLITE_ENABLE_LOAD_EXTENSION=1",
    "SQLITE_ENABLE_MEMORY_MANAGEMENT", "SQLITE_ENABLE_RTREE", "SQLITE_ENABLE_STAT4",
    "SQLITE_SOUNDEX", "SQLITE_THREADSAFE=1", "SQLITE_USE_URI", "HAVE_USLEEP=1",
    "HAVE_ISNAN", "_POSIX_THREAD_SAFE_FUNCTIONS", "HAVE_LOCALTIME_R",
    "SQLITE_HAS_CODEC", "SQLITE_TEMP_STORE=2",
    "SQLITE_EXTRA_INIT=sqlcipher_extra_init",
    "SQLITE_EXTRA_SHUTDOWN=sqlcipher_extra_shutdown", "HAVE_STDINT_H=1",
    "SQLCIPHER_CRYPTO_OPENSSL",
]


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def run(command, cwd, log, env):
    with log.open("ab") as output:
        output.write((json.dumps([str(part) for part in command]) + "\n").encode())
        output.flush()
        subprocess.run(command, cwd=cwd, env=env, stdout=output,
                       stderr=subprocess.STDOUT, check=True, timeout=300)


def checked_source(root):
    archive = root / ("sqlcipher-" + TAG + ".tar.gz")
    if not archive.exists():
        partial = archive.with_suffix(".partial")
        try:
            with urllib.request.urlopen(URL, timeout=90) as response, partial.open("wb") as output:
                shutil.copyfileobj(response, output)
            if sha256(partial) != ARCHIVE_SHA256:
                raise RuntimeError("SQLCipher source archive checksum mismatch")
            partial.replace(archive)
        finally:
            partial.unlink(missing_ok=True)
    if sha256(archive) != ARCHIVE_SHA256:
        raise RuntimeError("SQLCipher cached source archive checksum mismatch")

    source = root / ("sqlcipher-" + VERSION)
    with tarfile.open(archive, "r:gz") as package:
        if package.pax_headers.get("comment") != COMMIT:
            raise RuntimeError("SQLCipher source archive Git commit mismatch")
        members = package.getmembers()
        for member in members:
            parts = PurePosixPath(member.name).parts
            if (not parts or parts[0] != source.name or ".." in parts
                    or not (member.isfile() or member.isdir())):
                raise RuntimeError("Unexpected SQLCipher source archive member")
        # Re-extract verified files on each run rather than trusting a mutable
        # source cache. All archive members have been restricted to files/dirs.
        if source.exists():
            if source.is_symlink():
                raise RuntimeError("SQLCipher source cache must not be a symlink")
            shutil.rmtree(source)
        package.extractall(root, members=members)
    if (source / "VERSION").read_text().strip() != SQLITE_VERSION:
        raise RuntimeError("Unexpected upstream SQLite baseline")
    if (source / "manifest.uuid").read_text().strip() != SQLITE_MANIFEST:
        raise RuntimeError("Unexpected upstream SQLite source identity")
    return source


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--openssl-root", type=Path,
                        help="Existing target/release/build/openssl-sys-*/out/openssl-build/install")
    args = parser.parse_args()
    if platform.system() != "Darwin":
        raise RuntimeError("This helper validates macOS only; Windows requires a separate lane")

    spike = Path(__file__).resolve().parent
    target = spike / "target"
    root = target / "upstream"
    root.mkdir(parents=True, exist_ok=True)
    candidates = sorted((target / "release" / "build").glob(
        "openssl-sys-*/out/openssl-build/install"))
    candidates = [item for item in candidates if (item / "lib" / "libcrypto.a").is_file()]
    if args.openssl_root is None:
        if len(candidates) != 1:
            raise RuntimeError("Build bundled release first, or select exactly one --openssl-root")
        crypto = candidates[0]
    else:
        crypto = args.openssl_root.resolve()
    if target.resolve() not in crypto.resolve().parents:
        raise RuntimeError("OpenSSL must come from this spike's target directory")
    crypto_header = crypto / "include" / "openssl" / "opensslv.h"
    crypto_library = crypto / "lib" / "libcrypto.a"
    if not crypto_library.is_file() or not crypto_header.is_file():
        raise RuntimeError("Missing vendored OpenSSL headers or static library")
    if not re.search(r'#\s*define\s+OPENSSL_VERSION_STR\s+"3\.6\.3"', crypto_header.read_text()):
        raise RuntimeError("Expected this lockfile's vendored OpenSSL 3.6.3")

    source = checked_source(root)
    build = root / ("build-" + VERSION)
    build.mkdir(exist_ok=True)
    install = root / ("install-" + VERSION)
    (install / "include").mkdir(parents=True, exist_ok=True)
    (install / "lib").mkdir(exist_ok=True)
    log = root / "build.log"
    log.write_text("")

    # A caller's ambient SDKROOT can disagree with the selected Xcode compiler.
    # Resolve the selected developer toolchain without modifying user settings.
    env = os.environ.copy()
    env.pop("SDKROOT", None)
    sdk = subprocess.check_output(
        ["/usr/bin/xcrun", "--sdk", "macosx", "--show-sdk-path"], env=env, text=True).strip()
    sdk_version = subprocess.check_output(
        ["/usr/bin/xcrun", "--sdk", "macosx", "--show-sdk-version"], env=env, text=True).strip()
    compiler = subprocess.check_output(
        ["/usr/bin/xcrun", "--find", "clang"], env=env, text=True).strip()
    env["SDKROOT"] = sdk
    base_flags = ["-isysroot", sdk, "-mmacosx-version-min=" + sdk_version]
    # Build upstream's own JimTCL for configure/codegen; no Tcl installation and
    # no use of the system Tcl's temporary-file behavior are required.
    run([compiler, "-O2", *base_flags, str(source / "autosetup" / "jimsh0.c"),
         "-o", str(build / "jimsh0")], build, log, env)
    run([str(source / "configure"), "--disable-tcl", "--disable-shared",
         "--with-tempstore=yes", "--disable-math", "--fts3", "--fts5", "--rtree",
         "--dbstat", "--column-metadata", "CFLAGS=" + " ".join(base_flags),
         "CC_FOR_BUILD=" + compiler + " " + " ".join(base_flags)], build, log, env)
    run(["/usr/bin/make", "sqlite3.c", "sqlite3.h", "sqlite3ext.h"], build, log, env)
    amalgamation = build / "sqlite3.c"
    if not re.search(r"#define CIPHER_VERSION_NUMBER 4\.19\.0\b", amalgamation.read_text()):
        raise RuntimeError("Generated amalgamation is not SQLCipher 4.19.0")
    compile_flags = ["-O2", "-fPIC", "-w", *base_flags,
                     *("-D" + define for define in DEFINES)]
    run([compiler, *compile_flags, "-I" + str(crypto / "include"), "-c", str(amalgamation),
         "-o", str(build / "sqlite3.o")], build, log, env)
    library = install / "lib" / "libsqlcipher.a"
    run(["/usr/bin/ar", "rcs", str(library), str(build / "sqlite3.o")], build, log, env)
    for filename in ["sqlite3.h", "sqlite3ext.h"]:
        shutil.copyfile(build / filename, install / "include" / filename)
    shutil.copyfile(source / "LICENSE.md", install / "LICENSE.sqlcipher.md")
    shutil.copyfile(source / "SQLITE_LICENSE.md", install / "LICENSE.sqlite.md")

    receipt = {
        "purpose": "macOS-only isolated source-build feasibility lane",
        "source_url": URL, "source_tag": TAG, "source_git_commit": COMMIT,
        "archive_sha256": ARCHIVE_SHA256, "sqlite_baseline": SQLITE_VERSION,
        "sqlite_source_manifest": SQLITE_MANIFEST,
        "amalgamation_sha256": sha256(amalgamation), "library_sha256": sha256(library),
        "openssl_version": "3.6.3", "openssl_library": str(crypto_library),
        "openssl_library_sha256": sha256(crypto_library), "compiler": compiler,
        "sdk": sdk, "macos_deployment_target": sdk_version, "compile_flags": compile_flags,
        "log": str(log),
        "cargo_environment": {
            "LIBSQLITE3_SYS_USE_PKG_CONFIG": "1",
            "SQLCIPHER_LIB_DIR": str(install / "lib"),
            "SQLCIPHER_INCLUDE_DIR": str(install / "include"),
            "SQLCIPHER_STATIC": "1",
            # Force the build script's explicit directory fallback: it emits
            # static sqlcipher even if pkg-config is missing. No system lookup.
            "SQLCIPHER_NO_PKG_CONFIG": "1",
        },
    }
    encoded = json.dumps(receipt, indent=2) + "\n"
    (root / "build-receipt.json").write_text(encoded)
    print(encoded, end="")


if __name__ == "__main__":
    try:
        main()
    except (RuntimeError, OSError, subprocess.SubprocessError) as error:
        print("SQLCipher upstream build failed: " + str(error), file=sys.stderr)
        sys.exit(1)
