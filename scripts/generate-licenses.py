#!/usr/bin/env python3
"""Generates the third-party license list shown in the About dialog.

    scripts/generate-licenses.py           # rewrite the list
    scripts/generate-licenses.py --check   # fail if the list is out of date

Writes crates/infrastructure/licenses/third_party.json: every crate that is
compiled into Cherry Git on a supported target (macOS, Windows, Linux on
x86_64 and aarch64; normal dependencies only, so no build scripts, proc
macros, or test-only crates), its version, its published license, its
repository or homepage, and the license texts that apply:

- the license and notice files the crate publishes (LICENSE*, COPYING*,
  NOTICE*, UNLICENSE*, the manifest's `license-file`, and LICENSES/), or
- when it publishes none, the standard texts of the licenses it declares,
  from crates/infrastructure/licenses/spdx/ (SPDX license list).

Shipped code and assets that are not crates (Skia, built in through
skia-bindings; the Material Symbols icons; the AI agent logos;
the Monaco Editor) are listed in
EXTRA_COMPONENTS.

Texts are stored once and shared. Nothing is guessed: a license identifier
without a bundled standard text is reported as an error.

Needs `cargo` and Python 3.9+; reads only local metadata (`--offline`).
Run it after every Cargo.lock change (scripts/oss-summary.sh checks it).
"""

import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LICENSES = ROOT / "crates" / "infrastructure" / "licenses"
OUTPUT = LICENSES / "third_party.json"
SPDX_DIR = LICENSES / "spdx"
EXTRA_DIR = LICENSES / "extra"

TARGETS = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
]

# Shipped code and assets that are not crates of their own. `version_of`
# takes the version from a crate; `version` is fixed. `files` are in
# licenses/extra/; `spdx` names standard texts in licenses/spdx/.
EXTRA_COMPONENTS = [
    {
        "name": "Skia",
        "version_of": "skia-bindings",
        "license": "BSD-3-Clause",
        "homepage": "https://skia.org",
        "files": ["Skia-LICENSE.txt"],
    },
    {
        "name": "Material Symbols (icons)",
        "version": "Rounded, 24px",
        "license": "Apache-2.0",
        "homepage": "https://github.com/google/material-design-icons",
        "spdx": ["Apache-2.0"],
    },
    {
        "name": "Simple Icons (AI agent logos)",
        "version": "16.39.0",
        "license": "CC0-1.0",
        "homepage": "https://simpleicons.org",
        "spdx": ["CC0-1.0"],
    },
    {
        "name": "GitHub Copilot logo (Octicons, via Simple Icons)",
        "version": "Simple Icons 16.39.0",
        "license": "MIT",
        "homepage": "https://github.com/primer/octicons",
        "spdx": ["MIT"],
    },
    {
        "name": "Monaco Editor (with the components it bundles)",
        "version": "0.58.0",
        "license": "MIT",
        "homepage": "https://github.com/microsoft/monaco-editor",
        "files": ["Monaco-LICENSE.txt", "Monaco-NOTICES.txt"],
    },
]

LICENSE_FILE = re.compile(r"^(licen[cs]e|copying|notice|unlicense)([-._].*)?$", re.IGNORECASE)
MAX_TEXT_BYTES = 256 * 1024
OPERATORS = {"OR", "AND", "WITH"}


def run(*args):
    return subprocess.run(args, cwd=ROOT, check=True, capture_output=True, text=True).stdout


def shipped_crates():
    """(name, version) of every crate compiled into the app."""
    target_args = []
    for target in TARGETS:
        target_args += ["--target", target]
    output = run(
        "cargo", "tree", "--workspace", "--offline", "--locked",
        "-e", "normal,no-proc-macro", *target_args,
        "--prefix", "none", "--format", "{p}",
    )
    crates = set()
    for line in output.splitlines():
        parts = line.split()
        if len(parts) < 2 or not parts[1].startswith("v"):
            continue
        if parts[0].startswith("cherry-git"):
            continue
        crates.add((parts[0], parts[1][1:]))
    return crates


def read_text(path):
    data = path.read_bytes()
    if len(data) > MAX_TEXT_BYTES:
        raise SystemExit(f"error: {path} is larger than {MAX_TEXT_BYTES} bytes")
    return data.decode("utf-8", errors="replace").replace("\r\n", "\n").strip() + "\n"


