"""List the licenses of every Rust, npm and Python dependency the app ships, and fail on a
copyleft license that has no permissive alternative.

Run from the repo root with the core's environment, so the Python packages' metadata is there:

    uv run --project core python scripts/licenses.py [--out FILE]

Needs cargo and pnpm (with `pnpm install` done). Development-only dependencies are left out.
"""

from __future__ import annotations

import argparse
import importlib.metadata as md
import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGET = "x86_64-pc-windows-msvc"

# SPDX ids that may be shipped. Weak copyleft (MPL-2.0, LGPL as an alternative) only applies to the
# files of that package, which are used unmodified.
ALLOWED = {
    "0BSD",
    "Apache-2.0",
    "Apache-2.0 WITH LLVM-exception",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "CC0-1.0",
    "ISC",
    "MIT",
    "MIT-0",
    "MIT-CMU",
    "MPL-2.0",
    "PSF-2.0",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "Unlicense",
    "Zlib",
    "CDLA-Permissive-2.0",
    "HPND",
    "Python-2.0",
}

# Packages whose metadata has no SPDX expression; checked by hand against their license file.
KNOWN = {
    "python:av": "BSD-3-Clause",
    "python:onnxruntime": "MIT",
    "python:flatbuffers": "Apache-2.0",
    "python:protobuf": "BSD-3-Clause",
    "python:opencv-python-headless": "Apache-2.0",  # `License: Apache 2.0`, not SPDX
}

# Classifier text -> SPDX id, for Python packages without a License-Expression.
CLASSIFIERS = {
    "MIT License": "MIT",
    "BSD License": "BSD-3-Clause",
    "Apache Software License": "Apache-2.0",
    "ISC License (ISCL)": "ISC",
    "Mozilla Public License 2.0 (MPL 2.0)": "MPL-2.0",
    "The Unlicense (Unlicense)": "Unlicense",
    "Python Software Foundation License": "PSF-2.0",
    "Historical Permission Notice and Disclaimer (HPND)": "HPND",
}


def run(cmd: list[str], cwd: Path) -> str:
    # On Windows, pnpm is a .cmd shim that CreateProcess only finds with its full path.
    program = shutil.which(cmd[0]) or cmd[0]
    return subprocess.run(
        [program, *cmd[1:]], cwd=cwd, check=True, capture_output=True, text=True, encoding="utf-8"
    ).stdout


def normalize(expr: str) -> str:
    """Old cargo style `MIT/Apache-2.0` to SPDX `MIT OR Apache-2.0`."""
    return re.sub(r"\s*/\s*", " OR ", expr.strip())


def allowed(expr: str) -> bool:
    """Evaluate an SPDX expression: OR needs one allowed side, AND needs both (AND binds tighter)."""
    tokens = re.findall(r"\(|\)|[^\s()]+(?:\s+WITH\s+[^\s()]+)?", normalize(expr))
    pos = 0

    def peek() -> str | None:
        return tokens[pos] if pos < len(tokens) else None

    def take() -> str:
        nonlocal pos
        pos += 1
        return tokens[pos - 1]

    def atom() -> bool:
        tok = take()
        if tok == "(":
            value = either()
            if take() != ")":
                raise ValueError(expr)
            return value
        return tok in ALLOWED

    def both() -> bool:
        value = atom()
        while peek() == "AND":
            take()
            value = atom() and value
        return value

    def either() -> bool:
        value = both()
        while peek() == "OR":
            take()
            value = both() or value
        return value

    try:
        result = either()
    except (IndexError, ValueError):
        return False
    return result and pos == len(tokens)


def self_test() -> None:
    assert allowed("MIT OR Apache-2.0")
    assert allowed("MIT/Apache-2.0")
    assert allowed("(MIT OR Apache-2.0) AND Unicode-3.0")
    assert allowed("Apache-2.0 WITH LLVM-exception OR MIT")
    assert allowed("MIT OR Apache-2.0 OR LGPL-2.1-or-later")
    assert not allowed("GPL-3.0-only")
    assert not allowed("(MIT OR Apache-2.0) AND GPL-3.0-only")
    assert not allowed("MIT AND GPL-2.0-only OR GPL-3.0-only")
    assert not allowed("(MIT")
    assert not allowed("")


def rust() -> list[tuple[str, str, str]]:
    cmd = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET]
    meta = json.loads(run(cmd, ROOT / "src-tauri"))
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    pkgs = {p["id"]: p for p in meta["packages"]}
    root = meta["resolve"]["root"]
    seen, todo = set(), [root]
    while todo:
        node = nodes[todo.pop()]
        for dep in node["deps"]:
            # Skip dev-dependencies; build-dependencies run at build time only, but are kept to be safe.
            if any(k["kind"] != "dev" for k in dep["dep_kinds"]) and dep["pkg"] not in seen:
                seen.add(dep["pkg"])
                todo.append(dep["pkg"])
    return sorted((pkgs[i]["name"], pkgs[i]["version"], pkgs[i].get("license") or "") for i in seen)


def npm() -> list[tuple[str, str, str]]:
    data = json.loads(run(["pnpm", "licenses", "list", "--prod", "--json"], ROOT))
    return sorted((p["name"], ", ".join(p.get("versions", [])), lic) for lic, ps in data.items() for p in ps)


def python() -> list[tuple[str, str, str]]:
    out = run(["uv", "export", "--frozen", "--no-dev", "--no-hashes", "--no-emit-project"], ROOT / "core")
    rows = []
    for line in out.splitlines():
        m = re.match(r"^([A-Za-z0-9_.\-]+)==([^\s;]+)(?:\s*;\s*(.*))?$", line)
        if not m:
            continue
        name, version, marker = m.groups()
        if marker and ("emscripten" in marker and "==" in marker):
            continue  # browser-only
        try:
            dist = md.distribution(name)
        except md.PackageNotFoundError:
            rows.append((name, version, ""))
            continue
        meta = dist.metadata
        lic = meta.get("License-Expression") or ""
        short = (meta.get("License") or "").strip()
        if not lic and short and "\n" not in short and len(short) < 40:
            lic = short  # an SPDX-like `License` field, e.g. "MIT"
        if not lic:
            found = [
                CLASSIFIERS[c.split(" :: ")[-1]]
                for c in meta.get_all("Classifier") or []
                if c.startswith("License :: OSI Approved :: ") and c.split(" :: ")[-1] in CLASSIFIERS
            ]
            lic = " AND ".join(sorted(set(found)))
        rows.append((name, version, KNOWN.get(f"python:{name}") or lic))
    return sorted(rows)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--out", type=Path, help="write the list as Markdown")
    args = ap.parse_args()
    self_test()
    sections = {"Rust crates": rust(), "npm packages": npm(), "Python packages": python()}
    problems = [
        f"{kind}: {name} {version}: {lic or 'no license found'}"
        for kind, rows in sections.items()
        for name, version, lic in rows
        if not lic or not allowed(lic)
    ]
    if args.out:
        lines = ["# Dependency licenses", "", "Generated by `scripts/licenses.py`; do not edit.", ""]
        for kind, rows in sections.items():
            lines += [f"## {kind} ({len(rows)})", "", "| Package | Version | License |"]
            lines.append("| --- | --- | --- |")
            lines += [f"| {n} | {v} | {normalize(lic) if lic else '?'} |" for n, v, lic in rows]
            lines.append("")
        args.out.write_text("\n".join(lines), encoding="utf-8")
    for kind, rows in sections.items():
        print(f"{kind}: {len(rows)}")
    for p in problems:
        print(f"NOT ALLOWED {p}", file=sys.stderr)
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
