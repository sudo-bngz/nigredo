#!/usr/bin/env python3
"""Writes the licences of all that is built into the program, from the sources of
its dependencies: licences.py TARGET > THIRD-PARTY.txt"""

import json
import re
import subprocess
import sys
from pathlib import Path

command = ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", sys.argv[1]]
said = json.loads(subprocess.check_output(command))
packages = {p["id"]: p for p in said["packages"]}
nodes = {n["id"]: n for n in said["resolve"]["nodes"]}

# Only what ends up in the program: neither tests nor what builds it.
seen, ahead = set(), [said["resolve"]["root"]]
while ahead:
    here = ahead.pop()
    if here not in seen:
        seen.add(here)
        ahead += [d["pkg"] for d in nodes[here]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
seen.discard(said["resolve"]["root"])

usual = re.compile(r"(licen[sc]e|copying|notice|unlicense|ofl|ufl)", re.I)
skipped = {".rs", ".py", ".html", ".toml", ".json"}
out = ["Nigredo is built with the work of others. Here are their licences.\n"]
for p in sorted((packages[i] for i in seen), key=lambda p: (p["name"], p["version"])):
    folder = Path(p["manifest_path"]).parent
    # The C sources and the fonts that some of them bring have their own.
    texts = [f for f in sorted(folder.rglob("*")) if f.is_file() and usual.search(f.name)]
    texts = [f for f in texts if f.suffix.lower() not in skipped]
    out.append("=" * 80)
    out.append(f"{p['name']} {p['version']}: {p['license'] or 'see below'}")
    if p["repository"]:
        out.append(p["repository"])
    if not texts:
        out.append(f"By {', '.join(p['authors']) or 'its contributors'}. It comes without the text of its licence, which others here have too.")
    for f in texts:
        out.append(f"\n--- {f.relative_to(folder)}\n")
        out.append(f.read_text(errors="replace").strip())
    out.append("")
sys.stdout.reconfigure(encoding="utf-8")
print("\n".join(out))
