#!/usr/bin/env python3
"""Writes the licences of all libraries inside the programs for a Mac: licences.py <file>"""

import os
import re
import subprocess
import sys
from pathlib import Path


MIT = """Copyright {authors}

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


def cargo(*arguments):
    return subprocess.run(["cargo", *arguments], check=True, capture_output=True, text=True).stdout


def main(target):
    tree = cargo(
        "tree", "--locked", "-p", "overlay", "-p", "companion", "-e", "normal", "--prefix", "none",
        "--target", "aarch64-apple-darwin", "--target", "x86_64-apple-darwin", "--format", "{p}|{l}",
    )
    home = Path(os.environ.get("CARGO_HOME") or Path.home() / ".cargo")
    sources = list((home / "registry/src").iterdir())
    rule = "=" * 80
    text = ["Libraries used by BeneduceOverlay and their licences."]
    apache, count = None, 0
    for line in sorted({line.removesuffix(" (*)") for line in tree.splitlines()}):
        # Crates of this repository have a path behind the version. They are covered by LICENSE.
        match = re.match(r"^(\S+) v(\S+)( \(proc-macro\))?\|(.*)$", line)
        if not match:
            continue
        name, release, licence = match[1], match[2], match[4]
        source = next((s / f"{name}-{release}" for s in sources if (s / f"{name}-{release}").is_dir()), None)
        if source is None:
            sys.exit(f"the source of {name} {release} is missing")
        count += 1
        text.append(f"\n{rule}\n{name} {release} ({licence})\n{rule}")
        files = sorted(
            file for file in source.rglob("*")
            if file.is_file() and file.stat().st_size < 200_000
            and re.match(r"(LICEN[SC]E|COPYING|NOTICE|OFL|UFL)", file.name, re.IGNORECASE)
        )
        if not files:
            if "Apache-2.0" in licence:
                text.append("Used under the Apache License 2.0, printed at the end of this file.")
            elif licence == "MIT":
                # Some libraries only name the licence, whose text is always the same.
                manifest = (source / "Cargo.toml").read_text(encoding="utf-8")
                authors = re.search(r"^authors = \[(.*?)\]", manifest, re.MULTILINE | re.DOTALL)
                names = re.findall(r'"([^"<]+?) *(?:<[^"]*)?"', authors[1]) if authors else []
                text.append(MIT.format(authors=", ".join(names) or f"the authors of {name}"))
            else:
                sys.exit(f"{name} {release} has no licence text ({licence})")
        for file in files:
            content = file.read_text(encoding="utf-8", errors="replace")
            if file.name == "LICENSE-APACHE" and "END OF TERMS" in content:
                apache = content
            text.append(content)
    if apache is None:
        sys.exit("the text of the Apache License is missing")
    text.append(f"\n{rule}\nApache License 2.0\n{rule}\n{apache}")
    Path(target).write_text("\n".join(text), encoding="utf-8")
    print(f"licences of {count} libraries")


main(sys.argv[1])