def license_ids(expression):
    return [token for token in re.findall(r"[A-Za-z0-9.\-+]+", expression) if token not in OPERATORS]


class Texts:
    """License texts, stored once each."""

    def __init__(self):
        self.by_id = {}

    def add(self, title, text, text_id=None):
        if text_id is None:
            digest = hashlib.sha256(text.encode("utf-8")).hexdigest()[:16]
            text_id = f"file:{digest}"
        self.by_id.setdefault(text_id, {"id": text_id, "title": title, "text": text})
        return text_id

    def standard(self, spdx_id):
        path = SPDX_DIR / f"{spdx_id}.txt"
        if not path.is_file():
            raise SystemExit(f"error: no standard text for license `{spdx_id}` in {SPDX_DIR}")
        return self.add(spdx_id, read_text(path), f"spdx:{spdx_id}")


def crate_files(package):
    folder = Path(package["manifest_path"]).parent
    files = []
    for entry in sorted(folder.iterdir()):
        if entry.is_file() and LICENSE_FILE.match(entry.name):
            files.append(entry)
    licenses_dir = folder / "LICENSES"
    if licenses_dir.is_dir():
        files += sorted(entry for entry in licenses_dir.iterdir() if entry.is_file())
    if package.get("license_file"):
        extra = (folder / package["license_file"]).resolve()
        if extra.is_file() and extra not in files:
            files.append(extra)
    return files


def build():
    metadata = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked", "--offline"))
    packages = {(p["name"], p["version"]): p for p in metadata["packages"]}
    texts = Texts()
    components = []
    for name, version in sorted(shipped_crates()):
        package = packages.get((name, version))
        if package is None:
            raise SystemExit(f"error: {name} {version} is not in cargo metadata")
        expression = package.get("license") or ""
        files = crate_files(package)
        if files:
            ids = [texts.add(path.name, read_text(path)) for path in files]
        elif expression:
            ids = [texts.standard(spdx_id) for spdx_id in license_ids(expression)]
        else:
            raise SystemExit(f"error: {name} {version} declares no license and ships no license file")
        components.append({
            "name": name,
            "version": version,
            "license": expression or "See license file",
            "homepage": package.get("repository") or package.get("homepage"),
            "texts": ids,
        })
    crates = shipped_crates()
    for extra in EXTRA_COMPONENTS:
        if "version_of" in extra:
            versions = sorted(v for (n, v) in crates if n == extra["version_of"])
            if not versions:
                continue
            version = f"{extra['version_of']} {versions[-1]}"
        else:
            version = extra["version"]
        ids = [
            texts.add(f"{extra['name']} {file}", read_text(EXTRA_DIR / file))
            for file in extra.get("files", [])
        ] + [texts.standard(spdx_id) for spdx_id in extra.get("spdx", [])]
        components.append({
            "name": extra["name"],
            "version": version,
            "license": extra["license"],
            "homepage": extra["homepage"],
            "texts": ids,
        })
    components.sort(key=lambda c: (c["name"].lower(), c["version"]))
    document = {
        "format": 1,
        "components": components,
        "texts": sorted(texts.by_id.values(), key=lambda t: t["id"]),
    }
    return json.dumps(document, indent=1, ensure_ascii=False, sort_keys=True) + "\n"


def main():
    check = "--check" in sys.argv[1:]
    content = build()
    if check:
        current = OUTPUT.read_text(encoding="utf-8") if OUTPUT.is_file() else ""
        if current != content:
            print(f"error: {OUTPUT.relative_to(ROOT)} is out of date; run scripts/generate-licenses.py",
                  file=sys.stderr)
            return 1
        print(f"{OUTPUT.relative_to(ROOT)} is up to date")
        return 0
    OUTPUT.write_text(content, encoding="utf-8")
    data = json.loads(content)
    print(f"wrote {OUTPUT.relative_to(ROOT)}: {len(data['components'])} components, "
          f"{len(data['texts'])} texts, {os.path.getsize(OUTPUT) // 1024} KiB")
    return 0


if __name__ == "__main__":
    sys.exit(main())
