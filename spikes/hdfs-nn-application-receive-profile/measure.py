#!/usr/bin/env python3
"""Measure synthetic unwrap via Cargo public artifact reports; no Cargo nesting or IO."""
import argparse
import json
from pathlib import Path
import subprocess

parser = argparse.ArgumentParser()
parser.add_argument('--artifacts', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
args = parser.parse_args()
repo = Path(__file__).resolve().parents[2]
rows = [json.loads(line) for line in args.artifacts.read_text().splitlines() if line.startswith('{')]
command = ['rustc', '--edition=2024', '-Dwarnings', str(Path(__file__).with_name('measure.rs')), '-o', str(args.output)]
roots = set()
for name in ['prisena_hdfs_nn', 'krb5', 'aes', 'hmac', 'sha2']:
    selected = [row for row in rows if row.get('reason') == 'compiler-artifact' and row['target']['name'] == name]
    assert len(selected) == 1, 'ambiguous or missing public compiler artifact'
    if name in ['prisena_hdfs_nn', 'krb5']:
        expected = repo / ('crates/prisena-hdfs-nn/Cargo.toml' if name == 'prisena_hdfs_nn' else 'third_party/krb5/Cargo.toml')
        assert Path(selected[0]['manifest_path']).resolve() == expected, 'wrong selected source tree'
    libraries = [path for path in selected[0]['filenames'] if path.endswith('.rlib')]
    assert len(libraries) == 1, 'ambiguous compiler library'
    command += ['--extern', name + '=' + libraries[0]]
    roots.add(str(Path(libraries[0]).parent))
for path in sorted(roots):
    command += ['-L', 'dependency=' + path]
subprocess.run(command, cwd=repo, check=True)
subprocess.run([str(args.output)], cwd=repo, check=True)
