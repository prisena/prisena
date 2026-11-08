#!/usr/bin/env python3
"""Run each exact source verifier; no Cargo, pin change or qualification claim."""
from pathlib import Path
import os
import subprocess


def main():
    root = Path(__file__).resolve().parents[1]
    packages = (
        "bytes", "http", "h2", "hyper", "tonic", "tokio", "tokio-util",
        "tower", "want", "tauri", "tauri-runtime", "tauri-runtime-wry", "wry",
    )
    environment = os.environ.copy()
    environment["PYTHONDONTWRITEBYTECODE"] = "1"
    for name in packages:
        directory = root / "third_party" / name
        subprocess.run(["python3", str(directory / "verify-source.py")],
                       cwd=directory, env=environment, check=True)
    print("Exact native source closure verified; caller/build/native gates remain separate.")


if __name__ == "__main__":
    main()
