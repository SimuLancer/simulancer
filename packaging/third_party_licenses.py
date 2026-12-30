#!/usr/bin/env python3
"""Writes the licenses of everything built into the binary, to ship with it.

Usage: third_party_licenses.py <target> <output file>, from the repository.

MIT, BSD and the like ask for their notice in every copy. The list comes from
Cargo.lock and the texts from the crates' own files, each text once, with the
crates it covers. Fails if a crate has no license file.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

LICENSE_FILE = re.compile(r"(licen[cs]e|copying|copyright|notice|unlicense)", re.I)

MIT = """\
Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
associated documentation files (the "Software"), to deal in the Software without restriction,
including without limitation the rights to use, copy, modify, merge, publish, distribute,
sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or
substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT
OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""

# In the binary too, but not crates.
NOT_CRATES = {
    "Rust's standard library (MIT OR Apache-2.0)": "Copyright (c) The Rust Project Contributors\n\n" + MIT,
}
MUSL = {"musl, the C library (MIT)": "Copyright (c) 2005-2020 Rich Felker, et al.\n\n" + MIT}


def cargo(*args):
    return subprocess.run(["cargo", *args], check=True, stdout=subprocess.PIPE,
                          encoding="utf-8").stdout


def license_files(folder):
    """The license texts in a crate, its bundled C code's included."""
    files = [f for f in folder.rglob("*") if f.is_file() and LICENSE_FILE.match(f.name)]
    texts = [f.read_text(encoding="utf-8", errors="replace").strip() for f in sorted(files)
             if f.suffix.lower() in ("", ".txt", ".md") or LICENSE_FILE.match(f.suffix[1:])
             or re.match(r"licen[cs]e[-_.]", f.name, re.I)]
    return [t.replace("\r\n", "\n") for t in texts if t]


def main(target, output):
    built_in = set(cargo("tree", "--locked", "-p", "simulancer", "-e", "normal,no-proc-macro",
                         "--target", target, "--prefix", "none", "--format", "{p}").splitlines())
    names = {tuple(line.split()[:2]) for line in built_in if line}
    metadata = json.loads(cargo("metadata", "--locked", "--format-version", "1",
                                "--filter-platform", target))
    crates = [p for p in metadata["packages"]
              if p["source"] and (p["name"], "v" + p["version"]) in names]
    covers, missing = {}, []
    for crate in crates:
        title = f"{crate['name']} {crate['version']} ({crate['license']})"
        texts = license_files(Path(crate["manifest_path"]).parent)
        if not texts:
            missing.append(title)
        for text in texts:
            covers.setdefault(text, []).append(title)
    if missing or not crates:
        sys.exit(f"no license text for: {', '.join(missing) or 'any crate'}")
    for title, text in {**NOT_CRATES, **(MUSL if "musl" in target else {})}.items():
        covers.setdefault(text, []).append(title)
    parts = ["SimuLancer is licensed under MIT or Apache-2.0, at your option (LICENSE-MIT,\n"
             "LICENSE-APACHE). Its binary includes the software below, under the licenses that\n"
             "follow. The documentation in docs/ has its own THIRD-PARTY-LICENSES.txt."]
    for text, titles in sorted(covers.items(), key=lambda item: sorted(item[1])[0].lower()):
        parts.append("\n".join(sorted(set(titles), key=str.lower)) + "\n\n" + text)
    rule = "\n\n" + "-" * 80 + "\n\n"
    Path(output).write_text(rule.join(parts) + "\n", encoding="utf-8")
    print(f"{output}: {len(crates)} crates, {len(covers)} texts")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(sys.argv[1], sys.argv[2])
