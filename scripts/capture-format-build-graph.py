#!/usr/bin/env python3
"""Capture normalized normal/build Cargo dependency closures for build baselines."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import subprocess


DEFAULT_ROOTS = [
    "prisena",
    "prisena-core",
    "prisena-query",
    "prisena-csv",
    "prisena-parquet",
    "prisena-paimon",
    "prisena-generator",
]


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--target", default="aarch64-apple-darwin")
    parser.add_argument("--root", action="append", dest="roots")
    return parser.parse_args()


def cargo_tree(repo: Path, root: str, target: str) -> tuple[set[str], set[tuple[str, str]]]:
    command = [
        "cargo",
        "tree",
        "--locked",
        "--offline",
        "-p",
        root,
        "-e",
        "normal,build",
        "--target",
        target,
        "--prefix",
        "depth",
        "--format",
        "{p}",
    ]
    output = subprocess.run(
        command,
        cwd=repo,
        check=True,
        text=True,
        stdout=subprocess.PIPE,
    ).stdout
    packages: set[str] = set()
    edges: set[tuple[str, str]] = set()
    ancestors: list[str] = []
    repo_text = str(repo)
    for line in output.splitlines():
        match = re.fullmatch(r"(\d+)(.+)", line)
        if match is None:
            raise ValueError(f"Unexpected cargo tree line: {line!r}")
        depth = int(match.group(1))
        package = re.sub(r" \(\*\)$", "", match.group(2)).replace(repo_text, "<repo>")
        if depth > len(ancestors):
            raise ValueError(f"Unexpected cargo tree depth {depth}: {line!r}")
        ancestors[depth:] = [package]
        packages.add(package)
        if depth:
            edges.add((ancestors[depth - 1], package))
    return packages, edges


def main() -> None:
    args = parse_args()
    repo = Path(__file__).resolve().parents[1]
    roots = args.roots or DEFAULT_ROOTS
    root_packages: dict[str, set[str]] = {}
    root_edges: dict[str, set[tuple[str, str]]] = {}
    all_packages: set[str] = set()
    all_edges: set[tuple[str, str]] = set()
    for root in roots:
        packages, edges = cargo_tree(repo, root, args.target)
        root_packages[root] = packages
        root_edges[root] = edges
        all_packages.update(packages)
        all_edges.update(edges)

    ordered_packages = sorted(all_packages)
    compact = {
        package: f"p{index:04d}"
        for index, package in enumerate(ordered_packages, start=1)
    }
    output = {
        "schemaVersion": 1,
        "sourceRevision": subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=repo, text=True
        ).strip(),
        "target": args.target,
        "edgeKinds": ["normal", "build"],
        "treeCommand": (
            "cargo tree --locked --offline -p <root> -e normal,build "
            f"--target {args.target} --prefix depth --format '{{p}}'"
        ),
        "roots": {
            root: {
                "id": compact[next(package for package in packages if package.startswith(root + " v"))],
                "closure": sorted(compact[package] for package in packages),
                "packageCount": len(packages),
                "edges": [
                    {"from": compact[source], "to": compact[target]}
                    for source, target in sorted(root_edges[root])
                ],
            }
            for root, packages in root_packages.items()
        },
        "nodes": [
            {
                "id": compact[package],
                "package": package,
                "workspace": "(<repo>/" in package or package.endswith(" (<repo>)"),
            }
            for package in ordered_packages
        ],
        "unionEdges": [
            {"from": compact[source], "to": compact[target]}
            for source, target in sorted(all_edges)
        ],
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(output, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
