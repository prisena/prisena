#!/usr/bin/env python3
"""Compare the actual leaf with Java Properties.load(InputStream), deterministically."""

import argparse
import itertools
from pathlib import Path
import random
import subprocess
import tempfile


def corpus():
    rng = random.Random(0x48554449)
    alphabet = b" abc:=\\\t\x0c\r\n#!utrnfb1234FD80" + bytes([0, 0x80, 0xff])
    cases = [
        b"", b"\\", b"\\\n", b"\\\n ", b"\\\n#comment\n", b"a=\\uD83D\\uDE00",
        b"key=\\uD800\nkey=valid", b"\\uDFFF=first\n\\uDFFF=last",
        b"key=\\uD800x\\u12x4", b"\\uD800=\\u12x4",
        b"key=\\uD800\nother=\\u12x4", b"key=\\u12x4\nother=\\uD800",
        b"key=\\uD83D\\uDE00\nkey=valid", b"key=\\uD800\\uD800\\u12x4",
    ]
    for length in range(1, 5):
        cases.extend(bytes(row) for row in itertools.product(b" \\\n\r#!=:a", repeat=length))
    for _ in range(6000):
        cases.append(bytes(rng.choice(alphabet) for _ in range(rng.randrange(1, 150))))
    for _ in range(1000):
        units = [rng.randrange(65536) for _ in range(rng.randrange(1, 10))]
        cases.append(("key=" + "".join(f"\\u{unit:04x}" for unit in units)).encode())
    return cases


def run(command, **kwargs):
    return subprocess.run(command, text=True, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, check=True, **kwargs)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--java", required=True, help="explicit Java executable")
    parser.add_argument("--javac", required=True, help="explicit Java compiler")
    parser.add_argument("--rustc", required=True, help="explicit selected Rust compiler")
    args = parser.parse_args()
    checks = Path(__file__).resolve().parent
    leaf = checks.parent
    cases = corpus()
    body = "".join(source.hex() + "\n" for source in cases)
    with tempfile.TemporaryDirectory(prefix="prisena-hudi-properties-oracle-") as temporary:
        output = Path(temporary)
        library = output / "libprisena_hudi.rlib"
        json_library = output / "libprisena_json.rlib"
        rust_oracle = output / "properties-rust-oracle"
        run([args.rustc, "--edition=2024", "--crate-name", "prisena_json", "--crate-type", "rlib",
             str(leaf.parent / "prisena-json/src/lib.rs"), "-o", str(json_library)])
        run([args.rustc, "--edition=2024", "--crate-name", "prisena_hudi", "--crate-type", "rlib",
             str(leaf / "src/lib.rs"), "--extern", f"prisena_json={json_library}", "-o", str(library)])
        run([args.rustc, "--edition=2024", str(checks / "properties_oracle.rs"),
             "--extern", f"prisena_hudi={library}", "-L", f"dependency={output}", "-o", str(rust_oracle)])
        run([args.javac, "-d", str(output), str(checks / "PropertiesOracle.java")])
        java = run([args.java, "-cp", str(output), "PropertiesOracle"], input=body).stdout.splitlines()
        rust = run([str(rust_oracle)], input=body).stdout.splitlines()
    if len(java) != len(cases) or len(rust) != len(cases):
        raise AssertionError("oracle output count does not match corpus")
    differences = [(source, left, right) for source, left, right in zip(cases, java, rust)
                   if left != right]
    for source, left, right in differences[:20]:
        print(f"source={source!r} java={left!r} rust={right!r}")
    print(run([args.java, "-version"]).stderr.splitlines()[0])
    print(run([args.rustc, "--version"]).stdout.strip())
    print(f"seed=0x48554449 cases={len(cases)} differences={len(differences)} "
          f"matching-explicit-surrogate-refusals={rust.count('SURROGATE')}")
    if differences:
        raise AssertionError("Java/leaf behavior differs")


if __name__ == "__main__":
    main()
